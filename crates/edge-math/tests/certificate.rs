//! The A6 certificate and the A5 Kelly rule at the crate level (ECONOMY §3.4).
#![expect(clippy::panic, reason = "a failing test panics with its context")]

use edge_math::{a5_admits, certificate_rate, Atomic, Fixed, Law, MathError, Outcome, A5_C};

const CENTS_PER_CHIP: i128 = 100;

/// A straight-up American Roulette stake of `chips`: the house wins the stake with
/// probability 37/38 and pays 35 times it with probability 1/38.
fn straight_up_cumulant(chips: i128, f_anc_cents: i128) -> Fixed {
    let stake = chips * CENTS_PER_CHIP;
    let outcomes = [
        Outcome {
            net: Atomic(stake),
            weight: 37,
        },
        Outcome {
            net: Atomic(-35 * stake),
            weight: 1,
        },
    ];
    let rate = certificate_rate(Atomic(f_anc_cents)).unwrap_or_else(|e| panic!("{e}"));
    Law::new(&outcomes, 38)
        .and_then(|law| law.cumulant_up(rate))
        .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn fixture_sl1_admits_119_chip_and_refuses_120_chip_straight_up() {
    let f_anc = 500_000 * CENTS_PER_CHIP;
    let admitted = straight_up_cumulant(119, f_anc);
    let refused = straight_up_cumulant(120, f_anc);
    assert!(admitted <= Fixed::ZERO, "119 CHIP: K = {}", admitted.raw());
    assert!(refused > Fixed::ZERO, "120 CHIP: K = {}", refused.raw());
    // The margin is about 7·10⁻⁷ on each side, resolved with many orders of magnitude spare.
    let margin = 6 * 10_i128.pow(11)..8 * 10_i128.pow(11);
    assert!(
        margin.contains(&-admitted.raw()),
        "119 CHIP margin {}",
        admitted.raw()
    );
    assert!(
        margin.contains(&refused.raw()),
        "120 CHIP margin {}",
        refused.raw()
    );
}

#[test]
fn fixture_sl1_rate_is_2_56e_minus_5_per_chip() {
    let rate = certificate_rate(Atomic(50_000_000)).unwrap_or_else(|e| panic!("{e}"));
    // ⌈12.8077·10¹⁸ / 50,000,000⌉: 2.5615·10⁻⁷ per cent, i.e. 2.56·10⁻⁵ per CHIP.
    assert_eq!(rate.raw(), 256_153_052_652);
}

#[test]
fn certificate_cumulant_is_zero_for_a_riskless_draw() {
    let outcomes = [Outcome {
        net: Atomic(0),
        weight: 1,
    }];
    let rate = certificate_rate(Atomic(50_000_000)).unwrap_or_else(|e| panic!("{e}"));
    let k = Law::new(&outcomes, 1).and_then(|law| law.cumulant_up(rate));
    assert_eq!(k, Ok(Fixed::ZERO));
}

fn units(value: i128) -> Fixed {
    Fixed::from_units(value).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a5_admits_exactly_up_to_c_times_k_times_mean() {
    // At mean 1 the limit c·K·mean is the exact integer c·K.
    let capacity = Atomic(1_000_000);
    let mean = units(1);
    let limit = Fixed::from_raw(A5_C.raw() * 1_000_000);
    assert_eq!(a5_admits(limit, capacity, mean), Ok(true));
    let above = Fixed::from_raw(limit.raw() + 1);
    assert_eq!(a5_admits(above, capacity, mean), Ok(false));
}

#[test]
fn a5_matches_two_over_l_on_an_even_money_bet() {
    // Var ≤ (2/L)·K·mean ⇔ Var/mean ≤ 0.172359…·K; at K = 500,000 CHIP in cents
    // the limit ratio is 8,617,955.81 cents.
    let capacity = Atomic(50_000_000);
    let mean = units(1);
    assert_eq!(a5_admits(units(8_617_955), capacity, mean), Ok(true));
    assert_eq!(a5_admits(units(8_617_956), capacity, mean), Ok(false));
}

#[test]
fn a5_refuses_a_risky_draw_without_positive_mean() {
    let capacity = Atomic(50_000_000);
    assert_eq!(a5_admits(units(1), capacity, Fixed::ZERO), Ok(false));
    assert_eq!(a5_admits(units(1), capacity, units(-1)), Ok(false));
    assert_eq!(a5_admits(Fixed::ZERO, capacity, units(-1)), Ok(false));
    assert_eq!(a5_admits(Fixed::ZERO, capacity, Fixed::ZERO), Ok(true));
}

#[test]
fn a5_handles_values_beyond_128_bits_exactly() {
    let variance = Fixed::from_raw(i128::MAX);
    let capacity = Atomic(10_i128.pow(20));
    assert_eq!(
        a5_admits(variance, capacity, Fixed::from_raw(10_i128.pow(19))),
        Ok(true)
    );
    assert_eq!(
        a5_admits(variance, Atomic(1), Fixed::from_raw(1)),
        Ok(false)
    );
}

#[test]
fn a5_refuses_negative_inputs_and_overflowing_capacity() {
    let mean = units(1);
    assert_eq!(
        a5_admits(units(-1), Atomic(1), mean),
        Err(MathError::NegativeValue)
    );
    assert_eq!(
        a5_admits(units(1), Atomic(-1), mean),
        Err(MathError::NegativeValue)
    );
    assert_eq!(
        a5_admits(units(1), Atomic(i128::MAX), mean),
        Err(MathError::Overflow)
    );
}
