//! Joint book pricing: legs are summed as a signed total, never clamped one by one
//! (ECONOMY §3.1 "Mixed books").
use crate::economy::{
    hash::Digest,
    quote::{
        games::model_id,
        law::{self, Outcome},
        legs::{Context, LegClass, PricedLeg},
        policy::Profile,
        types::{
            DecisionPolicy, Eligibility, GameId, Horizon, Information, MaxProfitBasis, Moments,
            MomentsGap, NoEdgeReason, PayoutPolicy, Pricing, QuoteTerms, RoundCap, TableState,
            UnpricedReason,
        },
        QuoteError,
    },
    ratio::Ratio,
    units::{Cents, ModelId},
};

fn sum_cents(mut values: impl Iterator<Item = Cents>) -> Result<Cents, QuoteError> {
    values.try_fold(Cents::ZERO, |total, value| {
        total.checked_add(value).ok_or(QuoteError::Overflow)
    })
}

/// The most contingent stake a book's decisions can add (ECONOMY §3.1: split, double and
/// insurance stakes are part of S). Per Blackjack Main: three splits to four hands and a
/// double on each (7·Main) plus insurance on ⌊Main/2⌋. Per Lightning Blackjack Main: one
/// split or one double (no double after split) plus insurance. Every other family: none.
fn max_contingent_stake(game: GameId, legs: &[PricedLeg]) -> Result<Cents, QuoteError> {
    let per_main = match game {
        GameId::Blackjack => 7,
        GameId::LightningBlackjack => 1,
        GameId::Craps
        | GameId::Baccarat
        | GameId::AmericanRoulette
        | GameId::XxxtremeLightningRoulette
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::DragonTiger
        | GameId::DreamCatcher
        | GameId::MegaBall => return Ok(Cents::ZERO),
    };
    let mut total = Cents::ZERO;
    for leg in legs.iter().filter(|leg| leg.terms.family == "Main") {
        let stake = leg.terms.stake.0;
        let added = stake
            .checked_mul(per_main)
            .and_then(|doubles| doubles.checked_add(stake / 2))
            .ok_or(QuoteError::Overflow)?;
        total = total
            .checked_add(Cents(added))
            .ok_or(QuoteError::Overflow)?;
    }
    Ok(total)
}

/// Exact joint outcomes: a single leg's own law, or legs on one shared space summed per
/// elementary outcome. `None` when the joint law is not modelled.
fn joint_outcomes(legs: &[PricedLeg]) -> Result<Option<Vec<Outcome>>, QuoteError> {
    if let [leg] = legs {
        return Ok(leg.outcomes.clone());
    }
    let Some(first) = legs.first().and_then(|leg| leg.joint.as_ref()) else {
        return Ok(None);
    };
    let mut nets = vec![0_i64; first.nets.len()];
    for leg in legs {
        let Some(joint) = leg.joint.as_ref().filter(|j| j.space == first.space) else {
            return Ok(None);
        };
        for (total, net) in nets.iter_mut().zip(&joint.nets) {
            *total = total.checked_add(*net).ok_or(QuoteError::Overflow)?;
        }
    }
    Ok(Some(
        first
            .probabilities
            .iter()
            .zip(nets)
            .map(|(&probability, net)| Outcome { probability, net })
            .collect(),
    ))
}

fn profit_limit(cap: RoundCap, stake: Cents) -> Result<Cents, QuoteError> {
    match cap {
        RoundCap::Profit { cents } => Ok(cents),
        RoundCap::Return { cents } => cents.checked_sub(stake).ok_or(QuoteError::Overflow),
    }
}

/// How many draws a leg's horizon spans: one draw, a window of rolls, a whole life or a carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Span {
    OneDraw,
    Rolls(u8),
    Life,
    Carry,
}

fn span(horizon: Horizon) -> Span {
    match horizon {
        Horizon::SingleDraw | Horizon::RollWindow { rolls: 1 } => Span::OneDraw,
        Horizon::RollWindow { rolls } => Span::Rolls(rolls),
        Horizon::ResolvedLife => Span::Life,
        Horizon::CarryAcrossRounds => Span::Carry,
    }
}

/// One horizon per book (D70): every leg spans the same draws, and a resolved-life contract
/// is a book of its own.
fn check_horizons(legs: &[PricedLeg]) -> Result<(), QuoteError> {
    let mut spans = legs.iter().map(|leg| span(leg.terms.horizon));
    let first = spans.next().ok_or(QuoteError::EmptyBook)?;
    let lone_life = first == Span::Life && legs.len() > 1;
    if lone_life || spans.any(|other| other != first) {
        return Err(QuoteError::MixedHorizons);
    }
    Ok(())
}

/// True when the round cap can bind. Legs with a capped profit multiple are measured by
/// Σ ⌊stake × multiple⌋, the profit the cap is applied to (D74); otherwise by the book's
/// maximum profit.
fn cap_binds(legs: &[PricedLeg], max_profit: Cents, limit: Cents) -> Result<bool, QuoteError> {
    if legs.iter().all(|leg| leg.capped_profit.is_none()) {
        return Ok(max_profit > limit);
    }
    let exposure = sum_cents(
        legs.iter()
            .map(|leg| leg.capped_profit.unwrap_or(leg.terms.max_profit)),
    )?;
    Ok(exposure > limit)
}

fn pricing(legs: &[PricedLeg], cap_binds: bool) -> Result<Pricing, QuoteError> {
    if let Some(reason) = legs.iter().find_map(|leg| leg.unpriced) {
        return Ok(Pricing::Unpriced { reason });
    }
    if cap_binds {
        return Ok(Pricing::Unpriced {
            reason: UnpricedReason::RoundCapMayBind,
        });
    }
    let mut cost = Ratio::ZERO;
    for leg in legs {
        cost = cost.checked_add(leg.terms.cost.unwrap_or(Ratio::ZERO))?;
    }
    Ok(Pricing::Exact { cost })
}

fn eligibility(profile: Profile, legs: &[PricedLeg], pricing: Pricing) -> Eligibility {
    for leg in legs {
        if let LegClass::NotOffered(reason) = leg.class {
            return match profile {
                Profile::Mainnet => Eligibility::NotOfferedForValue(reason),
                Profile::Testnet => Eligibility::TestnetOnly(reason),
            };
        }
    }
    if let Some(reason) = legs.iter().find_map(|leg| match leg.class {
        LegClass::NoEdge(reason) => Some(reason),
        _ => None,
    }) {
        return Eligibility::NoEdge(reason);
    }
    let cost = match pricing {
        Pricing::Unpriced { reason } => return Eligibility::NoEdge(NoEdgeReason::Unpriced(reason)),
        Pricing::Exact { cost } => cost,
    };
    let free_odds = legs.iter().any(|leg| {
        leg.class == LegClass::EarnsWhenPositive && leg.terms.cost.is_none_or(|c| !c.is_positive())
    });
    if free_odds {
        Eligibility::NoEdge(NoEdgeReason::OddsWithoutCost)
    } else if cost.is_positive() {
        Eligibility::Earns
    } else {
        Eligibility::NoEdge(NoEdgeReason::NonPositiveCost)
    }
}

fn information(table: &TableState) -> Information {
    match table {
        TableState::Stateless => Information::Public,
        TableState::Craps { point } => Information::CrapsPoint { point: *point },
        TableState::Shoe { shoe } | TableState::Baccarat { shoe, .. } => {
            Information::RemainingShoe { shoe: *shoe }
        }
        TableState::LightningCarry { carry } => Information::LightningCarry { carry: *carry },
    }
}

fn law_hash(game: GameId, legs: &[PricedLeg]) -> Result<Digest, QuoteError> {
    let mut sources: Vec<String> = legs
        .iter()
        .flat_map(|leg| leg.sources.iter().map(|digest| digest.to_hex()))
        .collect();
    sources.sort();
    sources.dedup();
    Ok(Digest::of_json(&(model_id(game), sources))?)
}

fn rate(cost: Option<Ratio>, denominator: Cents) -> Result<Option<Ratio>, QuoteError> {
    match cost {
        Some(cost) if denominator.0 > 0 => Ok(Some(cost.checked_div(denominator.ratio())?)),
        _ => Ok(None),
    }
}

/// The per-draw law for A5 and A6. A Mega Ball book of several cards whose shared cap can bind
/// has no certified bound (D71, ticket 24), nor has a single capped card, whose capped law is
/// tabulated only as its edge; other books without an exact law use the two-point bound.
fn moments(
    game: GameId,
    cards: usize,
    cap_binds: bool,
    pricing: Pricing,
    outcomes: Option<&[Outcome]>,
) -> Moments {
    let mega = game == GameId::MegaBall;
    if mega && cards > 1 && cap_binds {
        return Moments::Unavailable {
            reason: MomentsGap::MultiCardBoundOpen,
        };
    }
    match (pricing, outcomes) {
        (Pricing::Unpriced { .. }, _) => Moments::Unavailable {
            reason: MomentsGap::Unpriced,
        },
        (Pricing::Exact { .. }, Some(outcomes)) => law::moments(outcomes),
        (Pricing::Exact { .. }, None) => Moments::Unavailable {
            reason: if mega && cards == 1 {
                MomentsGap::MultiCardBoundOpen
            } else {
                MomentsGap::JointLawNotModelled
            },
        },
    }
}

/// Assembles the frozen terms of a book from its priced legs.
pub(crate) fn assemble(
    ctx: Context<'_>,
    game: GameId,
    legs: Vec<PricedLeg>,
) -> Result<QuoteTerms, QuoteError> {
    let group = legs
        .first()
        .map(|leg| leg.group.clone())
        .ok_or(QuoteError::EmptyBook)?;
    check_horizons(&legs)?;
    if legs.iter().any(|leg| leg.group != group) {
        return Err(QuoteError::MixedDraws);
    }
    let stake = sum_cents(legs.iter().map(|leg| leg.terms.stake))?;
    let fees = sum_cents(legs.iter().map(|leg| leg.terms.fee))?;
    let outcomes = joint_outcomes(&legs)?;
    let (mut max_profit, basis) = match &outcomes {
        Some(outcomes) => (law::max_profit(outcomes), MaxProfitBasis::Joint),
        None => (
            sum_cents(legs.iter().map(|leg| leg.terms.max_profit))?,
            MaxProfitBasis::LegSum,
        ),
    };
    let cap = legs.iter().find_map(|leg| leg.cap);
    let mut cap_binds = false;
    if let Some(cap) = cap {
        let limit = profit_limit(cap, stake)?;
        cap_binds = self::cap_binds(&legs, max_profit, limit)?;
        max_profit = max_profit.min(limit);
    }
    let pricing = pricing(&legs, cap_binds)?;
    let eligibility = eligibility(ctx.policy.profile, &legs, pricing);
    let cost = pricing.cost();
    let credit = match (eligibility, cost) {
        (Eligibility::Earns, Some(cost)) => {
            cost.checked_mul(Ratio::integer(i128::from(ctx.policy.kappa)))?
        }
        _ => Ratio::ZERO,
    };
    let all_in = stake.checked_add(fees).ok_or(QuoteError::Overflow)?;
    let decision_policy = legs
        .iter()
        .map(|leg| leg.policy)
        .find(|policy| *policy != DecisionPolicy::NoDecisions)
        .unwrap_or(DecisionPolicy::NoDecisions);
    Ok(QuoteTerms {
        game,
        stake,
        max_contingent_stake: max_contingent_stake(game, &legs)?,
        fees,
        carry_life_epochs: (game == GameId::LightningBlackjack)
            .then_some(ctx.policy.lightning_carry_life_epochs),
        pricing,
        rate_stake: rate(cost, stake)?,
        rate_all_in: rate(cost, all_in)?,
        max_profit,
        max_profit_basis: basis,
        draw_law_id: group,
        model_id: ModelId::new(model_id(game))?,
        law_hash: law_hash(game, &legs)?,
        decision_policy,
        policy_hash: ctx.policy.hash()?,
        information: information(ctx.table),
        payout_policy: PayoutPolicy {
            floor_cents_per_leg: true,
            round_cap: cap,
        },
        eligibility,
        credit,
        moments: moments(game, legs.len(), cap_binds, pricing, outcomes.as_deref()),
        legs: legs.into_iter().map(|leg| leg.terms).collect(),
    })
}
