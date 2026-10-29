//! Guarded, read-only production composition of canonical account projections.
use crate::economy::{
    account_analytics, account_queue,
    account_ui::{AccountDetails, AccountSnapshot, AccountUiError, Returns},
    journal::ledger::DomainError,
    owner::Economy,
    ratio::Ratio,
    units::{AccountId, SUB_ATOMIC_PER_ATOMIC},
};
#[path = "account_ui/host.rs"]
mod host;
pub use host::AccountHost;
#[path = "account_ui/provider_history.rs"]
mod history;
#[path = "account_ui/provider_performance.rs"]
mod performance;
#[path = "account_ui/provider_shares.rs"]
mod shares;

/// Builds a same-head snapshot from the actual guarded owner clock and complete history.
/// No command, economic tick, RNG operation or synthetic forecast input is performed.
/// # Errors
/// Propagates canonical owner/domain errors and refuses nonrepresentable exact ratios.
pub fn read(owner: &Economy, account: AccountId) -> Result<AccountSnapshot, AccountUiError> {
    let now = owner.observation_time()?;
    let analytics = account_analytics::project(owner, account)?;
    let queue = account_queue::project_at(owner, account, now)?;
    let (observed, series, change) = history::read(owner, account, queue)?;
    let cost = analytics.settled_cost;
    let distributions = subcents(analytics.lifetime_distributions.0)?;
    let per_cost = divide(Some(distributions), cost)?;
    let details = AccountDetails {
        account,
        seq: analytics.seq,
        share_change: change,
        returns: Some(Returns {
            distributions_per_cost: per_cost,
            holder_fraction: holder_fraction(owner)?,
            rebate: per_cost,
            fixed_cohort: series.fixed,
            vintages: series.vintages,
        }),
        credited_profit: Some(analytics.credited_game_profit),
        unpaid_queue: Some(analytics.queue_unfunded),
        history: Vec::new(),
        queue_eta: std::collections::BTreeMap::new(),
    };
    AccountSnapshot::read(owner, account)?
        .with_details(details)?
        .with_observed(observed)
}

fn subcents(value: u128) -> Result<Ratio, DomainError> {
    Ratio::new(
        i128::try_from(value).map_err(|_| DomainError::Overflow)?,
        i128::try_from(SUB_ATOMIC_PER_ATOMIC).map_err(|_| DomainError::Overflow)?,
    )
    .map_err(DomainError::from)
}

fn divide(left: Option<Ratio>, right: Option<Ratio>) -> Result<Option<Ratio>, DomainError> {
    match (left, right) {
        (Some(left), Some(right)) if right.is_positive() => Ok(Some(left.checked_div(right)?)),
        (Some(_), Some(_)) | (None, _) | (_, None) => Ok(None),
    }
}

fn holder_fraction(owner: &Economy) -> Result<Option<Ratio>, DomainError> {
    let state = owner.state();
    let supply = i128::from(state.supply.eligible()?.0);
    let genesis = i128::from(state.genesis_stake()?.0);
    if supply + genesis == 0 {
        return Ok(None);
    }
    Ok(Some(Ratio::new(supply, 2 * (supply + genesis))?))
}
