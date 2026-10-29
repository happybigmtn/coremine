//! Shared leg pricing: priced legs, their classes and joint outcome spaces.
use crate::economy::{
    hash::Digest,
    quote::{
        law::{self, Outcome},
        policy::Policy,
        registry::{LawRow, Registry},
        types::{
            DecisionPolicy, Horizon, Leg, LegTerms, NoEdgeReason, NotOfferedReason, RoundCap,
            TableState, UnpricedReason,
        },
        QuoteError,
    },
    ratio::Ratio,
    units::Cents,
};

/// What a leg contributes to book eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LegClass {
    Earns,
    /// Craps odds: earns only where cent truncation makes the leg's C positive.
    EarnsWhenPositive,
    NoEdge(NoEdgeReason),
    NotOffered(NotOfferedReason),
}

/// A shared elementary outcome space; legs on the same space combine into an exact joint law.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Space {
    AmericanPockets,
    BaccaratClasses,
    DragonTigerClasses,
    /// The 36 ordered dice of one Craps roll; each leg carries its one-roll transition.
    CrapsRoll,
    /// `XXXtreme` pocket × the authored multiplier class on that pocket.
    XxxtremeSpin,
    /// Lightning / Golden Wealth coup: a tie, or a winning side × the boost of its hand.
    BoostedCoup,
}

/// A leg's net on every elementary outcome of a shared space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Joint {
    pub space: Space,
    pub probabilities: Vec<Ratio>,
    pub nets: Vec<i64>,
}

/// One leg priced at its stake.
#[derive(Clone, Debug)]
pub(crate) struct PricedLeg {
    pub terms: LegTerms,
    pub class: LegClass,
    pub unpriced: Option<UnpricedReason>,
    pub outcomes: Option<Vec<Outcome>>,
    pub joint: Option<Joint>,
    pub group: String,
    /// Digests of every law row and conditional law the leg's terms use.
    pub sources: Vec<Digest>,
    pub policy: DecisionPolicy,
    pub cap: Option<RoundCap>,
    /// `⌊stake × capped profit multiple⌋`: the profit the round cap is applied to.
    pub capped_profit: Option<Cents>,
}

/// Everything leg pricing reads.
#[derive(Clone, Copy)]
pub(crate) struct Context<'a> {
    pub registry: &'a Registry,
    pub policy: &'a Policy,
    pub table: &'a TableState,
}

impl<'a> Context<'a> {
    pub fn row(&self, id: &str) -> Result<&'a LawRow, QuoteError> {
        self.registry
            .row(id)
            .ok_or_else(|| QuoteError::MissingLaw(id.to_owned()))
    }
}

fn ceil_profit(row: &LawRow, stake: Cents) -> Result<Cents, QuoteError> {
    let multiple = row.max_profit_multiple.unwrap_or(Ratio::ZERO);
    let exact = stake.ratio().checked_mul(multiple)?;
    let ceiling = exact
        .checked_neg()?
        .floor()
        .checked_neg()
        .ok_or(QuoteError::Overflow)?;
    Ok(Cents(
        i64::try_from(ceiling).map_err(|_| QuoteError::Overflow)?,
    ))
}

fn capped_profit(row: &LawRow, stake: Cents) -> Result<Option<Cents>, QuoteError> {
    let Some(multiple) = row.capped_profit_multiple else {
        return Ok(None);
    };
    let profit = stake.ratio().checked_mul(multiple)?.floor();
    Ok(Some(Cents(
        i64::try_from(profit).map_err(|_| QuoteError::Overflow)?,
    )))
}

/// A leg priced exactly from explicit outcomes; `row` supplies fee, draw group and source.
pub(crate) fn exact_leg(
    row: &LawRow,
    leg: &Leg,
    outcomes: Vec<Outcome>,
    class: LegClass,
    horizon: Horizon,
) -> Result<PricedLeg, QuoteError> {
    Ok(PricedLeg {
        terms: LegTerms {
            family: leg.family.clone(),
            target: leg.target,
            law: row.id.clone(),
            stake: leg.stake,
            fee: law::fee(row, leg.stake)?,
            cost: Some(law::cost(&outcomes)?),
            max_profit: law::max_profit(&outcomes),
            horizon,
        },
        class,
        unpriced: None,
        outcomes: Some(outcomes),
        joint: None,
        group: row.group.clone(),
        sources: vec![row.digest],
        policy: DecisionPolicy::NoDecisions,
        cap: row.round_cap,
        capped_profit: capped_profit(row, leg.stake)?,
    })
}

/// A leg priced from its row's exact law at the leg's stake.
pub(crate) fn row_leg(
    row: &LawRow,
    leg: &Leg,
    class: LegClass,
    horizon: Horizon,
) -> Result<PricedLeg, QuoteError> {
    if row.outcomes.is_empty() {
        return unpriced_leg(row, leg, class, horizon, UnpricedReason::PolicyEstimate);
    }
    exact_leg(row, leg, law::row_outcomes(row, leg.stake)?, class, horizon)
}

/// A playable leg without an exact C. Max profit still comes from the row's law or multiple.
pub(crate) fn unpriced_leg(
    row: &LawRow,
    leg: &Leg,
    class: LegClass,
    horizon: Horizon,
    reason: UnpricedReason,
) -> Result<PricedLeg, QuoteError> {
    let max_profit = if row.outcomes.is_empty() {
        ceil_profit(row, leg.stake)?
    } else {
        law::max_profit(&law::row_outcomes(row, leg.stake)?)
    };
    Ok(PricedLeg {
        terms: LegTerms {
            family: leg.family.clone(),
            target: leg.target,
            law: row.id.clone(),
            stake: leg.stake,
            fee: law::fee(row, leg.stake)?,
            cost: None,
            max_profit,
            horizon,
        },
        class,
        unpriced: Some(reason),
        outcomes: None,
        joint: None,
        group: row.group.clone(),
        sources: vec![row.digest],
        policy: DecisionPolicy::NoDecisions,
        cap: row.round_cap,
        capped_profit: capped_profit(row, leg.stake)?,
    })
}

/// A leg on a shared space: its outcomes are the space's probabilities with these nets.
/// `extra` names the conditional law or row the space itself comes from.
pub(crate) fn joint_leg(
    row: &LawRow,
    leg: &Leg,
    class: LegClass,
    horizon: Horizon,
    joint: Joint,
    extra: Option<Digest>,
) -> Result<PricedLeg, QuoteError> {
    let outcomes = joint
        .probabilities
        .iter()
        .zip(&joint.nets)
        .map(|(&probability, &net)| Outcome { probability, net })
        .collect();
    let mut priced = exact_leg(row, leg, outcomes, class, horizon)?;
    priced.joint = Some(joint);
    priced.sources.extend(extra);
    Ok(priced)
}

/// `⌊stake × num / den⌋` in cents.
pub(crate) fn scaled(stake: Cents, num: i64, den: i64) -> Result<i64, QuoteError> {
    let value = Ratio::new(i128::from(num), i128::from(den))?.checked_mul(stake.ratio())?;
    i64::try_from(value.floor()).map_err(|_| QuoteError::Overflow)
}
