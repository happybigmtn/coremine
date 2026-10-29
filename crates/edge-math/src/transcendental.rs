//! `exp` and `ln` with directed rounding.
//!
//! Both are evaluated as intervals at an internal scale of 10³⁶: the lower end rounds every
//! step down and drops the series tail, the upper end rounds every step up and adds a bound
//! on the tail. The requested end is then rounded to 10¹⁸ in its own direction, so `Down`
//! never exceeds the true value and `Up` never falls below it.

use crate::error::MathError;
use crate::fixed::{Fixed, Rounding, SCALE};
use crate::wide::{mul_div_ceil, mul_div_floor};

/// The internal working scale, 10³⁶.
const WORK: u128 = SCALE * SCALE;
/// `⌊ln 2·10³⁶⌋`; the true value lies in `[LN2_LO, LN2_LO + 1]`.
const LN2_LO: i128 = 693_147_180_559_945_309_417_232_121_458_176_568;
const LN2_HI: i128 = LN2_LO + 1;
/// Below this argument `eˣ < 10⁻¹⁸`, so the result is bracketed by `[0, 1]` raw.
const EXP_UNDERFLOW: i128 = -45 * 1_000_000_000_000_000_000;

/// `eˣ`, rounded in `rounding`'s direction.
///
/// Bound: `up − down ≤ 2 + up / 10³⁰` raw.
///
/// # Errors
///
/// [`MathError::Overflow`] if `eˣ·10¹⁸` does not fit in `i128` (`x` above about 46.58).
pub fn exp(x: Fixed, rounding: Rounding) -> Result<Fixed, MathError> {
    if x.raw() < EXP_UNDERFLOW {
        return Ok(Fixed::from_raw(match rounding {
            Rounding::Down => 0,
            Rounding::Up => 1,
        }));
    }
    let x_work = x
        .raw()
        .checked_mul(SCALE.cast_signed())
        .ok_or(MathError::Overflow)?;
    if x_work < 0 {
        return negative_exp(x_work, rounding);
    }
    let k = x_work.div_euclid(LN2_HI);
    let ln2 = match (k >= 0, rounding) {
        (true, Rounding::Down) | (false, Rounding::Up) => LN2_HI,
        (true, Rounding::Up) | (false, Rounding::Down) => LN2_LO,
    };
    let reduced = k
        .checked_mul(ln2)
        .and_then(|shift| x_work.checked_sub(shift))
        .ok_or(MathError::Overflow)?;
    let mantissa = exp_series(reduced.unsigned_abs(), rounding)?;
    scale_by_power_of_two(mantissa, k, rounding)
}

/// For x < 0, truncate |x|/ln2 rather than flooring x/ln2. Tiny negative inputs
/// then have a tiny Taylor argument, rather than one almost as large as ln2.
/// With `m=floor(|x|/LN2_HI)`, the true remainder lies between
/// |x|-m·LN2_HI and |x|-m·LN2_LO. Reciprocal reverses the interval endpoints:
/// a lower result uses the upper exponential, and conversely for an upper result.
fn negative_exp(x_work: i128, rounding: Rounding) -> Result<Fixed, MathError> {
    let magnitude = x_work.checked_neg().ok_or(MathError::Overflow)?;
    let exponent = magnitude / LN2_HI;
    let (ln2, denominator_rounding) = match rounding {
        Rounding::Down => (LN2_LO, Rounding::Up),
        Rounding::Up => (LN2_HI, Rounding::Down),
    };
    let remainder = magnitude - exponent * ln2;
    let denominator = exp_series(remainder.unsigned_abs(), denominator_rounding)?;
    let mantissa = match rounding {
        Rounding::Down => mul_div_floor(WORK, WORK, denominator)?,
        Rounding::Up => mul_div_ceil(WORK, WORK, denominator)?,
    };
    scale_by_power_of_two(mantissa, -exponent, rounding)
}

/// `ln x`, rounded in `rounding`'s direction.
///
/// Bound: `up − down ≤ 2` raw.
///
/// # Errors
///
/// [`MathError::NonPositiveLogArgument`] if `x ≤ 0`.
pub fn ln(x: Fixed, rounding: Rounding) -> Result<Fixed, MathError> {
    if x.raw() <= 0 {
        return Err(MathError::NonPositiveLogArgument);
    }
    let x = x.raw().unsigned_abs();
    if (SCALE / 2..SCALE).contains(&x) {
        return ln_below_one(x, rounding);
    }
    let k = binary_exponent(x);
    let mantissa = match (u32::try_from(k), rounding) {
        (Ok(shift), Rounding::Down) => mul_div_floor(x, SCALE, 1 << shift)?,
        (Ok(shift), Rounding::Up) => mul_div_ceil(x, SCALE, 1 << shift)?,
        (Err(_), _) => (x * SCALE) << k.unsigned_abs(),
    };
    let ln2 = match (k >= 0, rounding) {
        (true, Rounding::Down) | (false, Rounding::Up) => LN2_LO,
        (true, Rounding::Up) | (false, Rounding::Down) => LN2_HI,
    };
    let series = ln_series(mantissa, rounding)?.cast_signed();
    let total = i128::from(k) * ln2 + series;
    let scale = SCALE.cast_signed();
    Ok(Fixed::from_raw(match rounding {
        Rounding::Down => total.div_euclid(scale),
        Rounding::Up => -(-total).div_euclid(scale),
    }))
}

/// For 1/2≤x<1, ln(x)=-ln(1/x). Form the reciprocal at10^36, rather than
/// at the public10^18 scale: its error is below one working quantum. Negation
/// reverses endpoints, so an upper logarithm uses a lower reciprocal and lower
/// series. This removes the near-ln2 normalization of inputs just below one.
fn ln_below_one(x: u128, rounding: Rounding) -> Result<Fixed, MathError> {
    let (reciprocal, series_rounding) = match rounding {
        Rounding::Down => (mul_div_ceil(WORK, SCALE, x)?, Rounding::Up),
        Rounding::Up => (mul_div_floor(WORK, SCALE, x)?, Rounding::Down),
    };
    let series = ln_series(reciprocal, series_rounding)?;
    let magnitude = match rounding {
        Rounding::Down => series.div_ceil(SCALE),
        Rounding::Up => series / SCALE,
    };
    i128::try_from(magnitude)
        .map(|value| Fixed::from_raw(-value))
        .map_err(|_| MathError::Overflow)
}

/// `k` with `2ᵏ ≤ x / 10¹⁸ < 2ᵏ⁺¹`, for `1 ≤ x < 2¹²⁷`.
fn binary_exponent(x: u128) -> i32 {
    let bits = i32::try_from(x.ilog2()).unwrap_or(0);
    let candidate = bits - 59;
    let reaches_candidate = match u32::try_from(candidate) {
        Ok(shift) => x >= SCALE << shift,
        Err(_) => (x << candidate.unsigned_abs()) >= SCALE,
    };
    if reaches_candidate {
        candidate
    } else {
        candidate - 1
    }
}

/// `eʸ·10³⁶` for `0 ≤ y ≤ ln 2 + 10⁻³⁴` given at scale 10³⁶ (Taylor series).
fn exp_series(y: u128, rounding: Rounding) -> Result<u128, MathError> {
    let mut term = WORK;
    let mut sum = WORK;
    let mut n: u128 = 1;
    loop {
        let divisor = n * WORK;
        match rounding {
            Rounding::Down => {
                term = mul_div_floor(term, y, divisor)?;
                if term == 0 {
                    return Ok(sum);
                }
                sum += term;
            }
            Rounding::Up => {
                term = mul_div_ceil(term, y, divisor)?;
                sum += term;
                if term <= 1 {
                    return Ok(sum + term);
                }
            }
        }
        n += 1;
    }
}

/// `ln m·10³⁶` for `1 ≤ m ≤ 2` given at scale 10³⁶, as `2·atanh((m − 1)/(m + 1))`.
fn ln_series(m: u128, rounding: Rounding) -> Result<u128, MathError> {
    let (z, z_squared) = match rounding {
        Rounding::Down => {
            let z = mul_div_floor(m - WORK, WORK, m + WORK)?;
            (z, mul_div_floor(z, z, WORK)?)
        }
        Rounding::Up => {
            let z = mul_div_ceil(m - WORK, WORK, m + WORK)?;
            (z, mul_div_ceil(z, z, WORK)?)
        }
    };
    let mut power = z;
    let mut sum = z;
    let mut odd: u128 = 1;
    loop {
        odd += 2;
        match rounding {
            Rounding::Down => {
                power = mul_div_floor(power, z_squared, WORK)?;
                if power == 0 {
                    return Ok(2 * sum);
                }
                sum += power / odd;
            }
            Rounding::Up => {
                power = mul_div_ceil(power, z_squared, WORK)?;
                sum += power.div_ceil(odd);
                if power <= 1 {
                    return Ok(2 * (sum + power));
                }
            }
        }
    }
}

/// `mantissa·2ᵏ / 10¹⁸`, the mantissa at scale 10³⁶ and the result at 10¹⁸.
fn scale_by_power_of_two(mantissa: u128, k: i128, rounding: Rounding) -> Result<Fixed, MathError> {
    let magnitude = if let Ok(shift) = u32::try_from(k) {
        let factor = 1_u128.checked_shl(shift).ok_or(MathError::Overflow)?;
        match rounding {
            Rounding::Down => mul_div_floor(mantissa, factor, SCALE)?,
            Rounding::Up => mul_div_ceil(mantissa, factor, SCALE)?,
        }
    } else {
        let shift = u32::try_from(k.unsigned_abs()).unwrap_or(u32::MAX);
        match rounding {
            Rounding::Down => (mantissa / SCALE).checked_shr(shift).unwrap_or(0),
            Rounding::Up => shift_right_ceil(mantissa.div_ceil(SCALE), shift),
        }
    };
    i128::try_from(magnitude)
        .map(Fixed::from_raw)
        .map_err(|_| MathError::Overflow)
}

/// `⌈value / 2^shift⌉` for `value > 0`.
fn shift_right_ceil(value: u128, shift: u32) -> u128 {
    match value.checked_shr(shift) {
        Some(quotient) if quotient << shift == value => quotient,
        Some(quotient) => quotient + 1,
        None => 1,
    }
}
