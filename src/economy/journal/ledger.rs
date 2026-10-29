//! The journal's deterministic projection: book lifecycle, per-account credit and the
//! custody buckets of ECONOMY §2.
//!
//! Each handler validates and computes every new value before writing any, so a rejected
//! event leaves the state byte-identical (ECONOMY §12 invariant 14). The book lifecycle lives
//! in `books.rs`, the house buckets and the cash events in `custody.rs`.
use crate::economy::{
    clock::UnixTime,
    hash::Digest,
    journal::{
        boost::BoostState,
        buffer::ModelInputs,
        custody::{Custody, TrancheRecord},
        edge::{Holding, Supply},
        events::{
            Admission, CrapsState, EconomicEvent, Envelope, HourClosed, PolicyActivated,
            QueueState, Refused, RunRef,
        },
        exposure::Exposure,
        model::ModelState,
        queue::QueueEntry,
        recap::Recap,
        treasury::TreasuryLedger,
    },
    quote::{
        policy::{Policy, PolicyVersion, Profile},
        types::TableId,
    },
    ratio::{Ratio, RatioError},
    register::{whole, RegisterAmounts},
    units::{
        AccountId, AtomicPerChip, BookId, Cents, DrawKey, Edge, Epoch, Multiplier, NoteId,
        SignedSubAtomic, SubAtomic, Tranche,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn legacy_scale() -> u64 {
    100
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "Serde skip_serializing_if predicates receive a reference."
)]
fn is_legacy_scale(scale: &u64) -> bool {
    *scale == legacy_scale()
}

fn scaled_constant(chips: u64, scale: u64) -> Result<i64, DomainError> {
    if scale == 0 {
        return Err(DomainError::Overflow);
    }
    chips
        .checked_mul(scale)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or(DomainError::Overflow)
}

/// Book lifecycle (ECONOMY §3.1 "Credit stages").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum BookStatus {
    /// Funded acceptance; κ·C pending.
    Accepted,
    /// Outcome drawn and settled; credit still pending.
    Settled { gross: Cents, queued: Cents },
    /// Credit issued once.
    Finalized { gross: Cents, units: Ratio },
    /// Voided before chance: principal and fees refunded, nothing issued.
    Voided { refund: Cents },
}

impl BookStatus {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Settled { .. } => "settled",
            Self::Finalized { .. } => "finalized",
            Self::Voided { .. } => "voided",
        }
    }
}

/// What the journal remembers about one accepted book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookRecord {
    pub account: AccountId,
    pub table: TableId,
    pub run: Option<RunRef>,
    pub quote_id: Digest,
    pub stake: Cents,
    /// Contingent stake added after acceptance (split, double, insurance).
    pub added_stake: Cents,
    pub max_contingent_stake: Cents,
    pub fees: Cents,
    pub max_profit: Cents,
    /// Signed raw C; `None` for an unpriced book.
    pub raw_cost: Option<Ratio>,
    /// κ·C frozen at acceptance, exact.
    pub credit: Ratio,
    /// κ·C floored once to 10⁻¹⁸ atomic units: what finalization adds to the accumulator.
    pub credit_floor: SubAtomic,
    /// The per-book rounding loss `κ·C·10¹⁸ − credit_floor`, in sub-atomic units, in [0, 1).
    pub credit_dust: Ratio,
    pub multiplier: Multiplier,
    pub epoch: Epoch,
    /// The latest Craps contract state, once the contract has advanced.
    pub contract: Option<CrapsState>,
    /// Whether this Lightning Blackjack round has booked the carry it earned.
    #[serde(default)]
    pub carry_booked: bool,
    pub status: BookStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blackjack_actions: Vec<crate::blackjack::rules::Decision>,
    /// Retains the accepted native demonstration contract across checkpoint restores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_plan: Option<crate::economy::run_draw::DrawPlan>,
    /// The exact accepted local Dragon deal and private post-shoe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dragon_continuation: Option<crate::economy::dragon_continuation::DragonContinuation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baccarat_continuation: Option<crate::economy::baccarat_continuation::BaccaratContinuation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boosted_continuation: Option<crate::economy::boosted_continuation::BoostedContinuation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blackjack_continuation:
        Option<crate::economy::blackjack_continuation::BlackjackContinuation>,
}

impl BookRecord {
    /// Stake including every contingent stake added so far.
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn principal(&self) -> Result<Cents, DomainError> {
        add(self.stake, self.added_stake)
    }

    /// The book's locked principal: stake, added stake and fees.
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn locked(&self) -> Result<Cents, DomainError> {
        add(self.principal()?, self.fees)
    }
}

/// Per-account totals derived from the journal.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountView {
    /// Available CHIPS: never at risk, never queued.
    pub available: Cents,
    /// Stake and fees of open books.
    pub locked: Cents,
    /// Principal and fees debited by accepted books and added stakes.
    pub debited: Cents,
    /// Winnings paid at once plus void refunds.
    pub returned: Cents,
    /// The account's queue entry per tranche (owed and pulled): a tranche claim draws only
    /// on the claimant's own entry.
    pub queued: BTreeMap<Tranche, QueueEntry>,
    /// Floored κ·C of accepted, unfinalized books (outside every ownership denominator).
    pub pending_credit: SubAtomic,
    /// Finalized credit and recap-note coupons in 10⁻¹⁸ atomic units (ECONOMY §3.1).
    pub accumulator: SubAtomic,
    /// Atomic EDGE units issued so far: always `⌊accumulator / 10¹⁸⌋` (invariant 6).
    pub issued: Edge,
    /// Recap-note coupon units issued to this account (a separate issuance line).
    pub coupons: SubAtomic,
    /// Underwater boost credit issued to this account (a separate issuance line).
    #[serde(default)]
    pub boost: SubAtomic,
    /// Signed raw C of finalized priced books, earning or not, each floored to 10⁻¹⁸.
    pub raw_cost: SignedSubAtomic,
    /// Pending buckets and the eligible holding (ECONOMY §3.10).
    pub holding: Holding,
}

impl AccountView {
    /// Winnings queued across every tranche and not yet pulled.
    ///
    /// # Errors
    ///
    /// Overflow if the total does not fit in `i64` cents.
    pub fn queued_total(&self) -> Result<Cents, DomainError> {
        self.queued
            .values()
            .try_fold(Cents::ZERO, |total, entry| add(total, entry.unpulled()?))
    }

    /// Adds sub-atomic credit and issues the whole atomic units it completes:
    /// `⌊accumulator / 10¹⁸⌋ − issued`. Returns the units issued now.
    ///
    /// # Errors
    ///
    /// Overflow if the accumulator or the issued units do not fit.
    pub(crate) fn accrue(&mut self, credit: SubAtomic) -> Result<Edge, DomainError> {
        let accumulator = self
            .accumulator
            .checked_add(credit)
            .ok_or(DomainError::Overflow)?;
        let issued = accumulator.whole()?;
        let now = issued
            .0
            .checked_sub(self.issued.0)
            .ok_or(DomainError::Overflow)?;
        self.accumulator = accumulator;
        self.issued = issued;
        Ok(Edge(now))
    }
}

/// The epoch clock and the values the last closes posted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// The epoch every `accepted` and `finalized` must name (0 before the first close).
    pub open_epoch: Epoch,
    /// m posted by the last close (1.00 before the first close).
    pub posted_multiplier: Multiplier,
    /// The reward index after the last close, scaled by 10¹⁸.
    pub index: u128,
    /// The last hour-end record.
    pub last_hour: Option<HourClosed>,
    /// The genesis instant, set once by the genesis policy activation.
    pub genesis: Option<UnixTime>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            open_epoch: Epoch(0),
            posted_multiplier: Multiplier::ONE,
            index: 0,
            last_hour: None,
            genesis: None,
        }
    }
}

/// What the ledger knows of the genesis policy (D64): the deployment profile, κ and the
/// policy hash in force before any `policy_activated`. The journal never loads the quote
/// registry; a policy activation changes the hash only, never the profile or κ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Genesis {
    pub profile: Profile,
    /// EDGE per CHIP of exact C.
    pub kappa: u8,
    pub policy_hash: Digest,
    /// Immutable denomination bound by the genesis policy hash.
    #[serde(default, skip_serializing_if = "AtomicPerChip::is_cents")]
    pub atomic_per_chip: AtomicPerChip,
    /// The absolute amounts the ledger applies (ECONOMY §3.13), from the genesis policy's
    /// register; omitted when they are EDGE-1's, so EDGE-1 and pre-resize EDGE-2 state
    /// keeps its bytes.
    #[serde(
        default = "RegisterAmounts::edge1",
        skip_serializing_if = "RegisterAmounts::is_edge1"
    )]
    pub register: RegisterAmounts,
}

impl Genesis {
    /// The genesis of a deployment running `policy`.
    ///
    /// # Errors
    ///
    /// Fails if the policy cannot be encoded as canonical JSON.
    pub fn of(policy: &Policy) -> Result<Self, serde_json::Error> {
        Ok(Self {
            profile: policy.profile,
            kappa: policy.kappa,
            policy_hash: policy.hash()?,
            atomic_per_chip: policy.atomic_per_chip,
            register: policy.register().amounts,
        })
    }

    /// The genesis a journal was written under: the known version (under `profile` at
    /// `unit`) whose hash the journal's genesis activation names. `None` when the journal
    /// has no genesis activation or it names no known version.
    #[must_use]
    pub fn recorded(envelopes: &[Envelope], profile: Profile, unit: AtomicPerChip) -> Option<Self> {
        let hash = envelopes
            .iter()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::PolicyActivated(PolicyActivated {
                    policy_hash,
                    genesis: Some(_),
                    ..
                }) => Some(*policy_hash),
                _ => None,
            })?;
        let version = PolicyVersion::of_hash(profile, unit, hash)?;
        Self::of(&version.policy_at(profile, unit)).ok()
    }
}

/// Which term of an accepted quote disagrees with the ledger (D64).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteFault {
    /// The credit is not κ·C for an earning book with C > 0, or not 0 otherwise.
    Credit,
    /// The eligibility is not valid for the deployment profile.
    Eligibility,
    /// The policy hash is not the active one.
    PolicyHash,
}

impl QuoteFault {
    fn describe(self) -> &'static str {
        match self {
            Self::Credit => "the credit is not κ·C of an earning book with C > 0, or 0",
            Self::Eligibility => "the eligibility is not valid for this deployment's profile",
            Self::PolicyHash => "the policy hash is not the active policy",
        }
    }
}

impl std::fmt::Display for QuoteFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.describe())
    }
}

/// An event broke a ledger rule; the state is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    #[error("native draw contract for {book:?}: {detail}")]
    NativeDraw { book: BookId, detail: &'static str },
    #[error("the embedded Lightning Blackjack carry model is unavailable")]
    CarryModelUnavailable,
    #[error("carry model arithmetic: {0}")]
    CarryArithmetic(#[from] crate::economy::quote::carry::CarryError),
    #[error("Lightning Blackjack draw {0:?} already belongs to another fresh-shoe round")]
    DuplicateLightningDraw(DrawKey),
    #[error("account {0:?} already has an in-flight Lightning Blackjack round")]
    ConcurrentLightningRound(AccountId),
    #[error("book {0:?} was already accepted")]
    DuplicateBook(BookId),
    #[error("book {0:?} is unknown")]
    UnknownBook(BookId),
    #[error("book {book:?} cannot go from {from} to {event}")]
    InvalidTransition {
        book: BookId,
        from: &'static str,
        event: &'static str,
    },
    #[error("accepted quote id does not match its terms")]
    UnsealedQuote,
    #[error("accepted quote is inconsistent: {0}")]
    QuoteInconsistent(QuoteFault),
    #[error("a book not offered for value cannot be accepted")]
    NotOfferedForValue,
    #[error("accepted table {table} differs from the quoted game {quoted}")]
    TableMismatch { table: TableId, quoted: TableId },
    #[error("{event} names epoch {got:?} but the open epoch is {open:?}")]
    WrongEpoch {
        event: &'static str,
        open: Epoch,
        got: Epoch,
    },
    #[error("multiplier {0:?} is outside 1.00-1.25")]
    MultiplierOutOfRange(Multiplier),
    #[error("multiplier {got:?} differs from the posted {posted:?}")]
    MultiplierNotPosted { posted: Multiplier, got: Multiplier },
    #[error("settlement of {book:?} breaks its bounds: {detail}")]
    SettlementBounds { book: BookId, detail: &'static str },
    #[error("stake added to {book:?} exceeds the priced contingent stake {limit}")]
    ContingentStakeExceeded { book: BookId, limit: Cents },
    #[error("Lightning Blackjack carry of {book:?}: {detail}")]
    Carry { book: BookId, detail: &'static str },
    #[error("contract state of {book:?} is invalid: {detail}")]
    ContractState { book: BookId, detail: &'static str },
    #[error("finalized units {got} differ from the frozen credit {expected}")]
    CreditMismatch { expected: Ratio, got: Ratio },
    #[error("a void issues nothing, but names {0} units")]
    VoidUnits(Ratio),
    #[error("void refund {got} differs from principal plus fees {expected}")]
    RefundMismatch { expected: Cents, got: Cents },
    #[error("{what} holds {held}, less than the {needed} required")]
    Insufficient {
        what: &'static str,
        needed: Cents,
        held: Cents,
    },
    #[error("recap note {note:?}: {detail}")]
    Note { note: NoteId, detail: &'static str },
    #[error("admission: {0}")]
    Admission(&'static str),
    #[error("policy: {0}")]
    Policy(&'static str),
    #[error("hour {got:?} does not follow the last closed hour {last:?}")]
    HourOutOfOrder { last: Option<Tranche>, got: Tranche },
    #[error("hour-end queue state {got:?} differs from the ledger's {expected:?}")]
    QueueMismatch {
        expected: QueueState,
        got: QueueState,
    },
    #[error("{event} field {field} is {got} but the ledger derives {expected}")]
    DerivedMismatch {
        event: &'static str,
        field: &'static str,
        expected: String,
        got: String,
    },
    #[error("payout queue: {0}")]
    Queue(&'static str),
    #[error("genesis: {0}")]
    Genesis(&'static str),
    #[error("epoch close breaks its bounds: {0}")]
    CloseBounds(&'static str),
    #[error("refused event: {0}")]
    Refusal(&'static str),
    #[error("{0} amount must not be negative")]
    NegativeAmount(&'static str),
    #[error("model input arithmetic: {0}")]
    ModelArithmetic(edge_math::MathError),
    #[error("no close record for epoch {0:?}, whose bucket has activated")]
    MissingClose(Epoch),
    #[error("genesis unit {policy_unit} differs from requested unit {requested_unit}")]
    AtomicUnitMismatch {
        policy_unit: u64,
        requested_unit: u64,
    },
    #[error("genesis unit {policy_unit} differs from model input unit {model_unit}")]
    ModelUnitMismatch { policy_unit: u64, model_unit: u128 },
    #[error("ledger arithmetic overflowed")]
    Overflow,
}

impl From<RatioError> for DomainError {
    fn from(_: RatioError) -> Self {
        Self::Overflow
    }
}

pub(crate) fn add(a: Cents, b: Cents) -> Result<Cents, DomainError> {
    a.checked_add(b).ok_or(DomainError::Overflow)
}

/// `held − needed`, refused when `held` cannot cover it.
pub(crate) fn take(what: &'static str, held: Cents, needed: Cents) -> Result<Cents, DomainError> {
    if needed > held {
        return Err(DomainError::Insufficient { what, needed, held });
    }
    held.checked_sub(needed).ok_or(DomainError::Overflow)
}

pub(crate) fn non_negative(event: &'static str, amount: Cents) -> Result<(), DomainError> {
    if amount.0 < 0 {
        return Err(DomainError::NegativeAmount(event));
    }
    Ok(())
}

/// The projected ledger state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerState {
    /// Atomic units per CHIP in this computational reference; legacy journals use cents.
    #[serde(default = "legacy_scale", skip_serializing_if = "is_legacy_scale")]
    pub atomic_per_chip: u64,
    /// The genesis policy: profile, κ and the hash in force before any activation.
    pub genesis: Genesis,
    pub books: BTreeMap<BookId, BookRecord>,
    /// Source-bound public Craps roll lifecycle; absent on legacy journal projections.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub craps: BTreeMap<AccountId, crate::craps::continuation::Record>,
    pub accounts: BTreeMap<AccountId, AccountView>,
    /// House-side custody buckets.
    pub custody: Custody,
    /// Queue tranches by settlement hour.
    pub tranches: BTreeMap<Tranche, TrancheRecord>,
    /// Income harvested into the queue per hour, over the trailing 24 hours.
    pub queue_inflow: BTreeMap<Tranche, Cents>,
    /// Outstanding recap-note principal per note (zero once repaid).
    pub notes: BTreeMap<NoteId, Cents>,
    /// The note facility drawn so far and each note's terms and coupon accrual.
    #[serde(default)]
    pub recap: Recap,
    pub clock: Clock,
    /// EDGE supply: activated credit, pending epoch totals and close records.
    pub supply: Supply,
    /// Model values hour ends and closes read (buffer, averages, floor anchors).
    pub model: ModelState,
    /// The hourly model inputs and their windows (ECONOMY §3.3).
    pub inputs: ModelInputs,
    /// Open books, the hour's accepted max profit per table and K at the hour's start
    /// (ECONOMY §3.4).
    #[serde(default)]
    pub exposure: Exposure,
    /// Trailing costs, cumulative costs by payer, sweeps and cost subsidies (ECONOMY §3.12).
    #[serde(default)]
    pub treasury: TreasuryLedger,
    /// The underwater boost: Σ of the open epoch, the episode and the rolling budget.
    #[serde(default)]
    pub boost: BoostState,
    /// The halt in force, if admission is halted.
    pub halt: Option<Admission>,
    /// Activated policy hashes by effective epoch.
    pub policies: BTreeMap<Epoch, Digest>,
    #[serde(
        default,
        skip_serializing_if = "crate::economy::journal::policy::Versions::is_empty"
    )]
    pub versions: crate::economy::journal::policy::Versions,
    #[serde(
        default,
        skip_serializing_if = "crate::economy::journal::halt::HaltState::is_empty"
    )]
    pub halts: crate::economy::journal::halt::HaltState,
    #[serde(
        default,
        skip_serializing_if = "crate::economy::journal::winddown::WindDown::is_empty"
    )]
    pub winddown: crate::economy::journal::winddown::WindDown,
    pub refused: u64,
}

impl LedgerState {
    /// Checks canonical denomination metadata without interpreting rejected payloads.
    pub(crate) fn check_unit_coherence(&self) -> Result<(), DomainError> {
        self.check_unit(self.atomic_per_chip)?;
        self.inputs.check_unit(self.genesis.atomic_per_chip)?;
        for version in self.versions.0.values() {
            self.check_unit(version.policy.atomic_per_chip.get())?;
        }
        for (book, record) in &self.books {
            self.check_book_unit(*book, record)?;
        }
        Ok(())
    }

    fn check_book_unit(&self, book: BookId, record: &BookRecord) -> Result<(), DomainError> {
        if let Some(plan) = &record.draw_plan {
            super::native_draw::check_unit(self.atomic_per_chip, book, plan)?;
        }
        self.check_blackjack_record(book, record)?;
        self.check_boosted_record(book, record)?;
        self.check_baccarat_record(book, record)?;
        self.check_dragon_record(book, record)
    }

    fn check_baccarat_record(&self, book: BookId, record: &BookRecord) -> Result<(), DomainError> {
        if let Some(plan) = &record.baccarat_continuation {
            plan.validate_record(self.atomic_per_chip, book, record)?;
            let prior = self.books.range(..book).rev().find_map(|(_, previous)| {
                previous.baccarat_continuation.as_ref().filter(|previous| {
                    previous.account() == record.account
                        && previous.transition().before().seat()
                            == plan.transition().before().seat()
                })
            });
            plan.check_predecessor(prior)?;
        }
        Ok(())
    }

    fn check_boosted_record(&self, book: BookId, record: &BookRecord) -> Result<(), DomainError> {
        if let Some(plan) = &record.boosted_continuation {
            plan.validate_record(self.atomic_per_chip, book, record)?;
            let prior = self.books.range(..book).rev().find_map(|(_, previous)| {
                previous.boosted_continuation.as_ref().filter(|previous| {
                    previous.account() == record.account
                        && previous.transition().before().variant()
                            == plan.transition().before().variant()
                })
            });
            plan.check_predecessor(prior)?;
        }
        Ok(())
    }

    fn check_dragon_record(&self, book: BookId, record: &BookRecord) -> Result<(), DomainError> {
        if let Some(plan) = &record.dragon_continuation {
            plan.validate_record(self.atomic_per_chip, book, record)?;
            let prior = self.books.range(..book).rev().find_map(|(_, previous)| {
                (previous.account == record.account)
                    .then_some(previous.dragon_continuation.as_ref())
                    .flatten()
            });
            plan.check_predecessor(prior)?;
        }
        Ok(())
    }

    pub(crate) fn check_unit(&self, unit: u64) -> Result<(), DomainError> {
        let policy_unit = self.genesis.atomic_per_chip.get();
        if unit != policy_unit {
            return Err(DomainError::AtomicUnitMismatch {
                policy_unit,
                requested_unit: unit,
            });
        }
        Ok(())
    }

    /// An empty ledger for a deployment with this genesis.
    #[must_use]
    pub fn new(genesis: Genesis) -> Self {
        let atomic_per_chip = genesis.atomic_per_chip.get();
        // AtomicPerChip already bounds the larger 306,250-CHIP genesis stake.
        let buffer = crate::economy::wide::ModelMoney::from_u128(
            u128::from(atomic_per_chip) * u128::from(whole(genesis.register.minimum_buffer)),
        );
        Self {
            atomic_per_chip,
            genesis,
            books: BTreeMap::new(),
            craps: BTreeMap::new(),
            accounts: BTreeMap::new(),
            custody: Custody::default(),
            tranches: BTreeMap::new(),
            queue_inflow: BTreeMap::new(),
            notes: BTreeMap::new(),
            recap: Recap::default(),
            clock: Clock::default(),
            supply: Supply::default(),
            model: ModelState {
                buffer,
                star: buffer,
                ..ModelState::default()
            },
            inputs: ModelInputs::for_register(genesis.atomic_per_chip, &genesis.register),
            exposure: Exposure::default(),
            treasury: TreasuryLedger::default(),
            boost: BoostState::default(),
            halt: None,
            policies: BTreeMap::new(),
            versions: crate::economy::journal::policy::Versions::default(),
            halts: crate::economy::journal::halt::HaltState::default(),
            winddown: crate::economy::journal::winddown::WindDown::default(),
            refused: 0,
        }
    }

    /// An empty reference ledger computing at its genesis policy's atomic precision.
    /// # Errors
    /// The requested scale differs from the immutable genesis policy unit.
    pub fn at_atomic_scale(genesis: Genesis, scale: u64) -> Result<Self, DomainError> {
        if scale != genesis.atomic_per_chip.get() {
            return Err(DomainError::AtomicUnitMismatch {
                policy_unit: genesis.atomic_per_chip.get(),
                requested_unit: scale,
            });
        }
        Ok(Self::new(genesis))
    }

    /// The virtual genesis stake in this ledger's declared atomic units.
    /// # Errors
    /// The declared scale cannot represent the stake.
    pub fn genesis_stake(&self) -> Result<Edge, DomainError> {
        scaled_constant(
            whole(self.register().genesis_stake_edge),
            self.atomic_per_chip,
        )
        .map(Edge)
    }

    /// The absolute amounts this ledger applies: its genesis register (ECONOMY §3.13).
    #[must_use]
    pub const fn register(&self) -> &RegisterAmounts {
        &self.genesis.register
    }

    /// A register amount, given in hundredths of whole units, in this ledger's atomic units.
    pub(crate) fn register_amount(&self, hundredths: i64) -> Result<Cents, DomainError> {
        scaled_constant(whole(hundredths), self.atomic_per_chip).map(Cents)
    }

    /// The policy hash every `accepted` must bind: the latest activation effective at the
    /// open epoch, or the genesis hash before any.
    #[must_use]
    pub fn active_policy(&self) -> Digest {
        self.policies
            .range(..=self.clock.open_epoch)
            .next_back()
            .map_or(self.genesis.policy_hash, |(_, hash)| *hash)
    }

    /// Applies one event atomically: a pure dispatch to one handler per kind.
    ///
    /// # Errors
    ///
    /// The [`DomainError`] of the first ledger rule the event breaks; the state is
    /// then unchanged.
    pub(crate) fn apply_craps_base(&mut self, event: &EconomicEvent) -> Result<(), DomainError> {
        self.check_pending_award(event)?;
        match event {
            EconomicEvent::Deposited(e) => self.deposit(e),
            EconomicEvent::Withdrawn(e) => self.withdraw(e),
            EconomicEvent::Accepted(e) => self.accept(e),
            EconomicEvent::Refused(e) => self.refuse(e),
            EconomicEvent::StakeAdded(_)
            | EconomicEvent::CrapsStarted(_)
            | EconomicEvent::CrapsFinished(_)
            | EconomicEvent::ContractAdvanced(_)
            | EconomicEvent::BlackjackDecision(_) => self.apply_live_book(event),
            EconomicEvent::Settled(e) => self.settle_winddown(e),
            EconomicEvent::Finalized(e) => self.finalize(e),
            EconomicEvent::Voided(e) => self.void_winddown(e),
            EconomicEvent::CarryBooked(e) => self.book_carry(e),
            EconomicEvent::CarryForfeited(e) => self.forfeit_carry(e),
            EconomicEvent::QueuePaid(e) => self.pay_queue(e),
            EconomicEvent::CapitalEvent(e) => self.capital(e),
            EconomicEvent::CouponIssued(e) => self.issue_coupon(e),
            EconomicEvent::HourClosed(e) => self.close_hour(e),
            EconomicEvent::EpochClosed(e) => self.close_epoch(e),
            EconomicEvent::CostPaid(e) => self.pay_cost(e),
            EconomicEvent::Claimed(e) => self.claim(e),
            EconomicEvent::Swept(e) => self.sweep(e.amount),
            EconomicEvent::SolDonated(e) => self.receive_sol(e.amount),
            EconomicEvent::PolicyActivated(e) => self.activate_policy(e),
            EconomicEvent::PolicyPublished(e) => self.publish_policy(e),
            EconomicEvent::AdmissionHalted(e) => self.governed_halt(*e),
            EconomicEvent::AdmissionResumed(e) => self.governed_resume(*e),
            EconomicEvent::FaultReported(e) => self.record_fault(e),
            EconomicEvent::WindDownAnnounced(e) => self.announce_winddown(*e),
            EconomicEvent::WindDownStarted(e) => self.start_winddown(*e),
            EconomicEvent::WindDownPaid(e) => self.pay_winddown(*e),
            EconomicEvent::WindDownCompleted(e) => self.complete_winddown(*e),
        }
    }

    fn apply_live_book(&mut self, event: &EconomicEvent) -> Result<(), DomainError> {
        match event {
            EconomicEvent::CrapsStarted(_) | EconomicEvent::CrapsFinished(_) => Err(
                crate::craps::continuation::invalid("unexpected Craps lifecycle"),
            ),
            EconomicEvent::StakeAdded(e) => self.add_stake(e),
            EconomicEvent::BlackjackDecision(e) => self.decide_blackjack(e),
            EconomicEvent::ContractAdvanced(e) => self.advance(e),
            EconomicEvent::Deposited(_)
            | EconomicEvent::Withdrawn(_)
            | EconomicEvent::Accepted(_)
            | EconomicEvent::Refused(_)
            | EconomicEvent::Settled(_)
            | EconomicEvent::Finalized(_)
            | EconomicEvent::Voided(_)
            | EconomicEvent::CarryBooked(_)
            | EconomicEvent::CarryForfeited(_)
            | EconomicEvent::QueuePaid(_)
            | EconomicEvent::CapitalEvent(_)
            | EconomicEvent::CouponIssued(_)
            | EconomicEvent::HourClosed(_)
            | EconomicEvent::EpochClosed(_)
            | EconomicEvent::CostPaid(_)
            | EconomicEvent::Claimed(_)
            | EconomicEvent::Swept(_)
            | EconomicEvent::SolDonated(_)
            | EconomicEvent::PolicyActivated(_)
            | EconomicEvent::PolicyPublished(_)
            | EconomicEvent::AdmissionHalted(_)
            | EconomicEvent::AdmissionResumed(_)
            | EconomicEvent::FaultReported(_)
            | EconomicEvent::WindDownAnnounced(_)
            | EconomicEvent::WindDownStarted(_)
            | EconomicEvent::WindDownPaid(_)
            | EconomicEvent::WindDownCompleted(_) => self.apply(event),
        }
    }

    /// Debt owed to queued winners: `Σ (T_w − P_w)`. A claim on house cash, not custody.
    ///
    /// # Errors
    ///
    /// Overflow if the debt does not fit in `i64` cents.
    pub fn queue_debt(&self) -> Result<Cents, DomainError> {
        self.tranches
            .values()
            .try_fold(Cents::ZERO, |total, tranche| add(total, tranche.unpaid()?))
    }

    /// Whether no unpaid debt, unsealed tranche or unclaimed credit remains (D90).
    ///
    /// # Errors
    ///
    /// Overflow in a tranche's counters.
    pub fn is_queue_empty(&self) -> Result<bool, DomainError> {
        for (hour, record) in &self.tranches {
            if record.unpaid()?.0 > 0 || record.unpulled()?.0 > 0 || !self.is_sealed(*hour) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The queue's debt and its oldest unpaid or still-open funding tranche.
    /// Fully funded sealed credits remain live for D90 until claimed, but do not
    /// prevent funding later tranches.
    ///
    /// # Errors
    ///
    /// Overflow if the debt does not fit in `i64` cents.
    pub fn queue_state(&self) -> Result<QueueState, DomainError> {
        let mut head = None;
        for (tranche, record) in &self.tranches {
            if record.unpaid()?.0 > 0 || !self.is_sealed(*tranche) {
                head = Some(*tranche);
                break;
            }
        }
        Ok(QueueState {
            debt: self.queue_debt()?,
            head,
        })
    }

    /// Paid-but-unpulled tranche credits, `Σ (P_w − claimed_w)`.
    ///
    /// # Errors
    ///
    /// Overflow if the credits do not fit in `i64` cents.
    pub fn unpulled_tranche_credits(&self) -> Result<Cents, DomainError> {
        self.tranches
            .values()
            .try_fold(Cents::ZERO, |total, tranche| {
                add(total, tranche.unpulled()?)
            })
    }

    pub(crate) fn account(&self, id: AccountId) -> AccountView {
        self.accounts.get(&id).cloned().unwrap_or_default()
    }

    pub(crate) fn book(&self, id: BookId) -> Result<&BookRecord, DomainError> {
        self.books.get(&id).ok_or(DomainError::UnknownBook(id))
    }

    pub(crate) fn check_epoch(&self, event: &'static str, got: Epoch) -> Result<(), DomainError> {
        let open = self.clock.open_epoch;
        if got != open {
            return Err(DomainError::WrongEpoch { event, open, got });
        }
        Ok(())
    }

    fn refuse(&mut self, e: &Refused) -> Result<(), DomainError> {
        match (e.reason.is_numeric(), e.live_limit) {
            (true, Some(limit)) => non_negative("refused", limit)?,
            (true, None) => return Err(DomainError::Refusal("a numeric reason needs its limit")),
            (false, Some(_)) => {
                return Err(DomainError::Refusal(
                    "only a numeric reason carries a limit",
                ));
            }
            (false, None) => {}
        }
        self.refused = self.refused.checked_add(1).ok_or(DomainError::Overflow)?;
        Ok(())
    }
}

impl BookRecord {
    pub(crate) fn chance_is_frozen(&self) -> bool {
        self.draw_plan.is_some()
            || self.dragon_continuation.is_some()
            || self.baccarat_continuation.is_some()
            || self.boosted_continuation.is_some()
            || self.blackjack_continuation.is_some()
    }
}

impl LedgerState {
    fn check_blackjack_record(&self, book: BookId, r: &BookRecord) -> Result<(), DomainError> {
        if let Some(plan) = &r.blackjack_continuation {
            plan.validate_record(self.atomic_per_chip, book, r)?;
            let previous = self
                .books
                .range(..book)
                .rev()
                .find_map(|(_, p)| (p.account == r.account && p.table == r.table).then_some(p));
            plan.check_predecessor(previous)?;
        } else if !r.blackjack_actions.is_empty() {
            return Err(crate::economy::blackjack_continuation::invalid(
                book,
                "unbound decisions",
            ));
        }
        Ok(())
    }
}
