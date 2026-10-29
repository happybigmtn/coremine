//! The economy owner (ECONOMY §11 "One owner of balances"; ticket 08): one [`Economy`] owns
//! every balance, reads time from an injected [`Clock`], writes every money movement as a
//! journal event and emits hour ends and daily closes in the canonical D12 order before it
//! applies any command.
//!
//! Balances, books, epochs and boundaries come from the journal projection. The owner also
//! retains its validated event history, ephemeral Run holds and an uncertain-write guard.
//! A failed durable append requires strict reopen before further financial commands.
mod baccarat;
mod baccarat_free;
mod backstops;
mod blackjack;
mod books;
mod boosted;
mod boosted_free;
mod boundaries;
mod claims;
#[cfg(test)]
mod close_tests;
mod craps;
mod dragon;
mod dragon_free;
#[cfg(test)]
mod governance_tests;
mod halt;
mod native;
#[cfg(test)]
mod native_tests;
mod path;
mod policy;
mod preview;
mod private_store;
mod qualification;
mod queue;
mod recovery;
mod runs;
mod settlement_recovery;
mod treasury;
mod winddown;
#[cfg(test)]
mod winddown_tests;

pub use books::{BookRequest, Commitment, Payout};
pub use boundaries::{CloseStep, HourEndStep, DAILY_CLOSE, HOUR_END};
pub use path::{economy_log_path, LOG_ENV};
pub use qualification::{QualificationSeed, NATIVE_QUALIFICATION_PROTOCOL};
pub use treasury::{MODELLED_COMPONENT, MODELLED_COST_PER_HOUR};

use crate::economy::{
    admission::AdmissionError,
    clock::{Clock, Timeline, UnixTime},
    hash::Digest,
    journal::{
        edge::EdgeView,
        events::{
            CapitalEvent, CapitalKind, EconomicEvent, Envelope, PolicyActivated, Transfer,
            TransferSource,
        },
        ledger::{DomainError, Genesis, LedgerState},
        store::{self, DurableJournal, StoreError},
        ApplyOutcome, Journal, QuarantineReason,
    },
    quote::{
        carry::CarryError,
        policy::{Policy, PolicyVersion, Profile},
        registry::RegistryError,
        QuoteError, QuoteService,
    },
    register::EDGE1_REGISTER,
    units::{
        AccountId, AtomicPerChip, BookId, CarryMultiplier, Cents, Epoch, EventId, IdError, Seq,
        Tranche,
    },
};
use std::path::Path;

/// The built-in operator account (ECONOMY §3.12): it funds genesis, receives sweeps and
/// modelled costs, and provides the queue fund, the notes and the standby. It is outside
/// custody and never holds an available balance.
pub const OPERATOR: AccountId = AccountId(0);
/// The player account genesis opens last; a log holding it holds all of genesis.
const PLAYER: AccountId = AccountId(OPERATOR.0 + 1);
/// EDGE-1's K0, the genesis floor: 500,000 CHIP. An instance is funded from its own
/// policy's register (ECONOMY §3.13); these constants are EDGE-1's.
pub const GENESIS_FLOOR: Cents = Cents(EDGE1_REGISTER.genesis_floor);
/// EDGE-1's queue-fund prefund: 60,000 CHIP.
pub const FUND_PREFUND: Cents = Cents(EDGE1_REGISTER.queue_fund);
/// EDGE-1's treasury prefund: 19,440 CHIP (540 days of 36 CHIP).
pub const TREASURY_PREFUND: Cents = Cents(EDGE1_REGISTER.treasury_prefund);
/// The local profile's one-time opening balance of a new account: 1,000 (D80; every register),
/// journaled as a mined deposit, an external inflow (ECONOMY §2).
pub const OPENING_DEPOSIT: Cents = Cents(EDGE1_REGISTER.opening_deposit);

/// Refuses a transfer source the owner no longer writes. The journal still replays the
/// EDGE-1 faucet grant in older logs; a new command never books one.
fn current_source(source: TransferSource) -> Result<(), EconomyError> {
    match source {
        TransferSource::Faucet => Err(EconomyError::RetiredSource("faucet")),
        TransferSource::External | TransferSource::Mined | TransferSource::Genesis => Ok(()),
    }
}

/// Launch allocations in the policy's denomination, checked together for custody.
#[derive(Clone, Copy)]
struct LaunchTerms {
    floor: Cents,
    fund: Cents,
    treasury: Cents,
    opening: Cents,
    hourly_cost: Cents,
}

impl LaunchTerms {
    /// The allocations of `policy`'s register at its denomination.
    fn of(policy: &Policy) -> Result<Self, EconomyError> {
        let unit = policy.atomic_per_chip.get();
        let register = policy.register().amounts;
        let atomic = |hundredths: i64| i128::from(hundredths) * i128::from(unit);
        let amount = |hundredths: i64| {
            i64::try_from(atomic(hundredths) / 100)
                .map(Cents)
                .map_err(|_| DomainError::Overflow)
        };
        let terms = Self {
            floor: amount(register.genesis_floor)?,
            fund: amount(register.queue_fund)?,
            treasury: amount(register.treasury_prefund)?,
            opening: amount(register.opening_deposit)?,
            hourly_cost: Cents::ZERO,
        };
        [terms.floor, terms.fund, terms.treasury, terms.opening]
            .into_iter()
            .try_fold(Cents::ZERO, |total, value| {
                total.checked_add(value).ok_or(DomainError::Overflow)
            })?;
        if atomic(register.forecast_cost_per_hour) % 100 != 0 {
            return Err(EconomyError::IndivisibleDefaultCost {
                atomic_per_chip: unit,
            });
        }
        Ok(Self {
            hourly_cost: amount(register.forecast_cost_per_hour)?,
            ..terms
        })
    }
}

/// A command could not be carried out; nothing was journaled unless stated.
#[derive(Debug, thiserror::Error)]
pub enum EconomyError {
    #[error("paid native play requires 100 atomic units per CHIP; configured {atomic_per_chip}")]
    NativeUnitUnavailable { atomic_per_chip: u64 },
    #[error("the register's hourly cost cannot be represented with {atomic_per_chip} atomic units per unit")]
    IndivisibleDefaultCost { atomic_per_chip: u64 },
    #[error(transparent)]
    NativeDraw(#[from] crate::economy::run_draw::DrawError),
    #[error("private native demonstration entropy is unavailable or was already used")]
    NativeEntropyUnavailable,
    #[error("book {0:?} belongs to another account")]
    ForeignNativeBook(BookId),
    #[error("book {0:?} has no recoverable native draw contract")]
    OpaqueNativeBook(BookId),
    #[error("the admission projection produced no refusal record")]
    ProjectionMissingVerdict,
    #[error("Run references require an owner-issued round capability")]
    UnownedRunReference,
    #[error("durable write outcome is uncertain; reopen the economy log before continuing")]
    ReopenRequired,
    #[error("retry of book {0:?} differs from its recorded settlement")]
    SettlementMismatch(BookId),
    #[error("economy log: {0}")]
    Store(#[from] StoreError),
    #[error("event could not be encoded: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("event id: {0}")]
    Id(#[from] IdError),
    #[error("ledger: {0}")]
    Domain(#[from] DomainError),
    #[error("quote: {0}")]
    Quote(#[from] QuoteError),
    #[error("quote registry: {0}")]
    Registry(#[from] RegistryError),
    #[error("admission: {0}")]
    Admission(#[from] AdmissionError),
    #[error("a forced commit skips admission and is refused on the mainnet profile")]
    ForcedOnMainnet,
    #[error("the journal quarantined the owner's {kind} event: {reason:?}")]
    Rejected {
        kind: &'static str,
        reason: QuarantineReason,
    },
    #[error("the journal did not apply the owner's {0} event at the head")]
    NotApplied(&'static str),
    #[error("the clock reads {now:?}, before the genesis origin")]
    ClockBeforeGenesis { now: UnixTime },
    #[error("the clock reads {now:?} (hour {hour:?}), behind the next open hour {next:?}")]
    ClockRegressed {
        now: UnixTime,
        hour: Tranche,
        next: Tranche,
    },
    #[error("the log has events but no genesis activation; it is not an economy log")]
    NoGenesis,
    #[error(
        "the log stops partway through genesis (no player account after the activation); \
         it was cut off while being written: move it aside to start a new economy"
    )]
    IncompleteGenesis,
    #[error("the log's genesis policy {logged:?} is not this build's policy {build}")]
    PolicyMismatch {
        logged: Option<Digest>,
        build: Digest,
    },
    #[error("account {0:?} has not been opened")]
    UnknownAccount(AccountId),
    #[error("{0} amount must be positive")]
    NonPositiveAmount(&'static str),
    #[error("the {0} source is retired: COREMINE is deposited mined or transferred")]
    RetiredSource(&'static str),
    #[error("account {account:?} holds {available} available, less than the {needed} required")]
    InsufficientBalance {
        account: AccountId,
        needed: Cents,
        available: Cents,
    },
    #[error("book {0:?} is unknown")]
    UnknownBook(BookId),
    #[error("book {book:?} is {stage}, not open")]
    BookClosed { book: BookId, stage: &'static str },
    #[error("book {0:?} has consumed chance and can no longer be voided")]
    VoidAfterChance(BookId),
    #[error("gross {gross} of book {book:?} is outside 0..={ceiling}")]
    GrossOutOfBounds {
        book: BookId,
        gross: Cents,
        ceiling: Cents,
    },
    #[error("book {0:?} is not a Craps contract")]
    NotACrapsContract(BookId),
    #[error("stake added to {book:?} would exceed the priced contingent stake {limit}")]
    ContingentStakeExceeded { book: BookId, limit: Cents },
    #[error(
        "book {book:?} cannot earn {multiplier:?}: requires Lightning and an offered multiplier"
    )]
    InvalidCarry {
        book: BookId,
        multiplier: CarryMultiplier,
    },
    #[error("carry: {0}")]
    Carry(#[from] CarryError),
    #[error("account {account:?} has no queue entry in tranche {tranche:?}")]
    NoQueueEntry {
        account: AccountId,
        tranche: Tranche,
    },
    #[error("tranche {0:?} is still open: its entries can be pulled once its hour ends")]
    TrancheOpen(Tranche),
    #[error("the cost stream charges {cost} for hour {hour:?}; a cost is never negative")]
    NegativeCost { hour: Tranche, cost: Cents },
    #[error("account {account:?} can claim {claimable} of distributions, not {requested}")]
    ClaimExceedsCredits {
        account: AccountId,
        requested: Cents,
        claimable: Cents,
    },
}

/// Where the journal lives: in memory for tests and agents, or the durable log (D80).
#[derive(Debug)]
enum Backing {
    Memory(Journal),
    Durable(DurableJournal),
}

impl Backing {
    fn journal(&self) -> &Journal {
        match self {
            Self::Memory(journal) => journal,
            Self::Durable(durable) => durable.journal(),
        }
    }

    fn apply(&mut self, envelope: Envelope) -> Result<ApplyOutcome, StoreError> {
        match self {
            Self::Memory(journal) => Ok(journal.apply(envelope)),
            Self::Durable(durable) => durable.apply(envelope),
        }
    }
}

/// The one owner of every balance.
pub struct Economy {
    backing: Backing,
    clock: Box<dyn Clock>,
    quotes: QuoteService,
    launch: LaunchTerms,
    timeline: Timeline,
    /// The CHIPS cost of each hour end (D26).
    costs: treasury::CostStream,
    /// The complete validated history; the construction boundary preserves `log()` semantics.
    history: Vec<Envelope>,
    session_start: usize,
    /// A store failure may leave RAM ahead of durable bytes. Only strict reopen clears it.
    write_uncertain: bool,
    /// In-memory exclusions only; replay never resumes unplayed Run rounds.
    runs: crate::economy::run_session::RunSessions,
    /// Private, nonfinancial shoe acknowledgements, published before a free reveal.
    dragon_free: dragon_free::DragonFreeStore,
    baccarat_free: baccarat_free::BaccaratFreeStore,
    boosted_free: boosted_free::BoostedFreeStore,
    /// Constructor-only qualification mode; never restored from a journal.
    qualification_seed: Option<QualificationSeed>,
    #[cfg(test)]
    reject_next_owner_event: bool,
    #[cfg(test)]
    native_entropy: std::cell::Cell<Option<Result<u64, ()>>>,
}

impl std::fmt::Debug for Economy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Economy")
            .field("timeline", &self.timeline)
            .field("head", &self.journal().head())
            .finish_non_exhaustive()
    }
}

/// The known version whose Testnet policy at `unit` the log at `path` activated at genesis.
fn logged_version(path: &Path, unit: AtomicPerChip) -> Option<PolicyVersion> {
    PolicyVersion::of_hash(Profile::Testnet, unit, store::logged_genesis_policy(path)?)
}

fn restored_genesis(journal: &Journal, build: Digest) -> Result<Option<UnixTime>, EconomyError> {
    let state = journal.state();
    match (journal.head(), state.clock.genesis) {
        (None, _) => Ok(None),
        (Some(_), None) => Err(EconomyError::NoGenesis),
        (Some(_), Some(genesis)) => {
            let logged = state.policies.get(&Epoch(0)).copied();
            if logged != Some(build) {
                return Err(EconomyError::PolicyMismatch { logged, build });
            }
            if !state.accounts.contains_key(&PLAYER) {
                return Err(EconomyError::IncompleteGenesis);
            }
            Ok(Some(genesis))
        }
    }
}

impl Economy {
    /// A new economy on an in-memory journal: genesis at the clock's current instant.
    ///
    /// # Errors
    ///
    /// Fails if the embedded quote registry does not load or a genesis event is refused.
    pub fn genesis(clock: impl Clock + 'static) -> Result<Self, EconomyError> {
        Self::genesis_on(Profile::Testnet, clock)
    }

    /// A new in-memory economy under `profile`'s offer rules: the mainnet profile refuses
    /// books not offered for value at A8 (ECONOMY §3.11 "Profiles").
    ///
    /// # Errors
    ///
    /// As [`Economy::genesis`].
    pub fn genesis_on(profile: Profile, clock: impl Clock + 'static) -> Result<Self, EconomyError> {
        Self::genesis_on_unit(profile, AtomicPerChip::CENTS, clock)
    }

    /// A new in-memory EDGE-1 economy using `unit` atomic units per CHIP.
    ///
    /// # Errors
    /// Quote registry, denomination or genesis validation failures.
    pub fn genesis_on_unit(
        profile: Profile,
        unit: AtomicPerChip,
        clock: impl Clock + 'static,
    ) -> Result<Self, EconomyError> {
        Self::genesis_under(PolicyVersion::Edge1, profile, unit, clock)
    }

    /// A new in-memory instance running `version` under `profile`'s offer rules, using
    /// `unit` atomic units per currency unit. COREMINE instances pass
    /// [`PolicyVersion::COREMINE`].
    ///
    /// # Errors
    /// Quote registry, denomination or genesis validation failures.
    pub fn genesis_under(
        version: PolicyVersion,
        profile: Profile,
        unit: AtomicPerChip,
        clock: impl Clock + 'static,
    ) -> Result<Self, EconomyError> {
        let policy = version.policy_at(profile, unit);
        LaunchTerms::of(&policy)?;
        let genesis = Genesis::of(&policy)?;
        Self::start(
            Backing::Memory(Journal::new(genesis)),
            Box::new(clock),
            QuoteService::embedded(policy)?,
            Vec::new(),
        )
    }

    /// Opens the durable log at `path` (D80): replays it, or writes genesis into a new log.
    ///
    /// # Errors
    ///
    /// I/O or format failures of the log, a log without a genesis activation, a log written
    /// under another genesis policy, or a refused genesis event.
    pub fn open(path: &Path, clock: impl Clock + 'static) -> Result<Self, EconomyError> {
        Self::open_with_unit(path, AtomicPerChip::CENTS, clock)
    }

    /// Opens a durable Testnet owner using `unit` atomic units per CHIP; a new log runs
    /// EDGE-1.
    ///
    /// # Errors
    /// Invalid denomination or launch accounting, and the log failures of [`Self::open`].
    pub fn open_with_unit(
        path: &Path,
        unit: AtomicPerChip,
        clock: impl Clock + 'static,
    ) -> Result<Self, EconomyError> {
        Self::open_under(path, PolicyVersion::Edge1, unit, clock)
    }

    /// Opens the durable Testnet log at `path`. A new log is written under `version`; an
    /// existing log reopens under the known version its genesis activated, so an EDGE-1
    /// log stays EDGE-1 whichever version new instances run.
    ///
    /// # Errors
    /// As [`Self::open_with_unit`]; a log whose genesis policy is no known version at
    /// `unit` fails with [`EconomyError::PolicyMismatch`] or as a diverged replay.
    pub fn open_under(
        path: &Path,
        version: PolicyVersion,
        unit: AtomicPerChip,
        clock: impl Clock + 'static,
    ) -> Result<Self, EconomyError> {
        let version = logged_version(path, unit).unwrap_or(version);
        let policy = version.policy_at(Profile::Testnet, unit);
        LaunchTerms::of(&policy)?;
        let genesis = Genesis::of(&policy)?;
        let quotes = QuoteService::embedded(policy)?;
        Self::start_durable(path, Box::new(clock), quotes, genesis)
    }

    fn start_durable(
        path: &Path,
        clock: Box<dyn Clock>,
        quotes: QuoteService,
        genesis: Genesis,
    ) -> Result<Self, EconomyError> {
        let build = quotes.policy().hash()?;
        let prepared = DurableJournal::prepare(path, genesis)?;
        restored_genesis(prepared.journal(), build)?;
        let (durable, _report, history) = prepared.commit()?;
        let mut owner = Self::start(Backing::Durable(durable), clock, quotes, history)?;
        owner.open_private_progress(path)?;
        Ok(owner)
    }

    fn open_private_progress(&mut self, path: &Path) -> Result<(), EconomyError> {
        self.open_dragon_free(path)?;
        self.open_baccarat_free(path)?;
        self.open_boosted_free(path)
    }

    fn start(
        backing: Backing,
        clock: Box<dyn Clock>,
        quotes: QuoteService,
        history: Vec<Envelope>,
    ) -> Result<Self, EconomyError> {
        let launch = LaunchTerms::of(quotes.policy())?;
        let build = quotes.policy().hash()?;
        let restored = restored_genesis(backing.journal(), build)?;
        let genesis = restored.unwrap_or_else(|| clock.now());
        let mut economy = Self {
            backing,
            clock,
            quotes,
            launch,
            timeline: Timeline { genesis },
            costs: treasury::modelled_stream(launch.hourly_cost),
            session_start: history.len(),
            history,
            write_uncertain: false,
            runs: crate::economy::run_session::RunSessions::default(),
            dragon_free: dragon_free::DragonFreeStore::default(),
            baccarat_free: baccarat_free::BaccaratFreeStore::default(),
            boosted_free: boosted_free::BoostedFreeStore::default(),
            qualification_seed: None,
            #[cfg(test)]
            reject_next_owner_event: false,
            #[cfg(test)]
            native_entropy: std::cell::Cell::new(None),
        };
        if restored.is_none() {
            economy.write_genesis(build)?;
        }
        economy.sync_policy();
        Ok(economy)
    }

    /// Genesis (D21, D26): the policy, then K0, the fund prefund and the treasury prefund
    /// from the operator, then the player's account.
    fn write_genesis(&mut self, policy_hash: Digest) -> Result<(), EconomyError> {
        self.emit(EconomicEvent::PolicyActivated(PolicyActivated {
            policy_hash,
            effective_epoch: Epoch(0),
            genesis: Some(self.timeline.genesis),
        }))?;
        for (kind, amount) in [
            (CapitalKind::GenesisFloor, self.launch.floor),
            (CapitalKind::FundPrefund, self.launch.fund),
            (CapitalKind::TreasuryPrefund, self.launch.treasury),
        ] {
            self.emit(EconomicEvent::CapitalEvent(CapitalEvent {
                kind,
                amount,
                counterparty: OPERATOR,
            }))?;
        }
        self.open_account()?;
        Ok(())
    }

    #[must_use]
    pub fn journal(&self) -> &Journal {
        self.backing.journal()
    }

    #[must_use]
    pub fn state(&self) -> &LedgerState {
        self.journal().state()
    }

    /// Envelopes applied since this owner was constructed: the whole log for a genesis
    /// economy, the appended tail for a reopened durable log.
    #[must_use]
    pub fn log(&self) -> &[Envelope] {
        &self.history[self.session_start..]
    }

    /// Complete applied history, including the validated prefix restored on reopen.
    /// # Errors
    /// Refuses authoritative reads after an uncertain durable append.
    pub fn history(&self) -> Result<&[Envelope], EconomyError> {
        self.ensure_ready()?;
        Ok(&self.history)
    }

    #[must_use]
    pub const fn requires_reopen(&self) -> bool {
        self.write_uncertain
    }

    pub(crate) fn ensure_ready(&self) -> Result<(), EconomyError> {
        if self.write_uncertain {
            Err(EconomyError::ReopenRequired)
        } else {
            Ok(())
        }
    }

    #[must_use]
    pub fn timeline(&self) -> Timeline {
        self.timeline
    }

    /// Reads the live owner clock without processing pending hour or epoch boundaries.
    /// # Errors
    /// An uncertain journal write requires strict reopen before exposing a projection.
    pub fn observation_time(&self) -> Result<UnixTime, EconomyError> {
        self.ensure_ready()?;
        Ok(self.clock.now())
    }

    #[must_use]
    pub fn quotes(&self) -> &QuoteService {
        &self.quotes
    }

    /// The player account genesis opened.
    #[must_use]
    pub fn player(&self) -> AccountId {
        PLAYER
    }

    /// Emits every boundary the clock has passed; commands do this first.
    ///
    /// # Errors
    ///
    /// The clock is behind a closed boundary, or a boundary event is refused.
    pub fn tick(&mut self) -> Result<(), EconomyError> {
        self.catch_up().map(|_| ())
    }

    /// Opens a player account with the local profile's opening balance (D80), booked as a
    /// mined deposit: an external inflow, never game income.
    ///
    /// # Errors
    ///
    /// The clock is behind a closed boundary, or an event is refused.
    pub fn open_account(&mut self) -> Result<AccountId, EconomyError> {
        self.catch_up()?;
        let last = self
            .state()
            .accounts
            .keys()
            .copied()
            .max()
            .unwrap_or(OPERATOR);
        let account = AccountId(last.0 + 1);
        self.emit(EconomicEvent::Deposited(Transfer {
            account,
            amount: self.launch.opening,
            source: TransferSource::Mined,
        }))?;
        Ok(account)
    }

    /// The account's EDGE projection at the journal head: pending buckets, earned,
    /// eligible, supply and ownership at one sequence. A read emits no boundary.
    ///
    /// # Errors
    ///
    /// An unknown account, or overflow in the settlement or the share.
    pub fn edge(&self, account: AccountId) -> Result<EdgeView, EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        Ok(self.journal().edge(account)?)
    }

    /// Settles a copy of the account's holding at the current journal head.
    /// `accrued` is lifetime index credit; `claimed` is already included in it.
    /// This read neither advances the clock nor emits financial events.
    ///
    /// # Errors
    /// An uncertain write, unknown account, or canonical lazy-settlement overflow.
    pub fn settled_holding(
        &self,
        account: AccountId,
    ) -> Result<crate::economy::journal::edge::Holding, EconomyError> {
        self.known(account)?;
        let mut view = self
            .state()
            .accounts
            .get(&account)
            .cloned()
            .ok_or(EconomyError::UnknownAccount(account))?;
        self.state().settle_account(&mut view)?;
        Ok(view.holding)
    }

    fn known(&self, account: AccountId) -> Result<(), EconomyError> {
        self.ensure_ready()?;
        if self.state().accounts.contains_key(&account) {
            Ok(())
        } else {
            Err(EconomyError::UnknownAccount(account))
        }
    }

    fn available(&self, account: AccountId) -> Result<Cents, EconomyError> {
        self.spendable(account)
    }

    /// Available cash excluding this owner's active Run reservation, without ticking.
    /// # Errors
    /// The account is unknown or checked reservation arithmetic fails.
    pub fn spendable(&self, account: AccountId) -> Result<Cents, EconomyError> {
        self.ensure_ready()?;
        let available = self
            .state()
            .accounts
            .get(&account)
            .map(|view| view.available)
            .ok_or(EconomyError::UnknownAccount(account))?;
        let held = self.runs.reserved_for(self.state(), account)?;
        Ok(available.checked_sub(held).ok_or(DomainError::Overflow)?)
    }

    /// Credits `amount` from outside custody to the account's available CHIPS.
    ///
    /// # Errors
    ///
    /// An unknown account, a non-positive amount, or a refused event.
    pub fn deposit(
        &mut self,
        account: AccountId,
        amount: Cents,
        source: TransferSource,
    ) -> Result<(), EconomyError> {
        self.catch_up()?;
        self.known(account)?;
        if amount.0 <= 0 {
            return Err(EconomyError::NonPositiveAmount("deposit"));
        }
        current_source(source)?;
        self.emit(EconomicEvent::Deposited(Transfer {
            account,
            amount,
            source,
        }))
    }

    /// Pays `amount` of the account's available CHIPS out of custody.
    ///
    /// # Errors
    ///
    /// An unknown account, a non-positive amount, an amount above the available balance,
    /// or a refused event.
    pub fn withdraw(
        &mut self,
        account: AccountId,
        amount: Cents,
        source: TransferSource,
    ) -> Result<(), EconomyError> {
        self.catch_up()?;
        if amount.0 <= 0 {
            return Err(EconomyError::NonPositiveAmount("withdrawal"));
        }
        current_source(source)?;
        let available = self.available(account)?;
        if amount > available {
            return Err(EconomyError::InsufficientBalance {
                account,
                needed: amount,
                available,
            });
        }
        self.emit(EconomicEvent::Withdrawn(Transfer {
            account,
            amount,
            source,
        }))
    }

    /// Journals one owner-built event at the head.
    fn emit(&mut self, event: EconomicEvent) -> Result<(), EconomyError> {
        self.ensure_ready()?;
        let kind = event.kind();
        let fault_record = matches!(
            event,
            EconomicEvent::FaultReported(_) | EconomicEvent::AdmissionHalted(_)
        );
        let journal = self.journal();
        let seq = journal.head().map_or(Seq::FIRST, |(seq, _)| seq.next());
        let id = EventId::new(format!("{kind}-{}", seq.0))?;
        let envelope = journal.writer().emit(id, event)?;
        #[cfg(test)]
        let envelope = self.test_corrupt(envelope);
        let applied = match self.backing.apply(envelope.clone()) {
            Ok(outcome) => outcome,
            Err(error) => {
                self.write_uncertain = true;
                return Err(error.into());
            }
        };
        match applied {
            ApplyOutcome::Applied { .. } => {
                self.history.push(envelope);
                Ok(())
            }
            ApplyOutcome::Quarantined(reason) => {
                if !fault_record {
                    self.fault_now(
                        crate::economy::journal::halt::FaultKind::OwnerJournal,
                        &format!("owner-built {kind} quarantined: {reason:?}"),
                    )?;
                }
                Err(EconomyError::Rejected { kind, reason })
            }
            ApplyOutcome::Duplicate | ApplyOutcome::Buffered => Err(EconomyError::NotApplied(kind)),
        }
    }
}

#[cfg(test)]
mod parity_tests;
