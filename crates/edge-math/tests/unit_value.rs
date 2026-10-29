//! Û₅⁺, the posted multiplier and the pro-rata fraction (ECONOMY §3.7; ticket 16).
//!
//! Û₅⁺ is checked against `tools/unit_value_vectors.py`, a 60-digit mpmath reference whose
//! closed form is itself checked against quadrature on the T1 cases.
#![expect(clippy::panic, reason = "a failing test panics with its context")]

use edge_math::{
    posted_multiplier, pro_rata, unit_value_up, Atomic, Fixed, MathError, UnitValue,
    UnitValueInputs, SCALE,
};

const FIXTURE: &str = include_str!("fixtures/unit_value_vectors.txt");
/// The bound's documented slack, 10⁻⁹ at scale 10¹⁸.
const SLACK: i128 = 1_000_000_000;
/// `S_v`, 306,250.00 EDGE in atomic units.
const GENESIS_STAKE: i128 = 30_625_000;

fn rows(kind: &str) -> Vec<[i128; 6]> {
    FIXTURE
        .lines()
        .filter(|line| line.starts_with(kind))
        .map(|line| {
            let fields: Vec<i128> = line
                .split_whitespace()
                .skip(1)
                .map(|field| field.parse().unwrap_or_else(|_| panic!("{line}")))
                .collect();
            fields
                .try_into()
                .unwrap_or_else(|_| panic!("six fields: {line}"))
        })
        .collect()
}

fn inputs(supply: i128, stake: i128, mu: i128, days: i128) -> UnitValueInputs {
    UnitValueInputs {
        supply: Atomic(supply),
        genesis_stake: Atomic(stake),
        mu_per_day: Fixed::from_raw(mu),
        days_to_sunset: u32::try_from(days).unwrap_or_else(|_| panic!("days {days}")),
    }
}

fn bounded(value: Result<UnitValue, MathError>) -> i128 {
    match value {
        Ok(UnitValue::Bounded(up)) => up.raw(),
        other => panic!("expected a bounded Û₅⁺, got {other:?}"),
    }
}

fn assert_brackets(row: [i128; 6]) {
    let [supply, stake, mu, days, floor, ceil] = row;
    let up = bounded(unit_value_up(inputs(supply, stake, mu, days)));
    assert!(
        up >= ceil && up <= floor + SLACK,
        "Û₅⁺{row:?} = {up}, outside [{ceil}, {floor} + 10⁻⁹]"
    );
}

#[test]
fn t1_closed_form_cases_are_bounded_within_one_billionth() {
    let cases = rows("t1");
    assert_eq!(cases.len(), 4);
    for row in cases {
        assert_brackets(row);
    }
}

#[test]
fn every_reference_point_is_bounded_within_one_billionth() {
    let points = rows("uv");
    assert!(points.len() >= 1_000, "only {} points", points.len());
    for row in points {
        assert_brackets(row);
    }
}

#[test]
fn no_demand_values_a_unit_at_zero() {
    let value = unit_value_up(inputs(5_000_000, GENESIS_STAKE, 0, 1_000));
    assert_eq!(value, Ok(UnitValue::Bounded(Fixed::ZERO)));
}

#[test]
fn an_empty_supply_with_nothing_beside_it_is_unbounded() {
    let mu = 30_400 * SCALE.cast_signed();
    assert_eq!(
        unit_value_up(inputs(0, GENESIS_STAKE, mu, 0)),
        Ok(UnitValue::Unbounded)
    );
    assert_eq!(
        unit_value_up(inputs(0, 0, mu, 500)),
        Ok(UnitValue::Unbounded)
    );
    let before_sunset = unit_value_up(inputs(0, GENESIS_STAKE, mu, 500));
    assert!(matches!(before_sunset, Ok(UnitValue::Bounded(_))));
}

#[test]
fn negative_inputs_are_refused() {
    let mu = SCALE.cast_signed();
    for bad in [
        inputs(-1, 0, mu, 1),
        inputs(1, -1, mu, 1),
        inputs(1, 0, -1, 1),
    ] {
        assert_eq!(unit_value_up(bad), Err(MathError::NegativeValue));
    }
}

#[test]
fn close_a_posts_one_with_the_farmer_cap() {
    // §6 Close A: S = 110,960.00, S_v = 306,250.00, μ = 304 CHIP a day, e = 365, so
    // T_sun = 1,825 − 365 − 1 = 1,459; the 60-digit value is 0.891356…
    let up = bounded(unit_value_up(inputs(
        11_096_000,
        GENESIS_STAKE,
        30_400 * SCALE.cast_signed(),
        1_459,
    )));
    assert_eq!((up + 50_000_000_000_000) / 100_000_000_000_000, 8_914);
    assert_eq!(
        posted_multiplier(UnitValue::Bounded(Fixed::from_raw(up)), 0),
        100
    );
}

#[test]
fn t3_posted_path_grows_one_percent_a_day_past_the_stall_up_to_the_cap() {
    // ⌊100·min(1.25, 1.10·1.01^k)⌋, computed with exact fractions.
    let expected = [
        110, 111, 112, 113, 114, 115, 116, 117, 119, 120, 121, 122, 123, 125, 125, 125,
    ];
    for (k, want) in (0_u32..).zip(expected) {
        assert_eq!(
            posted_multiplier(UnitValue::Bounded(Fixed::ZERO), k),
            want,
            "k = {k}"
        );
    }
    assert_eq!(
        posted_multiplier(UnitValue::Bounded(Fixed::ZERO), u32::MAX),
        125
    );
}

fn fixed(numerator: i128, denominator: i128) -> UnitValue {
    UnitValue::Bounded(Fixed::from_raw(
        numerator * SCALE.cast_signed() / denominator,
    ))
}

#[test]
fn the_farmer_cap_keeps_m_times_u_at_or_below_nine_tenths() {
    assert_eq!(posted_multiplier(fixed(8, 10), 13), 112, "0.9/0.8 = 1.125");
    assert_eq!(
        posted_multiplier(fixed(72, 100), 13),
        125,
        "125 × 0.72 = 90 exactly"
    );
    assert_eq!(
        posted_multiplier(fixed(9, 10), 13),
        100,
        "100 × 0.9 = 90 exactly"
    );
    let above = UnitValue::Bounded(Fixed::from_raw(900_000_000_000_000_001));
    assert_eq!(posted_multiplier(above, 13), 100, "no j qualifies");
    assert_eq!(posted_multiplier(UnitValue::Unbounded, 13), 100);
}

#[test]
fn the_pro_rata_fraction_is_one_unless_the_room_binds() {
    assert_eq!(pro_rata(0, 0), Ok(Fixed::ONE), "Σ = 0");
    assert_eq!(pro_rata(5, 5), Ok(Fixed::ONE));
    assert_eq!(pro_rata(7, 5), Ok(Fixed::ONE));
    assert_eq!(pro_rata(0, 5), Ok(Fixed::ZERO));
    // T2's numbers: room 2,000 against 3,200 requested.
    assert_eq!(
        pro_rata(2_000, 3_200),
        Ok(Fixed::from_raw(625_000_000_000_000_000))
    );
    assert_eq!(pro_rata(1, 3), Ok(Fixed::from_raw(333_333_333_333_333_333)));
}

/// The algorithm's own slack is far inside the spec's 10⁻⁹: every reference point is within
/// 10⁻¹⁴, so a truncated series or fraction shows up here first.
#[test]
fn the_bound_is_within_one_hundred_trillionth_in_practice() {
    for row in rows("uv").into_iter().chain(rows("t1")) {
        let [supply, stake, mu, days, floor, _] = row;
        let up = bounded(unit_value_up(inputs(supply, stake, mu, days)));
        assert!(up - floor <= 10_000, "{row:?}: Û₅⁺ = {up}");
    }
}
