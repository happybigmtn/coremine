//! Newtypes for money, EDGE and identities (ECONOMY §2 "Units").
//!
//! The client keeps COREMINE in hundredths (`i64`, 100 per COREMINE) and EDGE at the same
//! atomic scale. Balances never use floating point. The code keeps its `Cents` and `chips_*`
//! identifiers until the mechanical rename (CR-06).
use crate::economy::ratio::{Ratio, RatioError};
use serde::{Deserialize, Serialize};
use std::fmt;

mod atomic;
pub use atomic::{AtomicPerChip, AtomicUnitError};

/// The symbol of the local ledger's own currency, printed after every amount (CLIENT §2.2
/// "Money"). A devnet client prints its pinned currency's symbol, `CMDEV`, instead.
pub const LOCAL_CURRENCY_SYMBOL: &str = "CMLOC";

/// COREMINE in hundredths (the name `Cents` stays until CR-06).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Cents(pub i64);

impl Cents {
    pub const ZERO: Self = Self(0);

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }

    #[must_use]
    pub const fn ratio(self) -> Ratio {
        Ratio::integer(self.0 as i128)
    }

    /// Converts an integer-valued rational back to cents, refusing overflow.
    ///
    /// # Errors
    ///
    /// Overflow if the value does not fit in `i64`.
    pub fn from_floor(value: Ratio) -> Result<Self, RatioError> {
        i64::try_from(value.floor())
            .map(Self)
            .map_err(|_| RatioError::Overflow)
    }
}

impl fmt::Display for Cents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        write!(f, "{sign}{}.{:02}", abs / 100, abs % 100)
    }
}

/// SOL in lamports, the fee currency's atomic unit (ECONOMY §3.12 "Two currencies").
///
/// It is a separate type from [`Cents`] so that no code path can add SOL to COREMINE:
/// there is no arithmetic between the two and no conversion either way, because no
/// exchange rate exists.
///
/// ```compile_fail
/// use craps_terminal::economy::units::{Cents, Lamports};
/// let _ = Cents(1).checked_add(Lamports(1));
/// ```
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Lamports(pub i64);

impl Lamports {
    pub const ZERO: Self = Self(0);

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }
}

/// EDGE in atomic units (the CHIPS cent scale). Fractions stay in sub-atomic accumulators.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Edge(pub i64);

/// Decimal digits below the atomic unit: accumulators count 10⁻¹⁸ atomic units, the scale of
/// the reward index (ECONOMY §2 "Units").
pub const SUB_ATOMIC_DIGITS: u32 = 18;
/// Sub-atomic units per atomic unit, 10¹⁸.
pub const SUB_ATOMIC_PER_ATOMIC: u128 = 1_000_000_000_000_000_000;

/// An EDGE credit as an integer count of 10⁻¹⁸ atomic units (ECONOMY §3.1 "Entitlements").
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct SubAtomic(pub u128);

impl SubAtomic {
    pub const ZERO: Self = Self(0);

    /// Floors a non-negative exact credit (in atomic units) once, to sub-atomic units.
    /// Returns the count and the rounding loss in sub-atomic units, in `[0, 1)`.
    ///
    /// # Errors
    ///
    /// Overflow if the credit is negative or does not fit.
    pub fn floor_of(credit: Ratio) -> Result<(Self, Ratio), RatioError> {
        let (whole, loss) = credit.floor_shifted(SUB_ATOMIC_DIGITS)?;
        let whole = u128::try_from(whole).map_err(|_| RatioError::Overflow)?;
        Ok((Self(whole), loss))
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }

    /// Whole atomic units, `⌊self / 10¹⁸⌋`.
    ///
    /// # Errors
    ///
    /// Overflow if the count does not fit in `i64` atomic units.
    pub fn whole(self) -> Result<Edge, RatioError> {
        i64::try_from(self.0 / SUB_ATOMIC_PER_ATOMIC)
            .map(Edge)
            .map_err(|_| RatioError::Overflow)
    }

    /// The part below one atomic unit, `self mod 10¹⁸`.
    #[must_use]
    pub const fn remainder(self) -> Self {
        Self(self.0 % SUB_ATOMIC_PER_ATOMIC)
    }
}

/// CHIPS as an integer count of 10⁻¹⁸ cents: the holder carry and each account's
/// distribution accrual, kept exactly so that no remainder is counted twice (ECONOMY §3.2
/// "Rounding remainders").
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct SubCents(#[serde(deserialize_with = "wide::deserialize")] pub u128);

impl SubCents {
    pub const ZERO: Self = Self(0);

    /// `cents · 10¹⁸`.
    ///
    /// # Errors
    ///
    /// Overflow if `cents` is negative or the product does not fit.
    pub fn of(cents: Cents) -> Result<Self, RatioError> {
        u128::try_from(cents.0)
            .ok()
            .and_then(|cents| cents.checked_mul(SUB_ATOMIC_PER_ATOMIC))
            .map(Self)
            .ok_or(RatioError::Overflow)
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }

    pub fn checked_sub(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }

    /// Whole cents, `⌊self / 10¹⁸⌋`.
    ///
    /// # Errors
    ///
    /// Overflow if the count does not fit in `i64` cents.
    pub fn whole(self) -> Result<Cents, RatioError> {
        i64::try_from(self.0 / SUB_ATOMIC_PER_ATOMIC)
            .map(Cents)
            .map_err(|_| RatioError::Overflow)
    }
}

/// A signed amount (raw C) as a floored integer count of 10⁻¹⁸ atomic units.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct SignedSubAtomic(pub i128);

impl SignedSubAtomic {
    pub const ZERO: Self = Self(0);

    /// `⌊value · 10¹⁸⌋` for an exact amount in atomic units.
    ///
    /// # Errors
    ///
    /// Overflow if the result does not fit in `i128`.
    pub fn floor_of(value: Ratio) -> Result<Self, RatioError> {
        Ok(Self(value.floor_shifted(SUB_ATOMIC_DIGITS)?.0))
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        self.0.checked_add(other.0).map(Self)
    }
}

macro_rules! id_newtype {
    ($(#[$doc:meta])* $name:ident($inner:ty)) => {
        $(#[$doc])*
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub $inner);
    };
}

id_newtype!(
    /// A participant identity (player, agent, treasury, operator).
    AccountId(u32)
);
id_newtype!(
    /// A commitment: one accepted book.
    BookId(u64)
);
id_newtype!(
    /// A 24-hour epoch counted from 00:00 UTC (ECONOMY §3.10).
    Epoch(u32)
);
id_newtype!(
    /// A one-hour settlement window; queue tranches are keyed by it (ECONOMY §3.5).
    Tranche(u64)
);
id_newtype!(
    /// Global monotonic journal sequence, starting at 1.
    Seq(u64)
);
id_newtype!(
    /// One recap note: each deposit is its own note (ECONOMY §3.8).
    NoteId(u64)
);
id_newtype!(
    /// A Bounded Run: a committed sequence of rounds (ECONOMY §3.10).
    RunId(u64)
);
id_newtype!(
    /// A Lightning Blackjack carry multiplier: the offer a winning round earns for the next
    /// Main (ECONOMY §4 Lightning Blackjack); 1 means no carry.
    CarryMultiplier(u8)
);
/// A model value in fixed point at scale 10¹⁸ (ECONOMY §3.3 "Fixed point").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Scaled(#[serde(deserialize_with = "wide::deserialize")] pub u128);

/// Reads a `u128` written as a JSON integer. Serde buffers the fields of an internally tagged
/// enum (every event payload), and its buffer cannot hold a `u128`, so the number is read
/// as a `serde_json::Number` (exact under `arbitrary_precision`) and parsed.
pub mod wide {
    use serde::{de::Error, Deserialize, Deserializer};

    /// # Errors
    ///
    /// Fails when the value is not a non-negative integer that fits in `u128`.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u128, D::Error> {
        let number = serde_json::Number::deserialize(deserializer)?;
        number
            .as_str()
            .parse()
            .map_err(|_| D::Error::custom(format!("{number} is not a u128")))
    }
}

impl Seq {
    pub const FIRST: Self = Self(1);

    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// Underwater issuance multiplier in hundredths (`m` is posted rounded down to 0.01).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Multiplier(pub u16);

impl Multiplier {
    pub const ONE: Self = Self(100);
    /// The largest multiplier a close may post (ECONOMY §3.7).
    pub const MAX: Self = Self(125);

    /// Whether `self` lies in the postable range 1.00–1.25.
    #[must_use]
    pub fn is_postable(self) -> bool {
        (Self::ONE..=Self::MAX).contains(&self)
    }

    /// # Errors
    ///
    /// Never in practice: the denominator is the constant 100.
    pub fn ratio(self) -> Result<Ratio, RatioError> {
        Ratio::new(i128::from(self.0), 100)
    }
}

/// Bounded text identifier (event, model, draw key). Never empty, at most 128 bytes.
macro_rules! text_newtype {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// # Errors
            ///
            /// [`IdError`] for an empty, over-long or control-character identifier.
            pub fn new(text: impl Into<String>) -> Result<Self, IdError> {
                let text = text.into();
                if text.is_empty() || text.len() > 128 || text.chars().any(char::is_control) {
                    return Err(IdError(text));
                }
                Ok(Self(text))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = IdError;
            fn try_from(text: String) -> Result<Self, IdError> {
                Self::new(text)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

/// A text identifier was empty, too long or contained control characters.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("identifier {0:?} must be 1-128 bytes without control characters")]
pub struct IdError(pub String);

text_newtype!(
    /// Unique event identifier chosen by the emitter.
    EventId
);
text_newtype!(
    /// Pinned probability-model identity (ECONOMY §3.1).
    ModelId
);
text_newtype!(
    /// The draw an outcome comes from (table + round), used for joint exposure.
    DrawKey
);
