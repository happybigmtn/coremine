//! Exact nonnegative model numbers, with the scale supplied explicitly by callers.
//!
//! JSON remains an unquoted decimal integer, including values above `u128::MAX`.
//! This type does not represent spendable custody or perform a scale conversion.

use core::fmt;

use edge_math::{MathError, WideVariance};
use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

/// An unsigned 256-bit model number with checked arithmetic and exact numeric JSON.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WideUnsigned(WideVariance);

macro_rules! model_number {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Clone,
            Copy,
            Debug,
            Default,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            Serialize,
            Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub WideUnsigned);

        impl $name {
            /// Zero in this model quantity's declared scale.
            pub const ZERO: Self = Self(WideUnsigned::ZERO);

            /// Widen without changing scale.
            #[must_use]
            pub const fn from_u128(value: u128) -> Self {
                Self(WideUnsigned::from_u128(value))
            }

            /// Preserve the full little-endian representation.
            #[must_use]
            pub const fn from_words_le(words: [u64; 4]) -> Self {
                Self(WideUnsigned::from_words_le(words))
            }

            /// Widen a nonnegative integer without changing scale.
            /// # Errors
            /// Negative inputs are refused.
            pub fn from_nonnegative_i128(value: i128) -> Result<Self, MathError> {
                WideUnsigned::from_nonnegative_i128(value).map(Self)
            }

            /// Checked narrowing without changing scale.
            /// # Errors
            /// Values above u128 are refused.
            pub fn try_u128(self) -> Result<u128, MathError> {
                self.0.try_u128()
            }

            /// Checked narrowing without changing scale.
            /// # Errors
            /// Values above u64 are refused.
            pub fn try_u64(self) -> Result<u64, MathError> {
                self.0.try_u64()
            }

            /// Exact addition at the same scale.
            /// # Errors
            /// Sums exceeding 256 bits are refused.
            pub fn checked_add(self, other: Self) -> Result<Self, MathError> {
                self.0.checked_add(other.0).map(Self)
            }

            /// Exact subtraction at the same scale.
            /// # Errors
            /// Negative results are refused.
            pub fn checked_sub(self, other: Self) -> Result<Self, MathError> {
                self.0.checked_sub(other.0).map(Self)
            }

            /// Exact multiplication by an integer.
            /// # Errors
            /// Products exceeding 256 bits are refused.
            pub fn checked_mul_u64(self, multiplier: u64) -> Result<Self, MathError> {
                self.0.checked_mul_u64(multiplier).map(Self)
            }

            /// Directed floor using the full 384-bit intermediate.
            /// # Errors
            /// Zero divisor or a quotient exceeding 256 bits is refused.
            pub fn mul_div_u128_floor(
                self,
                multiplier: u128,
                divisor: u128,
            ) -> Result<Self, MathError> {
                self.0.mul_div_u128_floor(multiplier, divisor).map(Self)
            }

            /// Directed ceiling using the full 384-bit intermediate.
            /// # Errors
            /// Zero divisor or a quotient exceeding 256 bits is refused.
            pub fn mul_div_u128_ceil(
                self,
                multiplier: u128,
                divisor: u128,
            ) -> Result<Self, MathError> {
                self.0.mul_div_u128_ceil(multiplier, divisor).map(Self)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(formatter)
            }
        }
    };
}

model_number!(
    ModelMoney,
    "A nonnegative model target in declared mint atomics, never custody."
);
model_number!(
    Variance,
    "Nonnegative aggregate variance in declared atomics squared at scale 10^18."
);

impl TryFrom<crate::economy::units::Cents> for ModelMoney {
    type Error = MathError;

    fn try_from(value: crate::economy::units::Cents) -> Result<Self, Self::Error> {
        Self::from_nonnegative_i128(i128::from(value.0))
    }
}

impl ModelMoney {
    /// Narrow only after the caller has bounded a model value by actual ledger money.
    /// # Errors
    /// Values above the signed custody representation are refused.
    pub fn try_cents(self) -> Result<crate::economy::units::Cents, MathError> {
        i64::try_from(self.try_u128()?)
            .map(crate::economy::units::Cents)
            .map_err(|_| MathError::Overflow)
    }
}

impl Variance {
    /// Apply the signed difference of two immutable individual draw variances.
    /// # Errors
    /// Negative aggregate or overflow is refused without mutation.
    pub fn checked_apply_delta(self, delta: i128) -> Result<Self, MathError> {
        self.0.checked_apply_delta(delta).map(Self)
    }
}

impl WideUnsigned {
    /// The additive identity at any caller-declared scale.
    pub const ZERO: Self = Self(WideVariance::ZERO);

    /// Widen an integer without changing its scale.
    #[must_use]
    pub const fn from_u128(value: u128) -> Self {
        Self(WideVariance::from_u128(value))
    }

    /// Preserve a full-width little-endian representation without changing scale.
    #[must_use]
    pub const fn from_words_le(words: [u64; 4]) -> Self {
        Self(WideVariance::from_words_le(words))
    }

    /// Return the exact representation without narrowing or changing scale.
    #[must_use]
    pub const fn words_le(self) -> [u64; 4] {
        self.0.words_le()
    }

    /// Widen a signed input only when it is nonnegative.
    ///
    /// # Errors
    /// Returns [`MathError::NegativeValue`] for negative inputs.
    pub fn from_nonnegative_i128(value: i128) -> Result<Self, MathError> {
        WideVariance::from_nonnegative_i128(value).map(Self)
    }

    /// Narrow without discarding high bits.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] above `u128::MAX`.
    pub fn try_u128(self) -> Result<u128, MathError> {
        self.0.try_u128()
    }

    /// Narrow without discarding high bits.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] above `u64::MAX`.
    pub fn try_u64(self) -> Result<u64, MathError> {
        self.0.try_u64()
    }

    /// Add exactly, with no implicit conversion between caller-declared scales.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if the sum exceeds 256 bits.
    pub fn checked_add(self, other: Self) -> Result<Self, MathError> {
        self.0.checked_add(other.0).map(Self)
    }

    /// Subtract exactly at the caller-declared scale.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if the result would be negative.
    pub fn checked_sub(self, other: Self) -> Result<Self, MathError> {
        self.0.checked_sub(other.0).map(Self)
    }

    /// Apply a signed delta exactly, including `i128::MIN`, without a negative cast.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] for a negative result or a sum exceeding 256 bits.
    pub fn checked_apply_delta(self, delta: i128) -> Result<Self, MathError> {
        let magnitude = Self::from_u128(delta.unsigned_abs());
        if delta.is_negative() {
            self.checked_sub(magnitude)
        } else {
            self.checked_add(magnitude)
        }
    }

    /// Multiply exactly by a nonnegative integer without changing scale.
    ///
    /// # Errors
    /// Returns [`MathError::Overflow`] if the product exceeds 256 bits.
    pub fn checked_mul_u64(self, multiplier: u64) -> Result<Self, MathError> {
        self.0.checked_mul_u64(multiplier).map(Self)
    }

    /// Compute the exact directed floor using the full 384-bit product.
    ///
    /// # Errors
    /// Returns [`MathError::DivisionByZero`] for zero divisor, or
    /// [`MathError::Overflow`] if the quotient exceeds 256 bits.
    pub fn mul_div_u128_floor(self, multiplier: u128, divisor: u128) -> Result<Self, MathError> {
        self.0.mul_div_u128_floor(multiplier, divisor).map(Self)
    }

    /// Compute the exact directed ceiling using the full 384-bit product.
    ///
    /// # Errors
    /// Returns [`MathError::DivisionByZero`] for zero divisor, or
    /// [`MathError::Overflow`] if the rounded quotient exceeds 256 bits.
    pub fn mul_div_u128_ceil(self, multiplier: u128, divisor: u128) -> Result<Self, MathError> {
        self.0.mul_div_u128_ceil(multiplier, divisor).map(Self)
    }

    fn parse_decimal(decimal: &str) -> Result<Self, &'static str> {
        if decimal.is_empty() {
            return Err("expected a nonnegative decimal integer");
        }
        decimal
            .bytes()
            .try_fold(Self(WideVariance::ZERO), |value, digit| {
                if !digit.is_ascii_digit() {
                    return Err("expected a nonnegative decimal integer");
                }
                value
                    .0
                    .checked_mul_u64(10)
                    .and_then(|value| {
                        value.checked_add(WideVariance::from_u128(u128::from(digit - b'0')))
                    })
                    .map(Self)
                    .map_err(|_| "integer exceeds 256 bits")
            })
    }

    fn decimal_string(self) -> Result<String, MathError> {
        let mut words = self.0.words_le();
        let mut digits = Vec::with_capacity(78);
        while words != [0; 4] {
            let mut remainder = 0;
            for word in words.iter_mut().rev() {
                // The carried remainder is below ten, so this dividend fits u128.
                let dividend = (remainder << 64) | u128::from(*word);
                *word = u64::try_from(dividend / 10).map_err(|_| MathError::Overflow)?;
                remainder = dividend % 10;
            }
            let digit = u8::try_from(remainder).map_err(|_| MathError::Overflow)?;
            digits.push(char::from(b'0' + digit));
        }
        if digits.is_empty() {
            digits.push('0');
        }
        Ok(digits.into_iter().rev().collect())
    }
}

impl fmt::Display for WideUnsigned {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.decimal_string().map_err(|_| fmt::Error)?)
    }
}

impl Serialize for WideUnsigned {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let decimal = self.decimal_string().map_err(serde::ser::Error::custom)?;
        let number: serde_json::Number = decimal.parse().map_err(serde::ser::Error::custom)?;
        number.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for WideUnsigned {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Decode the exact JSON number. Deserialization through serde_json::Value or
        // an internally tagged buffer has separate large-integer limits; raw journal
        // replay is verified independently.
        let number = serde_json::Number::deserialize(deserializer)?;
        Self::parse_decimal(number.as_str()).map_err(D::Error::custom)
    }
}
