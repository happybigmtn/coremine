//! Validated denomination identity for policies and their journals.
use serde::{Deserialize, Serialize};

/// Atomic units in one CHIP, bounded so the 306,250-CHIP virtual genesis stake fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct AtomicPerChip(u64);

/// A denomination cannot represent the economy's genesis accounting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AtomicUnitError {
    #[error("atomic_per_chip must be positive")]
    Zero,
    #[error("atomic_per_chip {0} cannot represent the virtual genesis stake")]
    GenesisOverflow(u64),
}

impl AtomicPerChip {
    /// The historical local denomination.
    pub const CENTS: Self = Self(100);

    /// # Errors
    /// Refuses zero and units whose virtual genesis stake exceeds signed accounting.
    pub fn new(value: u64) -> Result<Self, AtomicUnitError> {
        if value == 0 {
            return Err(AtomicUnitError::Zero);
        }
        if value
            .checked_mul(crate::economy::register::whole(
                crate::economy::register::LARGEST_GENESIS_STAKE,
            ))
            .and_then(|stake| i64::try_from(stake).ok())
            .is_none()
        {
            return Err(AtomicUnitError::GenesisOverflow(value));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "Serde skip_serializing_if predicates receive a reference."
    )]
    pub(crate) fn is_cents(&self) -> bool {
        *self == Self::CENTS
    }
}

impl Default for AtomicPerChip {
    fn default() -> Self {
        Self::CENTS
    }
}

impl TryFrom<u64> for AtomicPerChip {
    type Error = AtomicUnitError;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<AtomicPerChip> for u64 {
    fn from(unit: AtomicPerChip) -> Self {
        unit.get()
    }
}
