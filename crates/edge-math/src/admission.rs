//! The integer forms of the A5 Kelly rule and the A6 certificate rate (ECONOMY §3.4).

use crate::constants::{A5_C, LN_365_OVER_PSI_C};
use crate::error::MathError;
use crate::fixed::{Atomic, Fixed, SCALE};
use crate::wide::{mul_div_ceil, wide_mul};

/// The certificate rate `r = ⌈ln(365/ψ_c)·10¹⁸ / F_anc⌉` per atomic unit at scale 10¹⁸.
///
/// # Errors
///
/// [`MathError::DivisionByZero`] if `f_anc ≤ 0`.
pub fn certificate_rate(f_anc: Atomic) -> Result<Fixed, MathError> {
    if f_anc.0 <= 0 {
        return Err(MathError::DivisionByZero);
    }
    let numerator = LN_365_OVER_PSI_C.raw().unsigned_abs();
    let rate = mul_div_ceil(numerator, 1, f_anc.0.unsigned_abs())?;
    i128::try_from(rate)
        .map(Fixed::from_raw)
        .map_err(|_| MathError::Overflow)
}

/// The A5 Kelly draw rule in exact integers: admit only if `Var·10¹⁸ ≤ c·K·mean`, with
/// `variance` in atomic units squared and `mean` per atomic unit, both at scale 10¹⁸, and
/// capacity `K` in whole atomic units. A draw whose mean is ≤ 0 and whose variance is
/// positive is refused.
///
/// # Errors
///
/// [`MathError::NegativeValue`] if the variance or the capacity is negative;
/// [`MathError::Overflow`] if `c·K` does not fit in `u128`.
pub fn a5_admits(variance: Fixed, capacity: Atomic, mean: Fixed) -> Result<bool, MathError> {
    if variance.raw() < 0 || capacity.0 < 0 {
        return Err(MathError::NegativeValue);
    }
    if mean.raw() < 0 {
        return Ok(false);
    }
    let allowance = A5_C
        .raw()
        .unsigned_abs()
        .checked_mul(capacity.0.unsigned_abs())
        .ok_or(MathError::Overflow)?;
    let left = wide_mul(variance.raw().unsigned_abs(), SCALE);
    let right = wide_mul(allowance, mean.raw().unsigned_abs());
    Ok(left <= right)
}
