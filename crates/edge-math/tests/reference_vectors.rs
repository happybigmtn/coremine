//! Every directed result brackets the 60-digit reference, within its documented bound.
#![expect(clippy::panic, reason = "a failing test panics with its context")]

mod common;

use common::{int, lines, outcomes, uint};
use edge_math::{
    certificate_rate, exp, ln, mul_div_ceil, mul_div_floor, Atomic, Fixed, Law, MathError,
    RootGrid, Rounding, RunningPower, TwoPointBound, A5_C, D_168, D_2160, D_720, L,
    LN_365_OVER_PSI_C, SCALE,
};

#[test]
fn at_least_ten_thousand_vectors_are_committed() {
    let kinds = [
        "muldiv", "exp", "ln", "cumulant", "twopoint", "grid", "rate", "power", "const",
    ];
    let count: usize = kinds.iter().map(|kind| lines(kind).len()).sum();
    assert!(count >= 10_000, "only {count} vectors");
}

#[test]
fn mul_div_matches_exact_quotients() {
    let vectors = lines("muldiv");
    assert!(vectors.len() >= 1_000);
    for v in vectors {
        let (a, b, d) = (uint(v[0]), uint(v[1]), uint(v[2]));
        if v[3] == "overflow" {
            assert_eq!(mul_div_floor(a, b, d), Err(MathError::Overflow), "{v:?}");
            assert_eq!(mul_div_ceil(a, b, d), Err(MathError::Overflow), "{v:?}");
        } else {
            assert_eq!(mul_div_floor(a, b, d), Ok(uint(v[3])), "floor {v:?}");
            assert_eq!(mul_div_ceil(a, b, d), Ok(uint(v[4])), "ceil {v:?}");
        }
    }
}

#[test]
fn mul_div_by_zero_is_refused() {
    assert_eq!(mul_div_floor(1, 1, 0), Err(MathError::DivisionByZero));
    assert_eq!(mul_div_ceil(1, 1, 0), Err(MathError::DivisionByZero));
}

fn directed(f: fn(Fixed, Rounding) -> Result<Fixed, MathError>, x: i128) -> (i128, i128) {
    let down = f(Fixed::from_raw(x), Rounding::Down).unwrap_or_else(|e| panic!("{x}: {e}"));
    let up = f(Fixed::from_raw(x), Rounding::Up).unwrap_or_else(|e| panic!("{x}: {e}"));
    (down.raw(), up.raw())
}

#[test]
fn exp_brackets_the_reference_within_its_bound() {
    let vectors = lines("exp");
    assert!(vectors.len() >= 3_900);
    for v in vectors {
        let (down, up) = directed(exp, int(v[0]));
        let (floor, ceil) = (int(v[1]), int(v[2]));
        assert!(
            down <= floor && up >= ceil,
            "exp({}) = [{down}, {up}] vs {floor}",
            v[0]
        );
        assert!(
            up - down <= 2 + up / 10_i128.pow(30),
            "exp({}) gap {}",
            v[0],
            up - down
        );
    }
}

#[test]
fn negative_exp_brackets_tiny_inputs_and_reduction_boundaries() {
    let fixture = include_str!("fixtures/negative_exp.txt");
    for row in fixture.lines().filter(|row| !row.starts_with('#')) {
        let fields: Vec<_> = row.split_whitespace().map(int).collect();
        let (down, up) = directed(exp, fields[0]);
        assert!(down <= fields[1] && up >= fields[2], "negative exp: {row}");
        assert!(up - down <= 2, "negative exp interval width: {row}");
    }
}

#[test]
fn near_one_ln_brackets_directed_reciprocal_and_boundary() {
    let fixture = include_str!("fixtures/near_one_ln.txt");
    for row in fixture.lines().filter(|row| !row.starts_with('#')) {
        let fields: Vec<_> = row.split_whitespace().map(int).collect();
        let (down, up) = directed(ln, fields[0]);
        assert!(down <= fields[1] && up >= fields[2], "near-one ln: {row}");
        assert!(up - down <= 2, "near-one ln interval width: {row}");
    }
}

#[test]
fn ln_brackets_the_reference_within_its_bound() {
    let vectors = lines("ln");
    assert!(vectors.len() >= 3_900);
    for v in vectors {
        let (down, up) = directed(ln, int(v[0]));
        let (floor, ceil) = (int(v[1]), int(v[2]));
        assert!(
            down <= floor && up >= ceil,
            "ln({}) = [{down}, {up}] vs {floor}",
            v[0]
        );
        assert!(up - down <= 2, "ln({}) gap {}", v[0], up - down);
    }
}

#[test]
fn exp_and_ln_refuse_out_of_domain_arguments() {
    let too_large = Fixed::from_raw(47 * 10_i128.pow(18));
    assert_eq!(exp(too_large, Rounding::Up), Err(MathError::Overflow));
    assert_eq!(
        exp(Fixed::from_raw(i128::MAX), Rounding::Down),
        Err(MathError::Overflow)
    );
    for x in [0, -1, i128::MIN] {
        for rounding in [Rounding::Down, Rounding::Up] {
            assert_eq!(
                ln(Fixed::from_raw(x), rounding),
                Err(MathError::NonPositiveLogArgument)
            );
        }
    }
}

#[test]
fn exp_far_below_the_scale_is_bracketed_by_zero_and_one_unit() {
    let x = Fixed::from_raw(i128::MIN);
    assert_eq!(exp(x, Rounding::Down), Ok(Fixed::ZERO));
    assert_eq!(exp(x, Rounding::Up), Ok(Fixed::from_raw(1)));
}

#[test]
fn cumulant_is_an_upper_bound_within_its_documented_error() {
    let vectors = lines("cumulant");
    assert!(vectors.len() >= 800);
    for v in vectors {
        let (rate, denominator, allowed) = (int(v[0]), uint(v[1]), int(v[2]));
        let ceil = int(v[4]);
        let outcomes = outcomes(&v[5..]);
        let law = Law::new(&outcomes, denominator).unwrap_or_else(|e| panic!("{v:?}: {e}"));
        let up = law
            .cumulant_up(Fixed::from_raw(rate))
            .unwrap_or_else(|e| panic!("{v:?}: {e}"))
            .raw();
        assert!(up >= ceil, "K below truth: {up} < {ceil} for {v:?}");
        assert!(
            up - ceil <= allowed,
            "K error {} > {allowed} for {v:?}",
            up - ceil
        );
    }
}

#[test]
fn two_point_bound_and_variance_bracket_the_reference() {
    let vectors = lines("twopoint");
    assert!(vectors.len() >= 400);
    for v in vectors {
        let bound = TwoPointBound::new(
            Fixed::from_raw(int(v[1])),
            Atomic(int(v[2])),
            Atomic(int(v[3])),
        )
        .unwrap_or_else(|e| panic!("{v:?}: {e}"));
        let up = bound
            .cumulant_up(Fixed::from_raw(int(v[0])))
            .unwrap_or_else(|e| panic!("{v:?}: {e}"))
            .raw();
        let (allowed, ceil) = (int(v[4]), int(v[6]));
        assert!(
            up >= ceil && up - ceil <= allowed,
            "bound {up} vs {ceil} for {v:?}"
        );
        let variance = bound.variance_up().unwrap_or_else(|e| panic!("{v:?}: {e}"));
        assert_eq!(variance.raw(), int(v[8]), "variance for {v:?}");
    }
}

#[test]
fn root_grid_points_are_exact_floors() {
    let vectors = lines("grid");
    assert_eq!(vectors.len(), 243);
    for v in vectors {
        let grid = RootGrid::new(uint(v[0])).unwrap_or_else(|e| panic!("{v:?}: {e}"));
        let j = usize::try_from(uint(v[1])).unwrap_or(usize::MAX);
        assert_eq!(grid.rate(j).map(Fixed::raw), Ok(int(v[2])), "grid {v:?}");
    }
}

#[test]
fn root_grid_refuses_zero_scale_and_indices_above_80() {
    assert_eq!(RootGrid::new(0), Err(MathError::DivisionByZero));
    let grid = RootGrid::new(100).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(grid.rate(81), Err(MathError::GridIndexOutOfRange));
    assert_eq!(grid.rate(0), Ok(Fixed::from_raw(10_000_000)));
    assert_eq!(grid.rate(80), Ok(Fixed::from_raw(1_000_000_000_000_000)));
}

#[test]
fn certificate_rate_is_the_exact_ceiling() {
    for v in lines("rate") {
        let rate = certificate_rate(Atomic(int(v[0]))).map(Fixed::raw);
        assert_eq!(rate, Ok(int(v[1])), "rate {v:?}");
    }
    assert_eq!(certificate_rate(Atomic(0)), Err(MathError::DivisionByZero));
    assert_eq!(certificate_rate(Atomic(-5)), Err(MathError::DivisionByZero));
}

fn constant(name: &str) -> (i128, i128) {
    let line = lines("const")
        .into_iter()
        .find(|v| v[0] == name)
        .unwrap_or_else(|| panic!("no constant {name}"));
    (int(line[1]), int(line[2]))
}

#[test]
fn constants_equal_the_section_3_3_table_and_their_rounding() {
    assert_eq!(D_168.raw(), 995_882_623_658_297_424);
    assert_eq!(D_720.raw(), 999_037_758_833_783_389);
    assert_eq!(D_2160.raw(), 999_679_150_010_888_888);
    assert_eq!(L.raw(), 11_603_679_828_238_692_564);
    assert_eq!(A5_C.raw(), 172_359_116_211_807_560);
    for (name, value) in [
        ("d168", D_168),
        ("d720", D_720),
        ("d2160", D_2160),
        ("l", L),
    ] {
        assert_eq!(value.raw(), constant(name).1, "{name} is the ceiling");
    }
    assert_eq!(LN_365_OVER_PSI_C.raw(), constant("ln_365_over_psi").1);
}

#[test]
fn a5_constant_is_two_over_l_within_one_unit() {
    let l = L.raw().unsigned_abs();
    let floor_two_over_l = mul_div_floor(2 * SCALE, SCALE, l).unwrap_or(0);
    assert_eq!(A5_C.raw().unsigned_abs(), floor_two_over_l);
    let (truth_floor, truth_ceil) = constant("two_over_l");
    assert!(A5_C.raw() <= truth_ceil && truth_floor - A5_C.raw() <= 1);
}

#[test]
fn running_powers_stay_below_the_true_power_and_fall_monotonically() {
    for (name, base) in [("d168", D_168), ("d720", D_720), ("d2160", D_2160)] {
        let checkpoints = lines("power");
        let mut power = RunningPower::new(base);
        let mut previous = power.value();
        for v in checkpoints.iter().filter(|v| v[0] == name) {
            let n = u64::try_from(uint(v[1])).unwrap_or(u64::MAX);
            while power.exponent() < n {
                power
                    .advance()
                    .unwrap_or_else(|e| panic!("{name}^{n}: {e}"));
                assert!(
                    power.value() <= previous,
                    "{name} rose at {}",
                    power.exponent()
                );
                previous = power.value();
            }
            let truth_floor = int(v[2]);
            let gap = truth_floor - power.value().raw();
            let steps = i128::from(n);
            assert!(
                gap >= 0 && gap <= steps,
                "{name}^{n}: {} vs {truth_floor}",
                power.value().raw()
            );
        }
    }
}
