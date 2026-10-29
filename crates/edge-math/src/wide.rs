//! 256-bit multiply-divide on `u128` operands.

use crate::error::MathError;

const HALF: u128 = 1 << 64;
const LOW_MASK: u128 = HALF - 1;

/// `⌊a·b / d⌋` with a 256-bit intermediate product.
///
/// # Errors
///
/// [`MathError::DivisionByZero`] if `d = 0`; [`MathError::Overflow`] if the quotient does
/// not fit in `u128`.
pub fn mul_div_floor(a: u128, b: u128, d: u128) -> Result<u128, MathError> {
    div_rem(a, b, d).map(|(quotient, _)| quotient)
}

/// `⌈a·b / d⌉` with a 256-bit intermediate product.
///
/// # Errors
///
/// [`MathError::DivisionByZero`] if `d = 0`; [`MathError::Overflow`] if the quotient does
/// not fit in `u128`.
pub fn mul_div_ceil(a: u128, b: u128, d: u128) -> Result<u128, MathError> {
    let (quotient, remainder) = div_rem(a, b, d)?;
    if remainder == 0 {
        Ok(quotient)
    } else {
        quotient.checked_add(1).ok_or(MathError::Overflow)
    }
}

/// `a·b` as a 256-bit pair `(high, low)`.
pub(crate) fn wide_mul(a: u128, b: u128) -> (u128, u128) {
    let (a1, a0) = (a >> 64, a & LOW_MASK);
    let (b1, b0) = (b >> 64, b & LOW_MASK);
    let low_low = a0 * b0;
    let cross_a = a1 * b0;
    let cross_b = a0 * b1;
    let middle = (low_low >> 64) + (cross_a & LOW_MASK) + (cross_b & LOW_MASK);
    let low = (middle << 64) | (low_low & LOW_MASK);
    let high = a1 * b1 + (cross_a >> 64) + (cross_b >> 64) + (middle >> 64);
    (high, low)
}

fn div_rem(a: u128, b: u128, d: u128) -> Result<(u128, u128), MathError> {
    if d == 0 {
        return Err(MathError::DivisionByZero);
    }
    let (high, low) = wide_mul(a, b);
    if high == 0 {
        return Ok((low / d, low % d));
    }
    if high >= d {
        return Err(MathError::Overflow);
    }
    Ok(divide_wide(high, low, d))
}

/// `(high·2¹²⁸ + low) / d` for `high < d`: Hacker's Delight `divlu` with 128-bit words and
/// 64-bit digits.
pub(crate) fn divide_wide(high: u128, low: u128, d: u128) -> (u128, u128) {
    let shift = d.leading_zeros();
    let divisor = d << shift;
    let (divisor_hi, divisor_lo) = (divisor >> 64, divisor & LOW_MASK);
    let numerator_hi = if shift == 0 {
        high
    } else {
        (high << shift) | (low >> (128 - shift))
    };
    let numerator_lo = low << shift;
    let (digit_1, digit_0) = (numerator_lo >> 64, numerator_lo & LOW_MASK);

    let q1 = quotient_digit(numerator_hi, digit_1, divisor_hi, divisor_lo);
    let partial = numerator_hi
        .wrapping_mul(HALF)
        .wrapping_add(digit_1)
        .wrapping_sub(q1.wrapping_mul(divisor));
    let q0 = quotient_digit(partial, digit_0, divisor_hi, divisor_lo);
    let remainder = partial
        .wrapping_mul(HALF)
        .wrapping_add(digit_0)
        .wrapping_sub(q0.wrapping_mul(divisor));
    (q1 * HALF + q0, remainder >> shift)
}

/// One 64-bit quotient digit of `(upper·2⁶⁴ + digit) / divisor`, estimated from the
/// divisor's high half and corrected at most twice.
fn quotient_digit(upper: u128, digit: u128, divisor_hi: u128, divisor_lo: u128) -> u128 {
    let mut q = upper / divisor_hi;
    let mut rhat = upper - q * divisor_hi;
    while q >= HALF || q * divisor_lo > rhat * HALF + digit {
        q -= 1;
        rhat += divisor_hi;
        if rhat >= HALF {
            break;
        }
    }
    q
}
