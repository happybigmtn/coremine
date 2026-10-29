//! The ledger-backend seam (ADR 0018): four operations, the same for the in-process local
//! economy and, later, an edge-core rehearsal instance on devnet.
//!
//! - [`LedgerBackend::quote`]: the quote of a book, its admissibility (ok, or the binding
//!   rule with its live limit) and the backend's book shape limits. A read: nothing moves.
//! - [`LedgerBackend::admit`]: hands the book to the ledger and returns its intent.
//! - [`LedgerBackend::lifecycle`]: the intent's lifecycle events since the last call, in
//!   order. The local backend settles at admission, so its whole lifecycle is ready at once;
//!   devnet's arrives over time with its network states.
//! - [`LedgerBackend::account`]: account operations: read the account, deposit from the
//!   identity's own wallet, withdraw to that wallet (it names no other destination, so there
//!   is no transfer), and claim distributions.
//!
//! - [`LedgerBackend::seat`]: an optional capability, no money operation: a backend with a
//!   local economy seats a table-drawn game on the identity's wallet with its table chance
//!   (ADR 0002); one without offers none, and such games are not on its network.
//!
//! Every money rule behind this seam is the economy's or edge-core's own code, called, never
//! restated here.
pub mod local;

use crate::{protocol::Unit, seat::TableSeat};
use craps_terminal::economy::{
    quote::{types::QuoteRequest, validate::ValidateBook},
    run_draw::NativeRound,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The identity a backend call acts for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdentityId(pub u32);

/// An admitted book's handle on the backend, numbered by the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Intent(pub u64);

/// What the ledger says about a book before it is committed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuoteView {
    pub quote_id: String,
    pub stake: i64,
    pub fees: i64,
    /// C, the expected cost, as an exact ratio of atomic units (`"n/d"`).
    pub expected_cost: String,
    /// The EDGE credit the book earns (κ·C), as an exact ratio.
    pub credit: String,
    pub max_profit: i64,
    /// The smallest book stake the backend admits (the instance minimum on devnet), which
    /// the quote line names when a book is below it.
    pub minimum_stake: i64,
    pub admissibility: Admissibility,
    pub shape: ShapeLimits,
    /// The economy's eligibility of the book (`{status, reason?}`, its `snake_case` codes):
    /// why it earns no EDGE, for the quote line's shared formatter (grill F24).
    pub eligibility: serde_json::Value,
    /// The economy's code for why the book has no exact C (`UnpricedReason`), if it has none.
    pub unpriced: Option<String>,
}

/// Whether the ledger would admit the book now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admissibility {
    Ok,
    Refused(BackendRefusal),
}

/// A ledger refusal: the reason text, the stable rule name and the live limit when the
/// rule is numeric.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendRefusal {
    pub reason: String,
    pub rule: String,
    pub live_limit: Option<i64>,
}

/// The book shapes the backend accepts; `None` is unbounded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShapeLimits {
    pub legs: Option<u32>,
    pub distinct_returns: Option<u32>,
}

/// The ledger's live single-bet limit on one target (ECONOMY §3.4 "Published limits"):
/// the largest stake it would admit there alone now, and the rule that binds it. A limit
/// below the minimum stake is reported as it is, so the target is unavailable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveLimit {
    pub stake: i64,
    pub rule: String,
}

/// One step of an intent's life.
#[derive(Clone, Debug)]
pub enum Lifecycle {
    Accepted {
        book_id: String,
        quote_id: String,
        stake: i64,
        fees: i64,
        expected_cost: String,
        credit: String,
        /// The book's max profit, charged to the identity's Σ-max-profit hour.
        max_profit: i64,
        /// The Run round this book is (`<run>:<index>`), if it is one.
        run: Option<String>,
    },
    Refused(BackendRefusal),
    /// The drawn outcome, exposed only once the ledger holds it.
    OutcomeDetermined(NativeRound),
    Settled {
        gross: i64,
        paid_now: i64,
        queued: i64,
    },
    /// The identity's spendable balance after settlement.
    Credited {
        available: i64,
    },
}

/// What [`LedgerBackend::account`] does. No operation names another account: deposits come
/// from the identity's own wallet and withdrawals pay it (its own associated token account on
/// chain), so there is no transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountOp {
    /// Read the account.
    Read,
    /// Move `amount` atomic units from the identity's wallet into custody: a mined deposit,
    /// booked as an external inflow.
    Deposit { amount: i64 },
    /// Pay `amount` atomic units of the available balance out of custody to the identity's
    /// own wallet.
    Withdraw { amount: i64 },
    /// Claim every distribution credit into the available balance.
    Claim,
}

/// An identity's EDGE as the account line shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeFigures {
    /// Lifetime issued EDGE, in atomic EDGE units (hundredths).
    pub earned: i64,
    /// κ·C of accepted books not yet finalized, as an exact ratio of atomic EDGE units.
    pub pending: String,
    /// Units in the eligible supply.
    pub eligible: i64,
    /// The eligible supply S.
    pub supply: i64,
    /// The identity's share of S in hundredths of a basis point; `None` while S is zero.
    pub ownership: Option<u64>,
}

/// An identity's account: its wallet outside custody, its balances inside, its EDGE and the
/// house band, all read at one point.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountView {
    pub unit: Unit,
    /// `local` or `devnet`.
    pub network: String,
    /// The identity's own wallet (its associated token account), outside custody.
    pub wallet: i64,
    /// Spendable: available less any Run reservation.
    pub available: i64,
    /// Distribution credits not yet claimed.
    pub claimable: i64,
    pub edge: EdgeFigures,
    /// The house status band.
    pub band: crate::house_view::Band,
}

/// An account operation's answer: the account after it, or the refusal that moved nothing.
pub type AccountResult = Result<AccountView, BackendRefusal>;

/// The backend could not carry out an operation at all (as opposed to refusing a book,
/// which is a value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendError(pub String);

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ledger backend: {}", self.0)
    }
}

impl std::error::Error for BackendError {}

/// A committed Run's quote before it is started (spec "The Run composer and committed Runs"):
/// the backend's own Run pricing of `rounds` flat rounds of one book, and whether the
/// backend would start it now. Amounts are atomic units; exact values are `n/d` strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunQuoteView {
    pub rounds: u32,
    /// One round's stake and fees (a flat Run's rounds are all the same book).
    pub stake: i64,
    pub fees: i64,
    /// The Run's total stake, N × stake.
    pub total_stake: i64,
    /// C of the whole Run, exactly N·C.
    pub expected_cost: String,
    /// The EDGE the Run's rounds earn: the sum of their credits.
    pub credit: String,
    /// Σ max profit over the rounds: what the Run charges to the hour's A2 room.
    pub sum_max_profit: i64,
    /// The worst-case outlay the Run reserves.
    pub worst_outlay: i64,
    /// The house's maximum loss on the Run.
    pub max_liability: i64,
    pub admissibility: Admissibility,
}

/// A started Run on the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunStarted {
    /// The backend's Run number.
    pub run: u64,
    /// What it reserved: the unspent worst-case outlay.
    pub reserved: i64,
}

/// What the next round of the open Run did.
#[derive(Clone, Debug)]
pub enum RunRoundStep {
    /// Round `index` (from 1) was admitted and played: its lifecycle, as a book's.
    Played {
        index: u32,
        lifecycle: Vec<Lifecycle>,
    },
    /// The backend stopped the Run before round `before_round`: the binding rule.
    Stopped {
        before_round: u32,
        refusal: BackendRefusal,
    },
    /// Every round has been played.
    Complete,
}

/// The four-operation seam.
pub trait LedgerBackend {
    /// `local` or `devnet`.
    fn name(&self) -> &'static str;

    /// Quotes `book` for `identity`, with `rules` the game's table rules (the adapter
    /// contract's `validate_book` hook).
    ///
    /// # Errors
    /// The book cannot be priced, or the identity is unknown.
    fn quote(
        &self,
        identity: IdentityId,
        book: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<QuoteView, BackendError>;

    /// The live limit of the one target `leg` (a one-leg request) stakes, part of the quote
    /// operation: a read, nothing moves.
    ///
    /// # Errors
    /// The target cannot be priced, or the identity is unknown.
    fn live_limit(
        &self,
        identity: IdentityId,
        leg: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<LiveLimit, BackendError>;

    /// Admits `book` for `identity`; its outcome arrives through [`Self::lifecycle`].
    ///
    /// # Errors
    /// The backend failed before it could accept or refuse the book.
    fn admit(&mut self, identity: IdentityId, book: &QuoteRequest) -> Result<Intent, BackendError>;

    /// The intent's lifecycle events not yet read, in order.
    fn lifecycle(&mut self, intent: Intent) -> Vec<Lifecycle>;

    /// The currency the backend counts in.
    fn currency(&self) -> Unit;

    /// The longest flat, stop-free Run the backend commits (D130, as the backend's own
    /// Run session accepts it); 0 when it commits no Runs.
    fn run_ceiling(&self) -> u32 {
        0
    }

    /// Quotes a flat Run of `rounds` rounds of `book` (part of the quote operation: a read).
    ///
    /// # Errors
    /// The identity is unknown or the ledger cannot be read.
    fn quote_run(
        &self,
        identity: IdentityId,
        book: &QuoteRequest,
        rounds: u32,
    ) -> Result<RunQuoteView, BackendError> {
        let _ = (identity, book, rounds);
        Err(BackendError("this backend commits no Runs".into()))
    }

    /// Starts the Run [`Self::quote_run`] quoted, reserving its worst-case outlay; a refusal
    /// writes nothing.
    ///
    /// # Errors
    /// The backend failed before it could start or refuse the Run.
    fn start_run(
        &mut self,
        identity: IdentityId,
        book: &QuoteRequest,
        rounds: u32,
    ) -> Result<Result<RunStarted, BackendRefusal>, BackendError> {
        let _ = (identity, book, rounds);
        Err(BackendError("this backend commits no Runs".into()))
    }

    /// Admits and plays the open Run's next round through the backend's Run session, or
    /// says why there is none.
    ///
    /// # Errors
    /// The backend failed; the Run's accepted rounds stand.
    fn run_round(&mut self, identity: IdentityId) -> Result<RunRoundStep, BackendError> {
        let _ = identity;
        Err(BackendError("this backend commits no Runs".into()))
    }

    /// The open Run's reservation now (0 with none).
    fn run_reserved(&self, identity: IdentityId) -> i64 {
        let _ = identity;
        0
    }

    /// Cancels the open Run's future rounds and releases its reservation; the round it
    /// would have played next is returned (`None` with no open Run).
    ///
    /// # Errors
    /// The backend failed.
    fn stop_run(&mut self, identity: IdentityId) -> Result<Option<u32>, BackendError> {
        let _ = identity;
        Ok(None)
    }

    /// An account operation for `identity`: the account after it, or a refusal value.
    ///
    /// # Errors
    /// The identity is unknown or the ledger cannot be read or written.
    fn account(
        &mut self,
        identity: IdentityId,
        op: AccountOp,
    ) -> Result<AccountResult, BackendError>;

    /// The table seat of `identity`, for a table-drawn game: its wallet on a local economy and
    /// its table chance. A backend without a local economy has none.
    fn seat(&self, identity: IdentityId) -> Option<TableSeat> {
        let _ = identity;
        None
    }
}
