//! Exact signed rationals over `i128` with checked arithmetic.
//!
//! Every operation that could overflow returns [`RatioError::Overflow`]; nothing is
//! approximated (ECONOMY §3.1 "Arithmetic authority"). Values are always reduced with a
//! positive denominator, so equal rationals have equal fields, equal JSON and equal hashes.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{cmp::Ordering, fmt, str::FromStr};

/// Failure of an exact rational operation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RatioError {
    #[error("exact rational arithmetic overflowed i128; the quote is refused")]
    Overflow,
    #[error("rational with a zero denominator")]
    ZeroDenominator,
    #[error("cannot parse {0:?} as an exact rational (expected `n`, `n/d` or a decimal)")]
    Parse(String),
}

/// A reduced fraction `num / den` with `den > 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ratio {
    num: i128,
    den: i128,
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    // Both inputs fit in i128, so their gcd does too unless both are i128::MIN.
    i128::try_from(a).unwrap_or(i128::MAX)
}

impl Ratio {
    pub const ZERO: Self = Self { num: 0, den: 1 };
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Builds and reduces `num / den`.
    ///
    /// # Errors
    ///
    /// [`RatioError::ZeroDenominator`] for `den = 0`; overflow normalising `i128::MIN`.
    pub fn new(num: i128, den: i128) -> Result<Self, RatioError> {
        if den == 0 {
            return Err(RatioError::ZeroDenominator);
        }
        let g = gcd(num, den).max(1);
        let (mut num, mut den) = (num / g, den / g);
        if den < 0 {
            num = num.checked_neg().ok_or(RatioError::Overflow)?;
            den = den.checked_neg().ok_or(RatioError::Overflow)?;
        }
        Ok(Self { num, den })
    }

    #[must_use]
    pub const fn integer(value: i128) -> Self {
        Self { num: value, den: 1 }
    }

    #[must_use]
    pub const fn numer(self) -> i128 {
        self.num
    }

    #[must_use]
    pub const fn denom(self) -> i128 {
        self.den
    }

    #[must_use]
    pub const fn is_positive(self) -> bool {
        self.num > 0
    }

    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.num == 0
    }

    /// `−self`.
    ///
    /// # Errors
    ///
    /// Overflow for a numerator of `i128::MIN`.
    pub fn checked_neg(self) -> Result<Self, RatioError> {
        Ok(Self {
            num: self.num.checked_neg().ok_or(RatioError::Overflow)?,
            den: self.den,
        })
    }

    /// `self + other`.
    ///
    /// # Errors
    ///
    /// Overflow if an intermediate does not fit in `i128`.
    pub fn checked_add(self, other: Self) -> Result<Self, RatioError> {
        let g = gcd(self.den, other.den);
        let left = other.den / g;
        let right = self.den / g;
        let den = self.den.checked_mul(left).ok_or(RatioError::Overflow)?;
        let a = self.num.checked_mul(left).ok_or(RatioError::Overflow)?;
        let b = other.num.checked_mul(right).ok_or(RatioError::Overflow)?;
        Self::new(a.checked_add(b).ok_or(RatioError::Overflow)?, den)
    }

    /// `self − other`.
    ///
    /// # Errors
    ///
    /// Overflow if an intermediate does not fit in `i128`.
    pub fn checked_sub(self, other: Self) -> Result<Self, RatioError> {
        self.checked_add(other.checked_neg()?)
    }

    /// `self · other`.
    ///
    /// # Errors
    ///
    /// Overflow if an intermediate does not fit in `i128`.
    pub fn checked_mul(self, other: Self) -> Result<Self, RatioError> {
        let g1 = gcd(self.num, other.den).max(1);
        let g2 = gcd(other.num, self.den).max(1);
        let num = (self.num / g1)
            .checked_mul(other.num / g2)
            .ok_or(RatioError::Overflow)?;
        let den = (self.den / g2)
            .checked_mul(other.den / g1)
            .ok_or(RatioError::Overflow)?;
        Self::new(num, den)
    }

    /// `self / other`.
    ///
    /// # Errors
    ///
    /// [`RatioError::ZeroDenominator`] for a zero divisor; overflow as for multiplication.
    pub fn checked_div(self, other: Self) -> Result<Self, RatioError> {
        if other.num == 0 {
            return Err(RatioError::ZeroDenominator);
        }
        self.checked_mul(Self::new(other.den, other.num)?)
    }

    /// `self^exp` by repeated checked multiplication.
    ///
    /// # Errors
    ///
    /// Overflow if a power does not fit in `i128`.
    pub fn checked_pow(self, exp: u32) -> Result<Self, RatioError> {
        let mut out = Self::ONE;
        for _ in 0..exp {
            out = out.checked_mul(self)?;
        }
        Ok(out)
    }

    /// Largest integer not above the value.
    #[must_use]
    pub const fn floor(self) -> i128 {
        self.num.div_euclid(self.den)
    }

    /// `⌊self · 10^digits⌋` and the remainder `self · 10^digits − ⌊…⌋`, in `[0, 1)`.
    ///
    /// Long division, one decimal digit at a time, so the only intermediate is `10 · r` with
    /// `r < den`: the shift never overflows for any denominator below `i128::MAX / 10`.
    ///
    /// # Errors
    ///
    /// Overflow if the floored value does not fit in `i128`.
    pub fn floor_shifted(self, digits: u32) -> Result<(i128, Self), RatioError> {
        let mut whole = self.num.div_euclid(self.den);
        let mut rest = self.num.rem_euclid(self.den);
        for _ in 0..digits {
            rest = rest.checked_mul(10).ok_or(RatioError::Overflow)?;
            let digit = rest / self.den;
            rest %= self.den;
            whole = whole
                .checked_mul(10)
                .and_then(|w| w.checked_add(digit))
                .ok_or(RatioError::Overflow)?;
        }
        Ok((whole, Self::new(rest, self.den)?))
    }

    /// Parses `n`, `n/d`, or a finite decimal such as `-0.2`.
    fn parse_decimal(text: &str) -> Result<Self, RatioError> {
        let fail = || RatioError::Parse(text.to_owned());
        let (negative, body) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, fraction) = body.split_once('.').ok_or_else(fail)?;
        let digits = format!("{whole}{fraction}");
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(fail());
        }
        let num: i128 = digits.parse().map_err(|_| fail())?;
        let exp = u32::try_from(fraction.len()).map_err(|_| fail())?;
        let den = 10_i128.checked_pow(exp).ok_or(RatioError::Overflow)?;
        Self::new(if negative { -num } else { num }, den)
    }
}

impl Default for Ratio {
    fn default() -> Self {
        Self::ZERO
    }
}

impl FromStr for Ratio {
    type Err = RatioError;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let fail = || RatioError::Parse(text.to_owned());
        if let Some((num, den)) = text.split_once('/') {
            let num: i128 = num.trim().parse().map_err(|_| fail())?;
            let den: i128 = den.trim().parse().map_err(|_| fail())?;
            return Self::new(num, den);
        }
        if text.contains('.') {
            return Self::parse_decimal(text.trim());
        }
        text.trim().parse().map(Self::integer).map_err(|_| fail())
    }
}

impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

/// Compares `a/b` with `c/d` (b, d > 0) by continued fractions, so it never overflows.
fn compare(a: i128, b: i128, c: i128, d: i128) -> Ordering {
    let (q1, q2) = (a.div_euclid(b), c.div_euclid(d));
    if q1 != q2 {
        return q1.cmp(&q2);
    }
    let (r1, r2) = (a.rem_euclid(b), c.rem_euclid(d));
    match (r1 == 0, r2 == 0) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => compare(d, r2, b, r1),
    }
}

impl Ord for Ratio {
    fn cmp(&self, other: &Self) -> Ordering {
        compare(self.num, self.den, other.num, other.den)
    }
}

impl PartialOrd for Ratio {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Serialize for Ratio {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Ratio {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}
