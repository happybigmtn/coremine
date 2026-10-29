use super::AccountDetails;
use crate::economy::{
    clock::UnixTime,
    journal::{
        edge::EdgeView, events::HouseBand, ledger::DomainError, queue::QueueView, split::Split,
    },
    owner::{Economy, EconomyError},
    units::{AccountId, Cents, Multiplier, SubAtomic},
    wide::ModelMoney,
};

/// Domain projections could not be presented without losing their meaning.
#[derive(Debug, thiserror::Error)]
pub enum AccountUiError {
    #[error(transparent)]
    Owner(#[from] EconomyError),
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error("account presentation requires the native cent scale, got {0}")]
    UnsupportedScale(u64),
    #[error("supplemental account projections do not match the account and journal sequence")]
    StaleDetails,
    #[error("history must contain observed epochs in strictly increasing order")]
    InvalidHistory,
}

/// Existing projected backstop balances and limits; no finance is recomputed here.
#[derive(Clone, Debug)]
pub struct Backstops {
    pub fund: Cents,
    pub treasury: Cents,
    pub treasury_spare: Cents,
    pub note_room: Cents,
    pub standby_room: Cents,
    /// The instance's register: the fund's full balance and the lifetime note facility.
    pub fund_cap: Cents,
    pub note_cap: Cents,
}

/// A single read of the owner; supply and ownership are never assembled separately.
#[derive(Clone, Debug)]
pub struct AccountSnapshot {
    pub account: AccountId,
    pub edge: EdgeView,
    pub available: Cents,
    pub at_risk: Cents,
    pub coupons: SubAtomic,
    pub band: HouseBand,
    pub multiplier: Multiplier,
    pub queue_open: bool,
    pub queue: QueueView,
    pub backstops: Backstops,
    pub split: Split,
    pub halved: bool,
    pub winddown: bool,
    pub origin: UnixTime,
    pub(super) details: Option<AccountDetails>,
    pub(super) observed: Option<super::ObservedDetails>,
}

impl AccountSnapshot {
    /// Reuses same-head history while refreshing spendable holds and live queue timing.
    /// This is a read-only presentation seam, not a cached-data authority check. The host
    /// must validate owner identity/head and supply its freshly guarded observation clock.
    /// # Errors
    /// Refuses unavailable owners, stale projections, invalid clocks or domain overflow.
    pub fn refresh_observation(
        &self,
        owner: &Economy,
        now: UnixTime,
    ) -> Result<Self, AccountUiError> {
        let mut snapshot = Self::read(owner, self.account)?;
        if let Some(details) = &self.details {
            snapshot = snapshot.with_details(details.clone())?;
        }
        if let Some(observed) = &self.observed {
            let mut observed = observed.clone();
            observed.queue = crate::economy::account_queue::project_at(owner, self.account, now)?;
            snapshot = snapshot.with_observed(observed)?;
        }
        Ok(snapshot)
    }

    /// Reads without catching up time or issuing a journal command.
    ///
    /// # Errors
    /// Unknown accounts, unsupported units and invalid domain projections are refused.
    pub fn read(economy: &Economy, account: AccountId) -> Result<Self, AccountUiError> {
        let state = economy.state();
        if state.atomic_per_chip != 100 {
            return Err(AccountUiError::UnsupportedScale(state.atomic_per_chip));
        }
        let edge = economy.edge(account)?;
        let view = &state.accounts[&account];
        Ok(Self {
            account,
            edge,
            available: economy.spendable(account)?,
            at_risk: view.locked,
            coupons: view.coupons,
            band: state.band()?,
            multiplier: state.clock.posted_multiplier,
            queue_open: !state.is_queue_empty()?,
            queue: economy.queue_view(account)?,
            backstops: Backstops {
                fund: state.custody.queue_fund,
                treasury: state.custody.treasury,
                treasury_spare: state.treasury_spare()?,
                note_room: state.note_facility_left()?,
                standby_room: state.standby_room()?,
                fund_cap: state.queue_fund_target()?,
                note_cap: state.note_facility()?,
            },
            split: state.daily_split()?,
            halved: state.model.target()?
                > ModelMoney::try_from(state.model.achieved).map_err(DomainError::from)?,
            winddown: state.winddown.active,
            origin: economy.timeline().origin(),
            details: None,
            observed: None,
        })
    }

    /// Attaches a real owner projection, refusing mixed-account or mixed-head figures.
    ///
    /// # Errors
    /// `StaleDetails` when the account or journal sequence does not match.
    pub fn with_details(mut self, details: AccountDetails) -> Result<Self, AccountUiError> {
        if details.account != self.account || details.seq != self.edge.seq {
            return Err(AccountUiError::StaleDetails);
        }
        if details
            .history
            .iter()
            .any(|row| row.epoch > self.edge.open_epoch)
            || details
                .history
                .windows(2)
                .any(|pair| pair[0].epoch >= pair[1].epoch)
        {
            return Err(AccountUiError::InvalidHistory);
        }
        self.details = Some(details);
        Ok(self)
    }

    /// Attaches canonical observed history and clock-bound queue estimates at this head.
    /// # Errors
    /// Refuses mixed account/head data or unordered/future observations.
    pub fn with_observed(
        mut self,
        observed: super::ObservedDetails,
    ) -> Result<Self, AccountUiError> {
        if observed.account != self.account || observed.seq != self.edge.seq {
            return Err(AccountUiError::StaleDetails);
        }
        if observed
            .history
            .iter()
            .any(|row| row.epoch > self.edge.open_epoch)
            || observed
                .history
                .windows(2)
                .any(|pair| pair[0].epoch >= pair[1].epoch)
        {
            return Err(AccountUiError::InvalidHistory);
        }
        self.observed = Some(observed);
        Ok(self)
    }
}
