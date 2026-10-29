//! Exact per-leg outcome laws at a concrete stake, with the game's integer settlement.
use crate::economy::{
    quote::{
        registry::LawRow,
        types::{DrawLaw, LawPoint, Moments, MomentsGap, Variance},
    },
    ratio::{Ratio, RatioError},
    units::Cents,
};
use std::collections::BTreeMap;

/// One outcome of a leg or book: probability and the player's net in cents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub probability: Ratio,
    pub net: i64,
}

fn cents(value: Ratio) -> Result<i64, RatioError> {
    i64::try_from(value.floor()).map_err(|_| RatioError::Overflow)
}

/// Mandatory fee for `stake` under a fee per unit (`⌊stake × fee⌋`, e.g. stake / 5).
pub(crate) fn fee(row: &LawRow, stake: Cents) -> Result<Cents, RatioError> {
    cents(stake.ratio().checked_mul(row.fee_unit)?).map(Cents)
}

/// Outcomes of one leg: each gross is `⌊stake × gross per unit⌋`; net = gross − stake − fee.
pub(crate) fn row_outcomes(row: &LawRow, stake: Cents) -> Result<Vec<Outcome>, RatioError> {
    let fee = fee(row, stake)?;
    let debit = stake.0.checked_add(fee.0).ok_or(RatioError::Overflow)?;
    row.outcomes
        .iter()
        .map(|&(probability, gross_unit)| {
            let gross = cents(stake.ratio().checked_mul(gross_unit)?)?;
            Ok(Outcome {
                probability,
                net: gross.checked_sub(debit).ok_or(RatioError::Overflow)?,
            })
        })
        .collect()
}

/// Exact C = −E[net].
pub(crate) fn cost(outcomes: &[Outcome]) -> Result<Ratio, RatioError> {
    let mut mean = Ratio::ZERO;
    for outcome in outcomes {
        let term = outcome
            .probability
            .checked_mul(Ratio::integer(i128::from(outcome.net)))?;
        mean = mean.checked_add(term)?;
    }
    mean.checked_neg()
}

/// Largest player net with positive probability, floored at zero.
pub(crate) fn max_profit(outcomes: &[Outcome]) -> Cents {
    let best = outcomes
        .iter()
        .filter(|o| o.probability.is_positive())
        .map(|o| o.net)
        .max()
        .unwrap_or(0);
    Cents(best.max(0))
}

/// Aggregates outcomes by net into a sorted law.
pub(crate) fn aggregate(outcomes: &[Outcome]) -> Result<DrawLaw, RatioError> {
    let mut by_net: BTreeMap<i64, Ratio> = BTreeMap::new();
    for outcome in outcomes.iter().filter(|o| o.probability.is_positive()) {
        let slot = by_net.entry(outcome.net).or_insert(Ratio::ZERO);
        *slot = slot.checked_add(outcome.probability)?;
    }
    Ok(DrawLaw {
        points: by_net
            .into_iter()
            .map(|(net, probability)| LawPoint {
                probability,
                net: Cents(net),
            })
            .collect(),
    })
}

fn mean(law: &DrawLaw) -> Result<Ratio, RatioError> {
    let mut mean = Ratio::ZERO;
    for point in &law.points {
        let net = Ratio::integer(i128::from(point.net.0));
        mean = mean.checked_add(point.probability.checked_mul(net)?)?;
    }
    Ok(mean)
}

fn second_moment(law: &DrawLaw) -> Result<Ratio, RatioError> {
    let mut square = Ratio::ZERO;
    for point in &law.points {
        let net = Ratio::integer(i128::from(point.net.0));
        square = square.checked_add(point.probability.checked_mul(net)?.checked_mul(net)?)?;
    }
    Ok(square)
}

/// Exact `E[net²] − μ²`, or `E[net²] − m²` with `m = trunc(μ)` (so `m² ≤ μ²`) when `μ²`
/// leaves `i128`.
fn variance(law: &DrawLaw, mean: Ratio) -> Result<Variance, RatioError> {
    let square = second_moment(law)?;
    if let Ok(exact) = mean.checked_mul(mean).and_then(|m2| square.checked_sub(m2)) {
        return Ok(Variance::Exact(exact));
    }
    let whole = Ratio::integer(mean.numer() / mean.denom());
    Ok(Variance::UpperBound(
        square.checked_sub(whole.checked_mul(whole)?)?,
    ))
}

/// Exact law, house-gain mean and variance (exact, or a tight upper bound when `μ²` leaves
/// `i128`); `Overflow` when the law, its mean or its second moment does.
pub(crate) fn moments(outcomes: &[Outcome]) -> Moments {
    let computed = aggregate(outcomes).and_then(|law| {
        let mean = mean(&law)?;
        let variance = variance(&law, mean)?;
        Ok((law, mean.checked_neg()?, variance))
    });
    match computed {
        Ok((law, mean_house_gain, variance)) => Moments::Exact {
            law,
            mean_house_gain,
            variance,
        },
        Err(_) => Moments::Unavailable {
            reason: MomentsGap::Overflow,
        },
    }
}
