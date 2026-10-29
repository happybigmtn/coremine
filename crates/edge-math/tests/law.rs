//! Liability vectors, the cumulant, and the two-point bound.
#![expect(clippy::panic, reason = "a failing test panics with its context")]

use edge_math::{aggregate_by_net, Atomic, Fixed, Law, MathError, Outcome, TwoPointBound};
use proptest::prelude::*;

fn outcome(net: i128, weight: u128) -> Outcome {
    Outcome {
        net: Atomic(net),
        weight,
    }
}

#[test]
fn a_law_needs_outcomes_a_denominator_and_weights_that_sum_to_it() {
    assert_eq!(Law::new(&[], 1), Err(MathError::EmptyLaw));
    assert_eq!(
        Law::new(&[outcome(1, 0)], 0),
        Err(MathError::DivisionByZero)
    );
    let short = [outcome(1, 1), outcome(-1, 1)];
    assert_eq!(
        Law::new(&short, 3),
        Err(MathError::WeightsDoNotSumToDenominator)
    );
    let overflowing = [outcome(1, u128::MAX), outcome(-1, 1)];
    assert_eq!(
        Law::new(&overflowing, 1),
        Err(MathError::WeightsDoNotSumToDenominator)
    );
}

#[test]
fn aggregation_merges_equal_nets_and_keeps_the_cumulant() {
    let mut outcomes = [
        outcome(5, 2),
        outcome(-35, 1),
        outcome(5, 3),
        outcome(0, 4),
        outcome(-35, 2),
    ];
    let original = outcomes;
    let count = aggregate_by_net(&mut outcomes).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(count, 3);
    assert_eq!(
        &outcomes[..count],
        &[outcome(-35, 3), outcome(0, 4), outcome(5, 5)]
    );
    let rate = Fixed::from_raw(10_i128.pow(16));
    let merged = Law::new(&outcomes[..count], 12).and_then(|law| law.cumulant_up(rate));
    let separate = Law::new(&original, 12).and_then(|law| law.cumulant_up(rate));
    let (merged, separate) = (merged.map(Fixed::raw), separate.map(Fixed::raw));
    assert!(
        matches!((merged, separate), (Ok(m), Ok(s)) if (m - s).abs() <= 4),
        "{merged:?} {separate:?}"
    );
}

#[test]
fn aggregation_refuses_an_overflowing_weight() {
    let mut outcomes = [outcome(1, u128::MAX), outcome(1, 1)];
    assert_eq!(aggregate_by_net(&mut outcomes), Err(MathError::Overflow));
}

#[test]
fn zero_weight_outcomes_do_not_move_the_cumulant() {
    let rate = Fixed::from_raw(10_i128.pow(15));
    let with_ghost = [
        outcome(1_000, 3),
        outcome(-10_000_000, 0),
        outcome(-2_000, 1),
    ];
    let without = [outcome(1_000, 3), outcome(-2_000, 1)];
    let a = Law::new(&with_ghost, 4).and_then(|law| law.cumulant_up(rate));
    let b = Law::new(&without, 4).and_then(|law| law.cumulant_up(rate));
    assert_eq!(a, b);
}

#[test]
fn cumulant_refuses_an_overflowing_rate_times_gain() {
    let outcomes = [outcome(i128::MAX, 1)];
    let k = Law::new(&outcomes, 1).and_then(|law| law.cumulant_up(Fixed::from_raw(2)));
    assert_eq!(k, Err(MathError::Overflow));
}

fn units(value: i128) -> Fixed {
    Fixed::from_units(value).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn fractional_gain_cumulant_preserves_sub_atomic_potential() {
    let scale = 10_i128.pow(18);
    let outcomes = [outcome(scale / 2, 1), outcome(-scale / 4, 1)];
    let rate = Fixed::from_raw(scale / 100);
    let actual = match Law::new(&outcomes, 2).and_then(|law| law.cumulant_fixed_up(rate)) {
        Ok(value) => value.raw(),
        Err(error) => panic!("fractional-law pricing failed: {error}"),
    };
    // Independent Decimal90: ln((exp(-0.005) + exp(0.0025))/2) × 10^18
    // = -1242968766479430.3896681100875728540244123703454663584085255...
    // Both exponents are exact here. The documented cumulant error is at most
    // 2 + ceil((n + 2)/p_min) = 10 raw units (n = 2, p_min = 1/2).
    let minimum = -1_242_968_766_479_430;
    let maximum = -1_242_968_766_479_431 + 10;
    assert!(
        (minimum..=maximum).contains(&actual),
        "directed-up cumulant: {actual}"
    );
    // Integer-unit input under the fractional API is the same law after scaling.
    let integers = [outcome(2, 1), outcome(-1, 1)];
    let fixed = [outcome(2 * scale, 1), outcome(-scale, 1)];
    let integer = Law::new(&integers, 2).and_then(|law| law.cumulant_up(rate));
    let fractional = Law::new(&fixed, 2).and_then(|law| law.cumulant_fixed_up(rate));
    match (integer, fractional) {
        (Ok(integer), Ok(fractional)) => assert_eq!(integer, fractional),
        (Err(error), _) | (_, Err(error)) => {
            panic!("integer/fractional-law pricing failed: {error}")
        }
    }
}

#[test]
fn two_point_bound_needs_a_mean_inside_its_range() {
    let refuse = |mean, profit, gain| TwoPointBound::new(mean, Atomic(profit), Atomic(gain));
    assert_eq!(refuse(units(0), -1, 5), Err(MathError::MeanOutsideRange));
    assert_eq!(refuse(units(0), 5, -1), Err(MathError::MeanOutsideRange));
    assert_eq!(refuse(units(6), 5, 5), Err(MathError::MeanOutsideRange));
    assert_eq!(refuse(units(-6), 5, 5), Err(MathError::MeanOutsideRange));
    assert_eq!(refuse(units(0), 0, 0), Err(MathError::DivisionByZero));
    assert_eq!(refuse(units(0), i128::MAX, 5), Err(MathError::Overflow));
}

#[test]
fn two_point_variance_is_g_minus_c_times_c_plus_m() {
    // M = 35, g⁺ = 1, C = ⌊1/19⌋ (a 1-unit straight-up): (1 − 1/19)(1/19 + 35) = 33.2077…
    let mean = Fixed::from_raw(52_631_578_947_368_421);
    let bound = TwoPointBound::new(mean, Atomic(35), Atomic(1)).unwrap_or_else(|e| panic!("{e}"));
    let variance = bound.variance_up().unwrap_or_else(|e| panic!("{e}")).raw();
    assert_eq!(variance, 33_207_756_232_686_980_612);
}

/// A random law on integer gains in `[−loss, gain]`, both ends present.
fn law_strategy() -> impl Strategy<Value = (Vec<Outcome>, u128, i128, i128)> {
    (1_i128..=1_000_000, 1_i128..=1_000_000).prop_flat_map(|(loss, gain)| {
        let inner = prop::collection::vec((-loss..=gain, 1_u128..=1_000), 0..6);
        (
            Just(loss),
            Just(gain),
            1_u128..=1_000,
            1_u128..=1_000,
            inner,
        )
            .prop_map(|(loss, gain, w_loss, w_gain, inner)| {
                let mut outcomes = vec![outcome(-loss, w_loss), outcome(gain, w_gain)];
                outcomes.extend(inner.into_iter().map(|(net, weight)| outcome(net, weight)));
                let denominator = outcomes.iter().map(|o| o.weight).sum();
                (outcomes, denominator, loss, gain)
            })
    })
}

/// The mean house gain per atomic unit at scale 10¹⁸, rounded down (a lower mean only
/// raises the two-point bound, so the comparison stays conservative).
fn mean_down(outcomes: &[Outcome], denominator: u128) -> Fixed {
    let total: i128 = outcomes
        .iter()
        .map(|o| o.net.0 * i128::try_from(o.weight).unwrap_or(0) * 10_i128.pow(18))
        .sum();
    Fixed::from_raw(total.div_euclid(i128::try_from(denominator).unwrap_or(1)))
}

/// The crate's documented cumulant error bound, `2 + ⌈(n + 2)·10¹⁸ / S⌉` raw, with
/// `S ≥ 10¹⁸·p` for the probability `p` of the smallest net (the largest exponent at r > 0).
fn documented_error(outcomes: &[Outcome], denominator: u128) -> i128 {
    let smallest = outcomes
        .iter()
        .min_by_key(|o| o.net)
        .map_or(1, |o| o.weight);
    let n = u128::try_from(outcomes.len()).unwrap_or(u128::MAX);
    i128::try_from(2 + ((n + 2) * denominator).div_ceil(smallest)).unwrap_or(i128::MAX)
}

proptest! {
    #[test]
    fn cumulant_is_zero_at_rate_zero_to_rounding((outcomes, denominator, _, _) in law_strategy()) {
        let k = Law::new(&outcomes, denominator).and_then(|law| law.cumulant_up(Fixed::ZERO));
        let k = k.map_err(|e| TestCaseError::fail(e.to_string()))?.raw();
        // At r = 0, S = 10¹⁸ exactly, so the bound is 2 + n + 2.
        let bound = 4 + i128::try_from(outcomes.len()).unwrap_or(i128::MAX);
        prop_assert!((0..=bound).contains(&k), "K(0) = {k}");
    }

    #[test]
    fn cumulant_is_convex_in_the_rate(
        (outcomes, denominator, loss, gain) in law_strategy(),
        a in 0_i128..=1_000_000,
        b in 0_i128..=1_000_000,
    ) {
        // Rates up to 2·10⁻⁶ per atomic unit over gains up to 10⁶ keep r·g ≤ 2.
        let span = loss.max(gain);
        // An exact midpoint: one raw unit of r moves K by up to 10⁶ raw here.
        let low = a * 10_i128.pow(12) / span;
        let half = b * 10_i128.pow(12) / span / 2;
        let (middle, high) = (low + half, low + 2 * half);
        let law = Law::new(&outcomes, denominator).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let k = |rate| law.cumulant_up(Fixed::from_raw(rate)).map(Fixed::raw);
        let (k_low, k_mid, k_high) = (k(low), k(middle), k(high));
        let (k_low, k_mid, k_high) = (k_low.map_err(|e| TestCaseError::fail(e.to_string()))?,
            k_mid.map_err(|e| TestCaseError::fail(e.to_string()))?,
            k_high.map_err(|e| TestCaseError::fail(e.to_string()))?);
        // Midpoint convexity of the truth; each rounded-up value is within the documented
        // error above it.
        let tolerance = 2 * documented_error(&outcomes, denominator);
        prop_assert!(k_low + k_high + tolerance >= 2 * k_mid,
            "K({low}) = {k_low}, K({middle}) = {k_mid}, K({high}) = {k_high}");
    }

    #[test]
    fn two_point_bound_covers_every_law_with_the_same_mean_and_range(
        (outcomes, denominator, loss, gain) in law_strategy(),
        a in 0_i128..=1_000_000,
    ) {
        let rate = Fixed::from_raw(a * 10_i128.pow(12) / loss.max(gain));
        let law = Law::new(&outcomes, denominator).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let exact = law.cumulant_up(rate).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mean = mean_down(&outcomes, denominator);
        let bound = TwoPointBound::new(mean, Atomic(loss), Atomic(gain))
            .and_then(|bound| bound.cumulant_up(rate))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        // Both are rounded up; the bound may equal the law (a two-point law), so allow the
        // law's own documented rounding error.
        let tolerance = documented_error(&outcomes, denominator);
        prop_assert!(bound.raw() + tolerance >= exact.raw(), "bound {bound:?} < law {exact:?}");
    }
}
