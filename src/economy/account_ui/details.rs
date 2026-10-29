//! Optional owner projections, never inferred from age, balance changes or partial logs.
use crate::economy::{
    ratio::Ratio,
    units::{AccountId, Cents, Epoch, Seq, Tranche},
};
use std::collections::BTreeMap;

/// Each field describes the same account and journal head as its `AccountSnapshot`.
#[derive(Clone, Debug)]
pub struct AccountDetails {
    pub account: AccountId,
    pub seq: Option<Seq>,
    pub share_change: Option<ShareChange>,
    pub returns: Option<Returns>,
    /// Credited game profit, excluding returned principal and all non-game transfers.
    pub credited_profit: Option<Cents>,
    /// This account's unfunded queue rights, distinct from funded unpulled credits.
    pub unpaid_queue: Option<Cents>,
    /// Observed epochs only. Never insert a synthetic future point or missing zero.
    pub history: Vec<EpochHistory>,
    pub queue_eta: BTreeMap<Tranche, QueueEta>,
}

/// Contributions to the change in ownership, in basis points.
#[derive(Clone, Debug)]
pub struct ShareChange {
    pub own_credit: Ratio,
    pub kappa_one_dilution: Ratio,
    pub boost_dilution: Ratio,
    pub coupon_dilution: Ratio,
}

/// Exact return measures from the owner's comparable settled prefix.
#[derive(Clone, Debug)]
pub struct Returns {
    pub distributions_per_cost: Option<Ratio>,
    pub holder_fraction: Option<Ratio>,
    pub rebate: Option<Ratio>,
    pub fixed_cohort: Vec<DistributionPoint>,
    pub vintages: Vec<DistributionPoint>,
}

/// Distribution per unit of a named fixed cohort or entry vintage.
#[derive(Clone, Debug)]
pub struct DistributionPoint {
    pub epoch: Epoch,
    pub per_unit: Option<Ratio>,
}

/// Cumulative comparable settled values; open contracts have their own expectation mark.
#[derive(Clone, Debug)]
pub struct EpochHistory {
    pub epoch: Epoch,
    pub expected: Option<Cents>,
    pub actual: Option<Cents>,
    pub distributions: Option<Cents>,
    pub rebate: Option<Ratio>,
    pub open_expectation: Option<Cents>,
}

/// Owner-computed estimate; head age is deliberately not part of this type.
#[derive(Clone, Debug)]
pub struct QueueEta {
    pub backstop_close: Option<Epoch>,
    /// Days, labelled as an upper estimate, absent if income cannot support an estimate.
    pub income_only_days: Option<Ratio>,
}
