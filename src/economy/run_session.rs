//! Ephemeral Run session projections. These types never accept a book or move money.
//!
//! The owner authenticates tokens, performs live admission and updates its session only
//! after the ordinary command succeeds. Replay supplies the actual completed book prefix.
use crate::economy::{
    journal::{
        events::{RefusalReason, RunRef},
        ledger::{DomainError, LedgerState},
    },
    owner::EconomyError,
    quote::types::{Quote, QuoteRequest},
    run_preflight::{RunMaxProfit, RunPreflightError},
    run_pricing::{RunPricingError, RunQuote},
    units::{AccountId, BookId, Cents, DrawKey, RunId},
};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};

#[path = "run_session/progress.rs"]
mod progress;

/// Checked process-local identity, not randomness or economic entropy.
static OWNER_INSTANCE: AtomicU64 = AtomicU64::new(1);

/// The owner could not prepare or advance the requested session.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Economy(#[from] EconomyError),
    #[error(transparent)]
    Pricing(#[from] RunPricingError),
    #[error(transparent)]
    Preflight(#[from] RunPreflightError),
    #[error("this account already has an active Run")]
    AlreadyActive,
    #[error("this account has no active Run")]
    NoActiveRun,
    #[error("the round token does not belong to this owner's current Run")]
    WrongToken,
    #[error("Run round {0:?} is awaiting final settlement")]
    AwaitingSettlement(BookId),
    #[error("Run pricing changed before the next round")]
    PricingChanged,
    #[error("Run session arithmetic overflow")]
    Overflow,
}

impl From<DomainError> for RunError {
    fn from(error: DomainError) -> Self {
        Self::Economy(error.into())
    }
}

/// A nonserializable round capability. Only the bound owner may consume it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRound {
    pub(crate) owner_instance: u64,
    pub(crate) account: AccountId,
    pub(crate) reference: RunRef,
    pub(crate) request: QuoteRequest,
    pub(crate) quote: Quote,
    pub(crate) draw_key: DrawKey,
}

impl RunRound {
    #[must_use]
    pub const fn request(&self) -> &QuoteRequest {
        &self.request
    }

    #[must_use]
    pub const fn reference(&self) -> RunRef {
        self.reference
    }
}

/// Why no subsequent round will be played; accepted rights survive every stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStopReason {
    Completed,
    StopLoss,
    TakeProfit,
    Cancelled,
    Voided,
    Refused(RefusalReason),
    PricingChanged,
    InsufficientLiquidFunds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunStop {
    pub run: RunId,
    pub before_round: u32,
    pub reason: RunStopReason,
}

/// Session state for presentation; a reservation is not a credited account balance.
#[derive(Clone, Debug)]
pub struct RunView {
    pub run: RunId,
    pub quote: RunQuote,
    pub next_index: u32,
    pub net: Cents,
    pub reserved: Cents,
    pub pending: Option<BookId>,
    pub stop: Option<RunStopReason>,
}

pub(crate) struct RunProgress {
    pub(crate) net: Cents,
    pub(crate) reserved: Cents,
    pub(crate) required: Cents,
    pub(crate) pending: Option<BookId>,
    pub(crate) reason: Option<RunStopReason>,
    pub(crate) next_index: u32,
    pub(crate) future_profit: RunMaxProfit,
}

#[derive(Clone)]
pub(crate) struct ActiveRun {
    pub(crate) account: AccountId,
    pub(crate) id: RunId,
    pub(crate) quote: RunQuote,
    pub(crate) draws: Vec<DrawKey>,
    pub(crate) books: Vec<BookId>,
}

pub(crate) struct RunSessions {
    pub(crate) active: BTreeMap<AccountId, ActiveRun>,
    pub(crate) last: BTreeMap<AccountId, RunStop>,
    /// A live Run's hold as an owner-attested roll intention recorded it (Craps): a fixed
    /// exclusion from spendable cash inside that intention's financial projection.
    pub(crate) recorded_holds: BTreeMap<AccountId, Cents>,
    instance: Option<u64>,
    last_allocated: u64,
}

impl Default for RunSessions {
    fn default() -> Self {
        let instance = OWNER_INSTANCE
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .ok();
        Self {
            active: BTreeMap::new(),
            last: BTreeMap::new(),
            recorded_holds: BTreeMap::new(),
            instance,
            last_allocated: 0,
        }
    }
}

impl RunSessions {
    /// Isolated preview holds do not confer access to the live owner's round capabilities.
    pub(crate) fn for_preview(&self) -> Self {
        Self {
            active: self.active.clone(),
            last: self.last.clone(),
            recorded_holds: self.recorded_holds.clone(),
            last_allocated: self.last_allocated,
            ..Self::default()
        }
    }

    pub(crate) fn instance(&self) -> Result<u64, RunError> {
        self.instance.ok_or(RunError::Overflow)
    }

    pub(crate) fn next_id(&self, state: &LedgerState) -> Result<RunId, RunError> {
        let journal_max = state
            .books
            .values()
            .filter_map(|book| book.run.map(|reference| reference.run.0))
            .max()
            .unwrap_or(0);
        self.last_allocated
            .max(journal_max)
            .checked_add(1)
            .map(RunId)
            .ok_or(RunError::Overflow)
    }

    pub(crate) fn insert(&mut self, account: AccountId, run: ActiveRun) -> Result<(), RunError> {
        if self.active.contains_key(&account) {
            return Err(RunError::AlreadyActive);
        }
        if account != run.account || run.id.0 <= self.last_allocated {
            return Err(RunError::WrongToken);
        }
        self.last_allocated = run.id.0;
        self.active.insert(account, run);
        Ok(())
    }

    pub(crate) fn reserved_for(
        &self,
        state: &LedgerState,
        account: AccountId,
    ) -> Result<Cents, DomainError> {
        let live = self.active.get(&account).map_or(Ok(Cents::ZERO), |run| {
            run.progress(state).map(|p| p.reserved)
        })?;
        let recorded = self
            .recorded_holds
            .get(&account)
            .copied()
            .unwrap_or(Cents::ZERO);
        live.checked_add(recorded).ok_or(DomainError::Overflow)
    }
}

impl ActiveRun {
    pub(crate) fn progress(&self, state: &LedgerState) -> Result<RunProgress, DomainError> {
        progress::read(self, state)
    }
}
