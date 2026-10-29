//! Unsigned wide variance totals with exact directed multiply-divide.

use core::cmp::Ordering;

use crate::{
    wide::{divide_wide, wide_mul},
    MathError,
};

/// A nonnegative variance or variance accumulator, stored in little-endian words.
///
/// The caller defines the scale. No scale conversion or rounding is implicit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WideVariance([u64; 4]);

impl WideVariance {
    /// The additive identity.
    pub const ZERO: Self = Self([0; 4]);

    /// Preserve all 256 bits of a little-endian word representation.
    #[must_use]
    pub const fn from_words_le(words: [u64; 4]) -> Self {
        Self(words)
    }

    /// Return the exact little-endian words, without narrowing.
    #[must_use]
    pub const fn words_le(self) -> [u64; 4] {
        self.0
    }

    /// Widen a nonnegative integer without changing its scale.
    #[must_use]
    pub const fn from_u128(value: u128) -> Self {
        Self::from_halves(0, value)
    }

    /// Widen a signed variance only if it is nonnegative.
    ///
    /// # Errors
    /// Returns [`MathError::NegativeValue`] for a negative input.
    pub fn from_nonnegative_i128(value: i128) -> Result<Self, MathError> {
        u128::try_from(value)
            .map(Self::from_u128)
            .map_err(|_| MathError::NegativeValue)
    }

    /// Narrow without truncating high words.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if the value exceeds `u128::MAX`.
    pub fn try_u128(self) -> Result<u128, MathError> {
        if self.0[2] != 0 || self.0[3] != 0 {
            return Err(MathError::Overflow);
        }
        Ok(self.low_half())
    }

    /// Narrow without truncating high words.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if the value exceeds `u64::MAX`.
    pub fn try_u64(self) -> Result<u64, MathError> {
        u64::try_from(self.try_u128()?).map_err(|_| MathError::Overflow)
    }

    /// Add exactly, refusing a carry beyond the fourth word.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if the sum exceeds 256 bits.
    pub fn checked_add(self, other: Self) -> Result<Self, MathError> {
        let mut words = [0; 4];
        let mut carry = false;
        for (index, word) in words.iter_mut().enumerate() {
            let (sum, first) = self.0[index].overflowing_add(other.0[index]);
            let (sum, second) = sum.overflowing_add(u64::from(carry));
            *word = sum;
            carry = first || second;
        }
        if carry {
            Err(MathError::Overflow)
        } else {
            Ok(Self(words))
        }
    }

    /// Subtract exactly, refusing a negative result.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if `other` exceeds `self`.
    pub fn checked_sub(self, other: Self) -> Result<Self, MathError> {
        let mut words = [0; 4];
        let mut borrow = false;
        for (index, word) in words.iter_mut().enumerate() {
            let (difference, first) = self.0[index].overflowing_sub(other.0[index]);
            let (difference, second) = difference.overflowing_sub(u64::from(borrow));
            *word = difference;
            borrow = first || second;
        }
        if borrow {
            Err(MathError::Overflow)
        } else {
            Ok(Self(words))
        }
    }

    /// Multiply exactly by a nonnegative integer.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if the product exceeds 256 bits.
    pub fn checked_mul_u64(self, multiplier: u64) -> Result<Self, MathError> {
        let multiplier = u128::from(multiplier);
        let (carry, low) = wide_mul(self.low_half(), multiplier);
        let (overflow, high) = wide_mul(self.high_half(), multiplier);
        let (high, extra) = high.overflowing_add(carry);
        if overflow != 0 || extra {
            return Err(MathError::Overflow);
        }
        Ok(Self::from_halves(high, low))
    }

    /// Compute `floor(self * multiplier / divisor)` using the full 384-bit product.
    ///
    /// # Errors
    /// Returns [`MathError::DivisionByZero`] for a zero divisor, or
    /// [`MathError::Overflow`] if the quotient exceeds 256 bits.
    pub fn mul_div_u128_floor(self, multiplier: u128, divisor: u128) -> Result<Self, MathError> {
        self.div_rem(multiplier, divisor)
            .map(|(quotient, _)| quotient)
    }

    /// Compute `ceil(self * multiplier / divisor)` using the full 384-bit product.
    ///
    /// # Errors
    /// Returns [`MathError::DivisionByZero`] for a zero divisor, or
    /// [`MathError::Overflow`] if the rounded quotient exceeds 256 bits.
    pub fn mul_div_u128_ceil(self, multiplier: u128, divisor: u128) -> Result<Self, MathError> {
        let (quotient, remainder) = self.div_rem(multiplier, divisor)?;
        if remainder == 0 {
            Ok(quotient)
        } else {
            quotient.checked_add(Self::from_u128(1))
        }
    }

    fn div_rem(self, multiplier: u128, divisor: u128) -> Result<(Self, u128), MathError> {
        if divisor == 0 {
            return Err(MathError::DivisionByZero);
        }
        let (carry, low) = wide_mul(self.low_half(), multiplier);
        let (top, middle) = wide_mul(self.high_half(), multiplier);
        let (middle, carry) = middle.overflowing_add(carry);
        let top = top
            .checked_add(u128::from(carry))
            .ok_or(MathError::Overflow)?;
        if top >= divisor {
            return Err(MathError::Overflow);
        }
        // Each division has a high word smaller than the divisor. Its quotient
        // therefore fits in one u128, including a full-width divisor.
        let (high, remainder) = divide_wide(top, middle, divisor);
        let (low, remainder) = divide_wide(remainder, low, divisor);
        Ok((Self::from_halves(high, low), remainder))
    }

    const fn from_halves(high: u128, low: u128) -> Self {
        let low = low.to_le_bytes();
        let high = high.to_le_bytes();
        Self([
            u64::from_le_bytes([
                low[0], low[1], low[2], low[3], low[4], low[5], low[6], low[7],
            ]),
            u64::from_le_bytes([
                low[8], low[9], low[10], low[11], low[12], low[13], low[14], low[15],
            ]),
            u64::from_le_bytes([
                high[0], high[1], high[2], high[3], high[4], high[5], high[6], high[7],
            ]),
            u64::from_le_bytes([
                high[8], high[9], high[10], high[11], high[12], high[13], high[14], high[15],
            ]),
        ])
    }

    fn low_half(self) -> u128 {
        u128::from(self.0[0]) | (u128::from(self.0[1]) << 64)
    }

    fn high_half(self) -> u128 {
        u128::from(self.0[2]) | (u128::from(self.0[3]) << 64)
    }
}

impl Ord for WideVariance {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }
}

impl PartialOrd for WideVariance {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
