//! Fixed-point values at scale 10¹⁸ and whole atomic amounts.

use crate::error::MathError;
use crate::wide::{mul_div_ceil, mul_div_floor};

/// The fixed-point scale: one unit is `SCALE` raw.
pub const SCALE: u128 = 1_000_000_000_000_000_000;

/// The direction a result that cannot be exact is rounded in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// Toward −∞.
    Down,
    /// Toward +∞.
    Up,
}

/// A signed fixed-point number at scale 10¹⁸ (per atomic unit, or per unit when
/// dimensionless).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Fixed(i128);

/// A whole number of atomic units (cents locally, 10⁻⁶ CHIP on chain).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Atomic(pub i128);

impl Fixed {
    /// Zero.
    pub const ZERO: Self = Self(0);
    /// One unit (10¹⁸ raw).
    pub const ONE: Self = Self(1_000_000_000_000_000_000);

    /// The value whose raw integer is `raw`.
    #[must_use]
    pub const fn from_raw(raw: i128) -> Self {
        Self(raw)
    }

    /// The raw integer at scale 10¹⁸.
    #[must_use]
    pub const fn raw(self) -> i128 {
        self.0
    }

    /// The whole number `units`, exactly.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] if `units·10¹⁸` does not fit in `i128`.
    pub fn from_units(units: i128) -> Result<Self, MathError> {
        units
            .checked_mul(Self::ONE.0)
            .map(Self)
            .ok_or(MathError::Overflow)
    }

    /// `self + rhs`.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] on overflow.
    pub fn checked_add(self, rhs: Self) -> Result<Self, MathError> {
        self.0
            .checked_add(rhs.0)
            .map(Self)
            .ok_or(MathError::Overflow)
    }

    /// `self − rhs`.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] on overflow.
    pub fn checked_sub(self, rhs: Self) -> Result<Self, MathError> {
        self.0
            .checked_sub(rhs.0)
            .map(Self)
            .ok_or(MathError::Overflow)
    }

    /// `self·rhs`, rounded in `rounding`'s direction.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] if the product does not fit.
    pub fn mul(self, rhs: Self, rounding: Rounding) -> Result<Self, MathError> {
        signed_mul_div(self.0, rhs.0, Self::ONE.0, rounding).map(Self)
    }

    /// `self / rhs`, rounded in `rounding`'s direction.
    ///
    /// # Errors
    ///
    /// [`MathError::DivisionByZero`] if `rhs` is zero; [`MathError::Overflow`] if the
    /// quotient does not fit.
    pub fn div(self, rhs: Self, rounding: Rounding) -> Result<Self, MathError> {
        signed_mul_div(self.0, Self::ONE.0, rhs.0, rounding).map(Self)
    }
}

/// `a·b / d` over signed operands, rounded toward −∞ (`Down`) or +∞ (`Up`).
pub(crate) fn signed_mul_div(
    a: i128,
    b: i128,
    d: i128,
    rounding: Rounding,
) -> Result<i128, MathError> {
    let negative = (a < 0) ^ (b < 0) ^ (d < 0) && a != 0 && b != 0;
    let magnitude_rounding = match (negative, rounding) {
        (false, Rounding::Down) | (true, Rounding::Up) => Rounding::Down,
        (false, Rounding::Up) | (true, Rounding::Down) => Rounding::Up,
    };
    let (a, b, d) = (a.unsigned_abs(), b.unsigned_abs(), d.unsigned_abs());
    let magnitude = match magnitude_rounding {
        Rounding::Down => mul_div_floor(a, b, d)?,
        Rounding::Up => mul_div_ceil(a, b, d)?,
    };
    signed_from_magnitude(magnitude, negative)
}

/// `±magnitude` as an `i128`.
pub(crate) fn signed_from_magnitude(magnitude: u128, negative: bool) -> Result<i128, MathError> {
    if negative {
        0_i128
            .checked_sub_unsigned(magnitude)
            .ok_or(MathError::Overflow)
    } else {
        i128::try_from(magnitude).map_err(|_| MathError::Overflow)
    }
}

/// A power `dⁿ` kept as a running product rounded down at every step (ECONOMY §3.3), so it
/// never exceeds the true power and is replayed bit for bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunningPower {
    base: Fixed,
    value: Fixed,
    exponent: u64,
}

impl RunningPower {
    /// `base⁰ = 1`.
    #[must_use]
    pub const fn new(base: Fixed) -> Self {
        Self {
            base,
            value: Fixed::ONE,
            exponent: 0,
        }
    }

    /// The current power, `⌊…⌊⌊base⌋·base⌋…⌋` after `exponent` steps.
    #[must_use]
    pub const fn value(self) -> Fixed {
        self.value
    }

    /// The number of factors multiplied in so far.
    #[must_use]
    pub const fn exponent(self) -> u64 {
        self.exponent
    }

    /// Multiplies one more factor in, rounding down.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] if the product or the exponent overflows.
    pub fn advance(&mut self) -> Result<(), MathError> {
        self.value = self.value.mul(self.base, Rounding::Down)?;
        self.exponent = self.exponent.checked_add(1).ok_or(MathError::Overflow)?;
        Ok(())
    }
}
