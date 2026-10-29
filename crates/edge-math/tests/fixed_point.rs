//! Fixed-point arithmetic with directed rounding.
#![expect(clippy::panic, reason = "a failing test panics with its context")]

use edge_math::{Fixed, MathError, Rounding};

const ONE: i128 = 1_000_000_000_000_000_000;

fn third(sign: i128) -> Fixed {
    Fixed::from_raw(sign * ONE)
        .div(Fixed::from_raw(3 * ONE), Rounding::Down)
        .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn division_rounds_toward_the_requested_infinity() {
    let (one, three) = (Fixed::ONE, Fixed::from_raw(3 * ONE));
    let third_up = one.div(three, Rounding::Up).map(Fixed::raw);
    assert_eq!(third(1).raw(), 333_333_333_333_333_333);
    assert_eq!(third_up, Ok(333_333_333_333_333_334));
    assert_eq!(third(-1).raw(), -333_333_333_333_333_334);
    let minus_third_up = Fixed::from_raw(-ONE)
        .div(three, Rounding::Up)
        .map(Fixed::raw);
    assert_eq!(minus_third_up, Ok(-333_333_333_333_333_333));
    let by_negative = one
        .div(Fixed::from_raw(-3 * ONE), Rounding::Down)
        .map(Fixed::raw);
    assert_eq!(by_negative, Ok(-333_333_333_333_333_334));
}

#[test]
fn multiplication_rounds_toward_the_requested_infinity() {
    let tiny = Fixed::from_raw(1);
    let half = Fixed::from_raw(ONE / 2);
    assert_eq!(tiny.mul(half, Rounding::Down), Ok(Fixed::ZERO));
    assert_eq!(tiny.mul(half, Rounding::Up), Ok(Fixed::from_raw(1)));
    assert_eq!(
        Fixed::from_raw(-1).mul(half, Rounding::Down),
        Ok(Fixed::from_raw(-1))
    );
    assert_eq!(Fixed::from_raw(-1).mul(half, Rounding::Up), Ok(Fixed::ZERO));
    assert_eq!(
        Fixed::ZERO.mul(Fixed::from_raw(-5), Rounding::Down),
        Ok(Fixed::ZERO)
    );
}

#[test]
fn overflow_and_division_by_zero_are_refused() {
    let max = Fixed::from_raw(i128::MAX);
    assert_eq!(
        max.checked_add(Fixed::from_raw(1)),
        Err(MathError::Overflow)
    );
    assert_eq!(
        Fixed::from_raw(i128::MIN).checked_sub(Fixed::from_raw(1)),
        Err(MathError::Overflow)
    );
    assert_eq!(
        max.mul(Fixed::from_raw(2 * ONE), Rounding::Down),
        Err(MathError::Overflow)
    );
    assert_eq!(
        Fixed::ONE.div(Fixed::ZERO, Rounding::Up),
        Err(MathError::DivisionByZero)
    );
    assert_eq!(Fixed::from_units(i128::MAX / 10), Err(MathError::Overflow));
    assert_eq!(Fixed::from_units(-3), Ok(Fixed::from_raw(-3 * ONE)));
}

#[test]
fn the_most_negative_value_survives_a_round_trip() {
    let min = Fixed::from_raw(i128::MIN);
    assert_eq!(min.mul(Fixed::ONE, Rounding::Down), Ok(min));
    assert_eq!(
        min.mul(Fixed::from_raw(-ONE), Rounding::Down),
        Err(MathError::Overflow)
    );
}
