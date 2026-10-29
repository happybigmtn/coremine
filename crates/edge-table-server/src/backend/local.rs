//! The local ledger: the in-process EDGE economy owner, consumed through its published
//! adapter contract (`Wallet::preview`, `Wallet::preflight`, `Wallet::play_recoverable`),
//! its quote service and its journal. It settles at admission, so an intent's whole
//! lifecycle is ready when [`LedgerBackend::admit`] returns.
//!
//! Each identity also has a wallet outside custody, the local stand-in for its own
//! associated token account: it opens holding the identity's mined COREMINE, a deposit moves
//! COREMINE from it into custody (the economy's `deposited`, an external inflow) and a
//! withdrawal pays back into it (`withdrawn`). It is the only destination a withdrawal has.
//! Its movements are kept as [`WalletEntry`] records, exported beside the journal, so the
//! wallet and custody can be reconciled in COREMINE after every event.
//!
//! The development ledger is the economy's reproducible in-memory qualification owner: a
//! fixed seed fixes native chance, and an injected clock fixes economic time, so a transcript
//! replays to the identical journal. Its seed is private to the server (a transcript holds
//! only its digest) because it determines every future draw.
use super::{
    AccountOp, AccountResult, AccountView, Admissibility, BackendError, BackendRefusal,
    EdgeFigures, IdentityId, Intent, LedgerBackend, Lifecycle, LiveLimit, QuoteView, RunQuoteView,
    RunRoundStep, RunStarted, ShapeLimits,
};
use crate::{
    house_view::HouseView,
    protocol::Unit,
    seat::{
        caught_up_since, expected_cost, history_mark, journal_mark, journaled_live_limit,
        rule_name, CaughtUp, ChanceRoot, PayableRecord, Step, TableSeat,
    },
};
use craps_terminal::economy::{
    adapter::{refusal_reason, NativePlay, Wallet},
    admission::{self, Verdict, Wager},
    clock::Clock,
    journal::events::{Envelope, RefusalReason, TransferSource},
    owner::{Economy, EconomyError, QualificationSeed},
    quote::{
        policy::PolicyVersion,
        types::{Pricing, QuoteRequest},
        validate::ValidateBook,
        QuoteService,
    },
    ratio::Ratio,
    run_draw::NativeInputs,
    run_preflight::RunPreflightError,
    run_pricing::{price_run, RunCeilings, RunLedger, RunPolicy, RunPricingError, RunQuote},
    run_session::{RunError, RunStopReason},
    units::{Cents, SUB_ATOMIC_PER_ATOMIC},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::{cell::RefCell, rc::Rc};

/// The development identity every local session plays as in this slice.
pub const DEVELOPMENT: IdentityId = IdentityId(1);

/// The local ledger's currency: hundredths of a local COREMINE, written `CMLOC`.
pub const SYMBOL: &str = "CMLOC";

/// What the development identity's wallet opens holding: 1,000.00 CMLOC of mined COREMINE.
pub const MINED_OPENING: i64 = 100_000;

/// One movement of an identity's wallet, the local stand-in for its own token account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletEntry {
    pub identity: u32,
    pub kind: WalletMove,
    /// Atomic units moved, positive.
    pub amount: i64,
    /// The wallet's balance after the movement.
    pub balance: i64,
    /// The tournament a buy-in, prize or refund belongs to (Tournament Mode's escrow).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tournament: Option<String>,
}

/// Why a wallet's balance moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletMove {
    /// Mined COREMINE arrived from outside (the miner's collected rewards).
    Mined,
    /// A deposit into custody left the wallet.
    Deposit,
    /// A withdrawal from custody arrived in the wallet.
    Withdrawal,
    /// A tournament buy-in left the wallet for the tournament's escrow (outside EDGE
    /// custody).
    BuyIn,
    /// A tournament prize arrived from the tournament's escrow.
    Prize,
    /// A buy-in came back from the tournament's escrow in full.
    Refund,
}

impl WalletMove {
    /// Whether the movement takes COREMINE out of the wallet.
    #[must_use]
    pub fn leaves(self) -> bool {
        matches!(self, Self::Deposit | Self::BuyIn)
    }
}

/// Every identity's wallet movements in the order they happened (one log, so an export that
/// appends what is new stays in order with several identities).
type Wallets = Rc<RefCell<Vec<WalletEntry>>>;

/// Reads every identity's wallet movements.
pub struct WalletHandle(Wallets);

impl WalletHandle {
    /// Every wallet movement so far, in order.
    #[must_use]
    pub fn entries(&self) -> Vec<WalletEntry> {
        self.0.borrow().clone()
    }

    /// The wallet movements after the first `count`, in order (none past the end): what an
    /// export that has written `count` still has to append, without copying the rest.
    #[must_use]
    pub fn entries_since(&self, count: usize) -> Vec<WalletEntry> {
        self.0
            .borrow()
            .get(count..)
            .map(<[_]>::to_vec)
            .unwrap_or_default()
    }
}

/// Moves COREMINE between identities' wallets and tournament escrows (Tournament Mode): a
/// buy-in leaves a wallet for its tournament's escrow, a prize or a refund returns to one.
/// The escrow is outside EDGE custody: no game income, house cash, queue or EDGE. Its balance
/// is read from the same wallet log, so the wallet-and-escrow reconciliation is exact.
#[derive(Clone)]
pub struct EscrowHandle(Wallets);

impl EscrowHandle {
    /// The wallet balance of `identity` now (0 for an identity with no wallet yet).
    #[must_use]
    pub fn wallet(&self, identity: IdentityId) -> i64 {
        balance_of(&self.0.borrow(), identity)
    }

    /// Moves `amount` for `tournament`: a buy-in out of the wallet (refused `wallet_balance`
    /// with the wallet's room when it holds less), a prize or refund into it. Returns the
    /// wallet's balance after the move.
    ///
    /// # Errors
    /// A non-positive amount, a buy-in above the wallet, or a kind that is not an escrow move.
    pub fn transfer(
        &self,
        identity: IdentityId,
        kind: WalletMove,
        amount: i64,
        tournament: &str,
    ) -> Result<i64, BackendRefusal> {
        if amount <= 0 {
            return Err(non_positive("tournament transfer"));
        }
        if !matches!(
            kind,
            WalletMove::BuyIn | WalletMove::Prize | WalletMove::Refund
        ) {
            return Err(BackendRefusal {
                reason: "Only buy-ins, prizes and refunds move through a tournament escrow".into(),
                rule: "tournament_command".into(),
                live_limit: None,
            });
        }
        let wallet = self.wallet(identity);
        if kind == WalletMove::BuyIn && amount > wallet {
            return Err(BackendRefusal {
                reason: format!(
                    "The buy-in is {amount} and the wallet holds {wallet}; withdraw from the \
                     casino first"
                ),
                rule: "wallet_balance".into(),
                live_limit: Some(wallet),
            });
        }
        let balance = if kind.leaves() {
            wallet - amount
        } else {
            wallet + amount
        };
        self.0.borrow_mut().push(WalletEntry {
            identity: identity.0,
            kind,
            amount,
            balance,
            tournament: Some(tournament.to_owned()),
        });
        Ok(balance)
    }

    /// The escrow balance of `tournament`: Σ buy-ins − Σ prizes − Σ refunds.
    #[must_use]
    pub fn escrow(&self, tournament: &str) -> i64 {
        self.0
            .borrow()
            .iter()
            .filter(|entry| entry.tournament.as_deref() == Some(tournament))
            .map(|entry| match entry.kind {
                WalletMove::BuyIn => entry.amount,
                WalletMove::Prize | WalletMove::Refund => -entry.amount,
                WalletMove::Mined | WalletMove::Deposit | WalletMove::Withdrawal => 0,
            })
            .sum()
    }

    /// The escrow moves of `tournament`, in order.
    #[must_use]
    pub fn moves(&self, tournament: &str) -> Vec<WalletEntry> {
        self.0
            .borrow()
            .iter()
            .filter(|entry| entry.tournament.as_deref() == Some(tournament))
            .cloned()
            .collect()
    }
}

fn balance_of(entries: &[WalletEntry], identity: IdentityId) -> i64 {
    entries
        .iter()
        .rev()
        .find(|entry| entry.identity == identity.0)
        .map_or(0, |entry| entry.balance)
}

/// The in-process economy behind the seam.
pub struct LocalLedger {
    wallet: Wallet,
    seats: BTreeMap<IdentityId, Wallet>,
    wallets: Wallets,
    pending: BTreeMap<Intent, Vec<Lifecycle>>,
    next_intent: u64,
    /// Whether [`Self::seat_for`] has given the genesis player account away.
    player_seated: bool,
    /// The development seed, from which table chance is derived; never serialized.
    chance: Rc<ChanceRoot>,
    /// The seated identity's drawn books the economy has not settled yet.
    owed: Rc<RefCell<Vec<PayableRecord>>>,
    /// Books the economy's catch-up settled during this ledger's ticks (S14-B2), shared by
    /// every handle on the economy, for the seat of their account to hand to its session.
    caught_up: Rc<RefCell<Vec<CaughtUp>>>,
    /// The currency's symbol: `CMLOC`, or `pts` on a tournament ledger (Q126).
    symbol: &'static str,
}

/// A tournament ledger's currency: points, hundredths like CMLOC, with no value.
pub const POINTS: &str = "pts";

/// Reads the local ledger's journal.
pub struct JournalHandle(Wallet);

impl JournalHandle {
    /// Every envelope the ledger has journaled.
    #[must_use]
    pub fn envelopes(&self) -> Vec<Envelope> {
        self.0.economy().log().to_vec()
    }

    /// The envelopes after the first `count`, in order (none past the end).
    #[must_use]
    pub fn envelopes_since(&self, count: usize) -> Vec<Envelope> {
        self.0
            .economy()
            .log()
            .get(count..)
            .map(<[_]>::to_vec)
            .unwrap_or_default()
    }
}

/// The digest a transcript records in place of the seed.
#[must_use]
pub fn seed_digest(seed: &[u8; 32]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"edge-table-server-dev-seed-v1");
    hash.update(seed);
    crate::hex(&hash.finalize())
}

/// The game's table rules as the quote service's generic hook takes them.
struct Rules<'a>(&'a dyn ValidateBook);

impl ValidateBook for Rules<'_> {
    fn validate_book(
        &self,
        request: &QuoteRequest,
    ) -> Result<(), craps_terminal::economy::quote::validate::InvalidBook> {
        self.0.validate_book(request)
    }
}

fn failed(error: impl std::fmt::Display) -> BackendError {
    BackendError(error.to_string())
}

fn non_positive(what: &str) -> BackendRefusal {
    BackendRefusal {
        reason: format!("A {what} must be a positive amount"),
        rule: "non_positive_amount".into(),
        live_limit: None,
    }
}

/// `sub` 10⁻¹⁸ atomic units as an exact ratio of atomic units, in lowest terms.
fn exact_atomic(sub: u128) -> String {
    let (mut a, mut b) = (sub, SUB_ATOMIC_PER_ATOMIC);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    match (sub / a.max(1), SUB_ATOMIC_PER_ATOMIC / a.max(1)) {
        (0, _) => "0".into(),
        (n, 1) => n.to_string(),
        (n, d) => format!("{n}/{d}"),
    }
}

fn refusal(reason: RefusalReason, live_limit: Option<i64>) -> BackendRefusal {
    BackendRefusal {
        reason: refusal_reason(reason).into(),
        rule: rule_name(reason),
        live_limit,
    }
}

/// A flat, stop-free Run policy of `rounds` rounds of the book, or the refusal of its length
/// above `ceiling`, the ledger's own (D130).
fn flat_policy(ceiling: u32, rounds: u32) -> Result<RunPolicy, BackendRefusal> {
    if rounds == 0 || rounds > ceiling {
        return Err(BackendRefusal {
            reason: format!("A committed Run is 1 to {ceiling} rounds on this ledger"),
            rule: "run_length".into(),
            live_limit: Some(i64::from(ceiling)),
        });
    }
    RunPolicy::flat(1, rounds).map_err(|error| pricing_refusal(&error))
}

/// A Run pricing refusal; a length refusal names the ceiling and a state over the fixed
/// budget the longest Run of the book that fits, as its live room.
fn pricing_refusal(error: &RunPricingError) -> BackendRefusal {
    let live_limit = match error {
        RunPricingError::LengthAboveCeiling { ceiling } => Some(i64::from(*ceiling)),
        RunPricingError::RunStateOverBudget { longest } => Some(i64::from(*longest)),
        _ => None,
    };
    BackendRefusal {
        reason: error.to_string(),
        rule: error.refusal_reason().into(),
        live_limit,
    }
}

fn pricing_changed() -> BackendRefusal {
    BackendRefusal {
        reason: "The Run's pricing changed before the next round".into(),
        rule: "quote_changed".into(),
        live_limit: None,
    }
}

/// A Run session refusal as the protocol names it: the binding rule and its live room.
fn run_refusal(error: &RunError) -> BackendRefusal {
    match error {
        RunError::Preflight(RunPreflightError::Refused {
            reason, live_limit, ..
        }) => refusal(*reason, live_limit.map(|cents| cents.0)),
        RunError::Pricing(error) | RunError::Preflight(RunPreflightError::Pricing(error)) => {
            pricing_refusal(error)
        }
        RunError::Overflow => pricing_refusal(&RunPricingError::QuoteOverflow),
        RunError::AlreadyActive => BackendRefusal {
            reason: "A Run is already open".into(),
            rule: "run_open".into(),
            live_limit: Some(0),
        },
        RunError::PricingChanged => pricing_changed(),
        other => BackendRefusal {
            reason: other.to_string(),
            rule: "run_refused".into(),
            live_limit: None,
        },
    }
}

/// Why the Run session ended a Run before a round, as a refusal (`None`: it completed or
/// was cancelled).
fn stop_refusal(reason: RunStopReason) -> Option<BackendRefusal> {
    match reason {
        RunStopReason::Completed | RunStopReason::Cancelled => None,
        RunStopReason::Refused(reason) => Some(refusal(reason, None)),
        RunStopReason::InsufficientLiquidFunds => {
            Some(refusal(RefusalReason::InsufficientBalance, None))
        }
        RunStopReason::PricingChanged => Some(pricing_changed()),
        RunStopReason::StopLoss | RunStopReason::TakeProfit | RunStopReason::Voided => {
            Some(BackendRefusal {
                reason: format!("The Run ended: {reason:?}"),
                rule: "run_ended".into(),
                live_limit: None,
            })
        }
    }
}

/// The sum of the Run's round credits, exactly.
fn run_credit(quote: &RunQuote) -> Result<Ratio, BackendRefusal> {
    quote
        .rounds
        .iter()
        .try_fold(Ratio::ZERO, |sum, round| {
            sum.checked_add(round.terms.credit)
        })
        .map_err(|_| pricing_refusal(&RunPricingError::QuoteOverflow))
}

/// One round's figures, the Run's totals and the backend's verdict.
fn run_view(
    rounds: u32,
    quote: &RunQuote,
    admissibility: Admissibility,
) -> Result<RunQuoteView, BackendRefusal> {
    let overflow = || pricing_refusal(&RunPricingError::QuoteOverflow);
    let first = quote.rounds.first().ok_or_else(overflow)?;
    let total_stake = quote
        .rounds
        .iter()
        .try_fold(Cents::ZERO, |sum, round| sum.checked_add(round.terms.stake))
        .ok_or_else(overflow)?;
    Ok(RunQuoteView {
        rounds,
        stake: first.terms.stake.0,
        fees: first.terms.fees.0,
        total_stake: total_stake.0,
        expected_cost: quote.cost.to_string(),
        credit: run_credit(quote)?.to_string(),
        sum_max_profit: quote.sum_max_profit.0,
        worst_outlay: quote.worst_outlay.0,
        max_liability: quote.max_liability.0,
        admissibility,
    })
}

/// A Run refused before it was priced: its figures are zero and the refusal says why.
fn refused_run(rounds: u32, refusal: BackendRefusal) -> RunQuoteView {
    RunQuoteView {
        rounds,
        stake: 0,
        fees: 0,
        total_stake: 0,
        expected_cost: "0".into(),
        credit: "0".into(),
        sum_max_profit: 0,
        worst_outlay: 0,
        max_liability: 0,
        admissibility: Admissibility::Refused(refusal),
    }
}

impl LocalLedger {
    /// A fresh development ledger at the clock's instant: a COREMINE instance, so it runs
    /// EDGE-2, with the development identity seated on the economy's player account (opened
    /// with its opening deposit).
    ///
    /// # Errors
    /// The economy's genesis failed.
    pub fn development(clock: impl Clock + 'static, seed: [u8; 32]) -> Result<Self, BackendError> {
        let economy = Economy::genesis_qualification_under(
            PolicyVersion::COREMINE,
            clock,
            QualificationSeed::new(seed),
        )
        .map_err(failed)?;
        Ok(Self::on_economy(economy, seed))
    }

    /// A development ledger on `economy` (one already opened, such as a durable log a
    /// fault-injection test arms its clock over), with the development identity seated on
    /// its player account and table chance derived from `seed`.
    #[must_use]
    pub fn on_economy(economy: Economy, seed: [u8; 32]) -> Self {
        let wallet = Wallet::new(economy);
        let opening = WalletEntry {
            identity: DEVELOPMENT.0,
            kind: WalletMove::Mined,
            amount: MINED_OPENING,
            balance: MINED_OPENING,
            tournament: None,
        };
        Self {
            seats: BTreeMap::from([(DEVELOPMENT, wallet.clone())]),
            wallets: Rc::new(RefCell::new(vec![opening])),
            wallet,
            pending: BTreeMap::new(),
            next_intent: 1,
            player_seated: false,
            chance: Rc::new(ChanceRoot::new(seed)),
            owed: Rc::default(),
            caught_up: Rc::default(),
            symbol: SYMBOL,
        }
    }

    /// This development ledger after an opt-in house donation of `amount` (the economy's
    /// published `Economy::donate`, journaled as a donation), which raises the house capacity
    /// every admission rule reads. Development only: the stock ledger opens at genesis
    /// capacity, where A1 refuses even one 0.01 card of a game whose single card can return
    /// 10,000× its price (CR-MB1). A run that uses it records the amount in its transcript
    /// header, so a replay rebuilds the same ledger.
    ///
    /// # Errors
    /// The economy refused the donation (a non-positive amount).
    pub fn with_house_donation(self, amount: Cents) -> Result<Self, BackendError> {
        self.wallet.economy_mut().donate(amount).map_err(failed)?;
        Ok(self)
    }

    /// A ledger handle for `identity` on this same economy and journal, for one more
    /// session: the first seats it on the genesis player account, each later one on an
    /// account opened now with the local profile's faucet grant.
    ///
    /// # Errors
    /// The economy could not open the account.
    pub fn seat_for(&mut self, identity: IdentityId) -> Result<Self, BackendError> {
        let wallet = if self.player_seated {
            let account = self.wallet.economy_mut().open_account().map_err(failed)?;
            self.wallet.for_account(account).map_err(failed)?
        } else {
            self.player_seated = true;
            self.wallet.clone()
        };
        // Each identity's own wallet opens with the same mined COREMINE as the development
        // identity's, so every seat can deposit.
        if !self
            .wallets
            .borrow()
            .iter()
            .any(|e| e.identity == identity.0)
        {
            self.wallets.borrow_mut().push(WalletEntry {
                identity: identity.0,
                kind: WalletMove::Mined,
                amount: MINED_OPENING,
                balance: MINED_OPENING,
                tournament: None,
            });
        }
        Ok(Self {
            seats: BTreeMap::from([(identity, wallet)]),
            wallets: Rc::clone(&self.wallets),
            wallet: self.wallet.clone(),
            pending: BTreeMap::new(),
            next_intent: 1,
            player_seated: true,
            chance: Rc::clone(&self.chance),
            owed: Rc::default(),
            caught_up: Rc::clone(&self.caught_up),
            symbol: self.symbol,
        })
    }

    /// This ledger as a tournament seat: counting in points (`pts`) instead of CMLOC
    /// (Q126), and committing no Runs (Q48). Amounts and rules are otherwise unchanged.
    #[must_use]
    pub fn for_tournament(mut self) -> Self {
        self.symbol = POINTS;
        self
    }

    /// Another handle on this ledger's same seats, economy and journal (for a module that
    /// reads or credits a seat while the session holds the first handle); its intents are
    /// its own.
    #[must_use]
    pub fn sibling(&self) -> Self {
        Self {
            seats: self.seats.clone(),
            wallets: Rc::clone(&self.wallets),
            wallet: self.wallet.clone(),
            pending: BTreeMap::new(),
            next_intent: 1,
            player_seated: self.player_seated,
            chance: Rc::clone(&self.chance),
            owed: Rc::clone(&self.owed),
            caught_up: Rc::clone(&self.caught_up),
            symbol: self.symbol,
        }
    }

    /// The economy account `identity` is seated on here, if it has a seat.
    #[must_use]
    pub fn account_of(
        &self,
        identity: IdentityId,
    ) -> Option<craps_terminal::economy::units::AccountId> {
        self.seats.get(&identity).map(Wallet::account)
    }

    /// A handle that moves wallet COREMINE to and from tournament escrows.
    #[must_use]
    pub fn escrow_handle(&self) -> EscrowHandle {
        EscrowHandle(Rc::clone(&self.wallets))
    }

    /// The house capacity K now (`HouseView`'s, after every boundary the clock has passed).
    ///
    /// # Errors
    /// The economy could not be read.
    pub fn house_capacity(&self) -> Result<i64, BackendError> {
        self.tick(&self.wallet).map_err(failed)?;
        Ok(HouseView::from_economy(&self.wallet.economy())
            .map_err(failed)?
            .capacity
            .k)
    }

    /// Emits every boundary the economic clock has passed (a daily close included), as any
    /// read of the account does.
    ///
    /// # Errors
    /// The economy failed to close.
    pub fn catch_up(&self) -> Result<(), BackendError> {
        self.tick(&self.wallet).map_err(failed)
    }

    /// The frozen quote of `book` (every term, moments included) from this ledger's quote
    /// service: a read, nothing moves.
    ///
    /// # Errors
    /// The book cannot be priced or breaks the table's rules.
    pub fn quote_terms(
        &self,
        book: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<craps_terminal::economy::quote::types::Quote, BackendError> {
        self.wallet
            .economy()
            .quotes()
            .quote_valid(book, &Rules(rules))
            .map_err(failed)
    }

    /// The spendable balance of `identity`'s seat now.
    ///
    /// # Errors
    /// The identity has no seat here, or the economy could not be read.
    pub fn spendable(&self, identity: IdentityId) -> Result<i64, BackendError> {
        let seat = self.wallet_of(identity)?;
        self.tick(seat).map_err(failed)?;
        let spendable = seat.economy().spendable(seat.account()).map_err(failed)?.0;
        Ok(spendable)
    }

    /// Credits `delta` atomic units to `identity`'s seat as an external inflow (the
    /// economy's published `deposit`), or for a negative `delta` debits at most the spendable
    /// balance (its `withdraw`): a tournament's edge add-back (ADR TM-0001). The wallet stand-in
    /// does not move. Returns the signed amount moved.
    ///
    /// # Errors
    /// The identity has no seat here, or the economy refused the call.
    pub fn add_back(&self, identity: IdentityId, delta: i64) -> Result<i64, BackendError> {
        let seat = self.wallet_of(identity)?;
        if delta > 0 {
            seat.economy_mut()
                .deposit(seat.account(), Cents(delta), TransferSource::External)
                .map_err(failed)?;
            return Ok(delta);
        }
        let debit = (-delta).min(self.spendable(identity)?);
        if debit > 0 {
            seat.economy_mut()
                .withdraw(seat.account(), Cents(debit), TransferSource::External)
                .map_err(failed)?;
        }
        Ok(-debit)
    }

    /// The economy's journal so far, for export and replay checks.
    #[must_use]
    pub fn journal(&self) -> Vec<Envelope> {
        self.journal_handle().envelopes()
    }

    /// A read handle on the journal that stays valid after the ledger is boxed behind the
    /// seam (the runtime exports the journal through it).
    #[must_use]
    pub fn journal_handle(&self) -> JournalHandle {
        JournalHandle(self.wallet.clone())
    }

    /// The quote service this ledger prices with, for the node's projection worker, so a
    /// projection prices its rounds exactly as a quote of the same book would.
    #[must_use]
    pub fn quote_service(&self) -> QuoteService {
        self.wallet.economy().quotes().clone()
    }

    /// A read handle on every identity's wallet movements.
    #[must_use]
    pub fn wallet_handle(&self) -> WalletHandle {
        WalletHandle(Rc::clone(&self.wallets))
    }

    fn wallet_balance(&self, identity: IdentityId) -> i64 {
        balance_of(&self.wallets.borrow(), identity)
    }

    fn move_wallet(&self, identity: IdentityId, kind: WalletMove, amount: i64) {
        let balance = self.wallet_balance(identity);
        let balance = if kind.leaves() {
            balance - amount
        } else {
            balance + amount
        };
        self.wallets.borrow_mut().push(WalletEntry {
            identity: identity.0,
            kind,
            amount,
            balance,
            tournament: None,
        });
    }

    /// The account as it stands, after the economy has emitted every boundary the clock
    /// has passed (a close the clock has crossed is part of the account the player sees).
    fn view(&self, identity: IdentityId) -> Result<AccountView, BackendError> {
        let seat = self.wallet_of(identity)?;
        self.tick(seat).map_err(failed)?;
        let economy = seat.economy();
        let edge = economy.edge(seat.account()).map_err(failed)?;
        let band = HouseView::from_economy(&economy).map_err(failed)?.band;
        Ok(AccountView {
            unit: self.currency(),
            network: self.name().into(),
            wallet: self.wallet_balance(identity),
            available: economy.spendable(seat.account()).map_err(failed)?.0,
            claimable: edge.claimable.0,
            edge: EdgeFigures {
                earned: edge.earned.0,
                pending: exact_atomic(edge.unfinalized.0),
                eligible: edge.eligible.0,
                supply: edge.supply.0,
                ownership: edge.ownership.map(|share| share.0),
            },
            band,
        })
    }

    fn deposit(&self, identity: IdentityId, amount: i64) -> Result<AccountResult, BackendError> {
        if amount <= 0 {
            return Ok(Err(non_positive("deposit")));
        }
        let wallet = self.wallet_balance(identity);
        if amount > wallet {
            return Ok(Err(BackendRefusal {
                reason: "The deposit is more than the wallet holds".into(),
                rule: "wallet_balance".into(),
                live_limit: Some(wallet),
            }));
        }
        let seat = self.wallet_of(identity)?;
        seat.economy_mut()
            .deposit(seat.account(), Cents(amount), TransferSource::External)
            .map_err(failed)?;
        self.move_wallet(identity, WalletMove::Deposit, amount);
        self.view(identity).map(Ok)
    }

    fn withdraw(&self, identity: IdentityId, amount: i64) -> Result<AccountResult, BackendError> {
        if amount <= 0 {
            return Ok(Err(non_positive("withdrawal")));
        }
        let seat = self.wallet_of(identity)?;
        self.tick(seat).map_err(failed)?;
        let available = seat.economy().spendable(seat.account()).map_err(failed)?.0;
        if amount > available {
            return Ok(Err(BackendRefusal {
                reason: "The withdrawal is more than the available balance".into(),
                rule: "available_balance".into(),
                live_limit: Some(available),
            }));
        }
        seat.economy_mut()
            .withdraw(seat.account(), Cents(amount), TransferSource::External)
            .map_err(failed)?;
        self.move_wallet(identity, WalletMove::Withdrawal, amount);
        self.view(identity).map(Ok)
    }

    fn claim(&self, identity: IdentityId) -> Result<AccountResult, BackendError> {
        let claimable = self.view(identity)?.claimable;
        if claimable == 0 {
            return Ok(Err(BackendRefusal {
                reason: "There is no distribution to claim".into(),
                rule: "nothing_to_claim".into(),
                live_limit: Some(0),
            }));
        }
        let seat = self.wallet_of(identity)?;
        seat.economy_mut()
            .claim(seat.account(), Cents(claimable))
            .map_err(failed)?;
        self.view(identity).map(Ok)
    }

    /// Emits every boundary the economic clock has passed (`Wallet::tick`), recording each
    /// book its catch-up settled (S14-B2): an accepted book no call settled is settled here,
    /// and only its account's session can publish it.
    fn tick(&self, wallet: &Wallet) -> Result<(), EconomyError> {
        let mark = history_mark(wallet);
        wallet.tick()?;
        if let Some(mark) = mark {
            self.caught_up
                .borrow_mut()
                .extend(caught_up_since(wallet, mark));
        }
        Ok(())
    }

    fn wallet_of(&self, identity: IdentityId) -> Result<&Wallet, BackendError> {
        self.seats
            .get(&identity)
            .ok_or_else(|| BackendError(format!("unknown identity {}", identity.0)))
    }

    /// The longest flat, stop-free Run this ledger commits: its economy's policy version's
    /// local-ledger ceiling (D130; EDGE-2's 10,000), read from the economy, never restated.
    fn ceiling(&self) -> u32 {
        RunCeilings::of(self.wallet.economy().quotes().policy()).flat(RunLedger::Local)
    }

    fn intent(&mut self) -> Intent {
        let intent = Intent(self.next_intent);
        self.next_intent += 1;
        intent
    }
}

impl LedgerBackend for LocalLedger {
    fn name(&self) -> &'static str {
        "local"
    }

    fn quote(
        &self,
        identity: IdentityId,
        book: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<QuoteView, BackendError> {
        let seat = self.wallet_of(identity)?;
        let quote = seat
            .economy()
            .quotes()
            .quote_valid(book, &Rules(rules))
            .map_err(failed)?;
        let admissibility = match seat.preflight(&quote, rules).map_err(failed)? {
            Verdict::Accept(_) => Admissibility::Ok,
            Verdict::Refuse { reason, live_limit } => {
                Admissibility::Refused(refusal(reason, live_limit.map(|cents| cents.0)))
            }
        };
        let terms = &quote.terms;
        Ok(QuoteView {
            quote_id: quote.id.to_hex(),
            stake: terms.stake.0,
            fees: terms.fees.0,
            expected_cost: expected_cost(terms),
            credit: terms.credit.to_string(),
            max_profit: terms.max_profit.0,
            minimum_stake: admission::minimum_stake(book.game).0,
            admissibility,
            shape: ShapeLimits::default(),
            eligibility: serde_json::to_value(terms.eligibility).unwrap_or_default(),
            unpriced: match terms.pricing {
                Pricing::Exact { .. } => None,
                Pricing::Unpriced { reason } => serde_json::to_value(reason)
                    .ok()
                    .and_then(|code| code.as_str().map(str::to_owned)),
            },
        })
    }

    fn live_limit(
        &self,
        identity: IdentityId,
        leg: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<LiveLimit, BackendError> {
        let [only] = leg.legs.as_slice() else {
            return Err(BackendError(format!(
                "a live limit is of one target, not {} legs",
                leg.legs.len()
            )));
        };
        let wager = Wager {
            game: leg.game,
            family: only.family.clone(),
            target: only.target,
            table: leg.table.clone(),
        };
        let (stake, rule) = match self
            .wallet_of(identity)?
            .live_limit(&wager, rules)
            .map_err(failed)?
        {
            admission::LiveLimit::Available { stake, rule }
            | admission::LiveLimit::Unavailable { stake, rule, .. } => (stake, rule),
        };
        Ok(LiveLimit {
            stake: stake.0,
            rule: format!("{rule:?}"),
        })
    }

    fn admit(&mut self, identity: IdentityId, book: &QuoteRequest) -> Result<Intent, BackendError> {
        let seat = self.wallet_of(identity)?.clone();
        let quote = seat.economy().quotes().quote(book).map_err(failed)?;
        let from = journal_mark(&seat);
        let play = seat
            .play_recoverable(book.clone(), NativeInputs::FreshIndependent)
            .map_err(failed)?;
        let lifecycle = match play {
            // The refusal carries the live limit the economy journaled with it (CM-41 review).
            NativePlay::Refused(reason) => vec![Lifecycle::Refused(refusal(
                reason,
                journaled_live_limit(&seat, from, reason),
            ))],
            NativePlay::Settled(receipt) => {
                let Step::Accepted {
                    book_id,
                    quote_id,
                    stake,
                    fees,
                    expected_cost,
                    credit,
                    max_profit,
                    run,
                } = Step::accepted(&quote, receipt.book)
                else {
                    unreachable!("Step::accepted is an acceptance")
                };
                vec![
                    Lifecycle::Accepted {
                        book_id,
                        quote_id,
                        stake,
                        fees,
                        expected_cost,
                        credit,
                        max_profit,
                        run,
                    },
                    Lifecycle::OutcomeDetermined(receipt.outcome),
                    Lifecycle::Settled {
                        gross: receipt.gross.0,
                        paid_now: receipt.payout.paid_now.0,
                        queued: receipt.payout.queued.0,
                    },
                    Lifecycle::Credited {
                        available: seat.available().0,
                    },
                ]
            }
        };
        let intent = self.intent();
        self.pending.insert(intent, lifecycle);
        Ok(intent)
    }

    fn lifecycle(&mut self, intent: Intent) -> Vec<Lifecycle> {
        self.pending.remove(&intent).unwrap_or_default()
    }

    fn currency(&self) -> Unit {
        Unit {
            symbol: self.symbol.into(),
            atomic_per_unit: 100,
        }
    }

    fn run_ceiling(&self) -> u32 {
        // A tournament seat commits no Runs (Q48).
        if self.symbol == POINTS {
            0
        } else {
            self.ceiling()
        }
    }

    fn quote_run(
        &self,
        identity: IdentityId,
        book: &QuoteRequest,
        rounds: u32,
    ) -> Result<RunQuoteView, BackendError> {
        let seat = self.wallet_of(identity)?;
        let policy = match flat_policy(self.ceiling(), rounds) {
            Ok(policy) => policy,
            Err(refusal) => return Ok(refused_run(rounds, refusal)),
        };
        self.tick(seat).map_err(failed)?;
        let economy = seat.economy();
        // The economy's own Run pricing (each round re-quoted, checked rationals) and its
        // whole-Run preparation checks (funds, every round through A1–A8, Σ max profit in
        // A2's room this hour), without reserving anything.
        let quote = match price_run(economy.quotes(), book, &policy) {
            Ok(quote) => quote,
            Err(error) => return Ok(refused_run(rounds, pricing_refusal(&error))),
        };
        let admissibility = match economy.preview_run(seat.account(), book, &policy) {
            Ok(_) => Admissibility::Ok,
            Err(error) => Admissibility::Refused(run_refusal(&error)),
        };
        Ok(run_view(rounds, &quote, admissibility)
            .unwrap_or_else(|refusal| refused_run(rounds, refusal)))
    }

    fn start_run(
        &mut self,
        identity: IdentityId,
        book: &QuoteRequest,
        rounds: u32,
    ) -> Result<Result<RunStarted, BackendRefusal>, BackendError> {
        let seat = self.wallet_of(identity)?;
        let policy = match flat_policy(self.ceiling(), rounds) {
            Ok(policy) => policy,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let run = match seat.start_run(book, &policy) {
            Ok(run) => run,
            Err(error) => return Ok(Err(run_refusal(&error))),
        };
        Ok(Ok(RunStarted {
            run: run.0,
            reserved: self.run_reserved(identity),
        }))
    }

    fn run_round(&mut self, identity: IdentityId) -> Result<RunRoundStep, BackendError> {
        let seat = self.wallet_of(identity)?.clone();
        let token = match seat.next_run_round() {
            Ok(Some(token)) => token,
            Ok(None) => {
                let stop = seat.economy().last_run_stop(seat.account());
                return Ok(
                    match stop.and_then(|stop| {
                        stop_refusal(stop.reason).map(|refusal| (stop.before_round, refusal))
                    }) {
                        Some((before_round, refusal)) => RunRoundStep::Stopped {
                            before_round,
                            refusal,
                        },
                        None => RunRoundStep::Complete,
                    },
                );
            }
            Err(RunError::PricingChanged) => {
                let before_round = seat
                    .economy()
                    .last_run_stop(seat.account())
                    .map_or(0, |stop| stop.before_round);
                return Ok(RunRoundStep::Stopped {
                    before_round,
                    refusal: run_refusal(&RunError::PricingChanged),
                });
            }
            Err(error) => return Err(failed(error)),
        };
        let reference = token.reference();
        let quote = seat
            .economy()
            .quotes()
            .quote(token.request())
            .map_err(failed)?;
        let play = seat
            .play_recoverable_run_round(token, NativeInputs::FreshIndependent)
            .map_err(failed)?;
        let receipt = match play {
            NativePlay::Settled(receipt) => receipt,
            NativePlay::Refused(reason) => {
                return Ok(RunRoundStep::Stopped {
                    before_round: reference.index,
                    refusal: refusal(reason, None),
                })
            }
        };
        let terms = &quote.terms;
        let available = seat.economy().spendable(seat.account()).map_err(failed)?.0;
        Ok(RunRoundStep::Played {
            index: reference.index,
            lifecycle: vec![
                Lifecycle::Accepted {
                    book_id: receipt.book.0.to_string(),
                    quote_id: quote.id.to_hex(),
                    stake: terms.stake.0,
                    fees: terms.fees.0,
                    expected_cost: expected_cost(terms),
                    credit: terms.credit.to_string(),
                    max_profit: terms.max_profit.0,
                    run: Some(format!("{}:{}", reference.run.0, reference.index)),
                },
                Lifecycle::OutcomeDetermined(receipt.outcome),
                Lifecycle::Settled {
                    gross: receipt.gross.0,
                    paid_now: receipt.payout.paid_now.0,
                    queued: receipt.payout.queued.0,
                },
                Lifecycle::Credited { available },
            ],
        })
    }

    fn run_reserved(&self, identity: IdentityId) -> i64 {
        self.wallet_of(identity)
            .ok()
            .and_then(|seat| seat.economy().run_view(seat.account()).ok().flatten())
            .map_or(0, |view| view.reserved.0)
    }

    fn stop_run(&mut self, identity: IdentityId) -> Result<Option<u32>, BackendError> {
        let seat = self.wallet_of(identity)?;
        Ok(seat
            .stop_run()
            .map_err(failed)?
            .map(|stop| stop.before_round))
    }

    fn account(
        &mut self,
        identity: IdentityId,
        op: AccountOp,
    ) -> Result<AccountResult, BackendError> {
        match op {
            AccountOp::Read => self.view(identity).map(Ok),
            AccountOp::Deposit { amount } => self.deposit(identity, amount),
            AccountOp::Withdraw { amount } => self.withdraw(identity, amount),
            AccountOp::Claim => self.claim(identity),
        }
    }

    fn seat(&self, identity: IdentityId) -> Option<TableSeat> {
        let wallet = self.seats.get(&identity)?.clone();
        Some(TableSeat::new(
            wallet,
            Rc::clone(&self.chance),
            identity,
            Rc::clone(&self.owed),
            Rc::clone(&self.caught_up),
        ))
    }
}
