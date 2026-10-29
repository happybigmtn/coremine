//! The hashed policy version every quote binds (ECONOMY §3.13).
use crate::economy::{hash::Digest, register::Register, units::AtomicPerChip};
use serde::{Deserialize, Serialize};

/// Which deployment's offer rules apply (ECONOMY §3.11 "Offered for value").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// Real CHIPS: wagers not offered for value are refused (A8).
    Mainnet,
    /// Valueless mined COREMINE: everything is playable; wagers not offered for value earn
    /// nothing.
    Testnet,
}

/// A policy version this build can run as an instance's genesis policy (ECONOMY §3.13).
///
/// A new instance runs the version its constructor names; an existing log keeps the version
/// its genesis activation records, so EDGE-1 logs and evidence stay valid under EDGE-1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyVersion {
    /// The CHIP economy: the model the documents call EDGE-1, with its own absolute amounts.
    Edge1,
    /// EDGE-1's rules with EDGE-1's absolute amounts restated 1 CHIP = 1 COREMINE: the
    /// register before CM-13 re-sized it. Its logs reopen under it; no new instance runs it.
    Edge2PreResize,
    /// EDGE-1's rules with the COREMINE register re-sized for a COREMINE demand forecast.
    Edge2,
}

impl PolicyVersion {
    /// The version every new COREMINE instance runs.
    pub const COREMINE: Self = Self::Edge2;
    /// Every version this build runs, oldest first.
    pub const ALL: [Self; 3] = [Self::Edge1, Self::Edge2PreResize, Self::Edge2];

    /// This version's parameters under `profile`'s offer rules.
    #[must_use]
    pub fn policy(self, profile: Profile) -> Policy {
        match self {
            Self::Edge1 => Policy::edge1(profile),
            Self::Edge2PreResize => Policy::edge2_pre_resize(profile),
            Self::Edge2 => Policy::edge2(profile),
        }
    }

    /// This version's parameters under `profile`'s offer rules at `unit` atomic units.
    #[must_use]
    pub fn policy_at(self, profile: Profile, unit: AtomicPerChip) -> Policy {
        Policy {
            atomic_per_chip: unit,
            ..self.policy(profile)
        }
    }

    /// The version whose policy under `profile` at `unit` hashes to `hash`, if any.
    #[must_use]
    pub fn of_hash(profile: Profile, unit: AtomicPerChip, hash: Digest) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|version| version.policy_at(profile, unit).hash().ok() == Some(hash))
    }
}

/// Quote-relevant parameters of a policy version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub name: String,
    pub profile: Profile,
    /// EDGE per CHIP of exact C (κ).
    pub kappa: u8,
    /// Decks in a fresh shoe, the basis of every fresh-shoe benchmark law.
    pub fresh_shoe_decks: u16,
    /// Rolls per committed window N for removable Craps bets (place, lay, hardways). EDGE-1
    /// sets N = 1: each eligible roll is its own book (ECONOMY §3.10, §13).
    pub craps_window_rolls: u8,
    /// Lightning Blackjack forfeits an unredeemed boost at the seventh daily close after
    /// its fee round (ECONOMY §14). Bound into every quote's policy hash.
    pub lightning_carry_life_epochs: u32,
    /// Immutable monetary denomination; omitted for byte-compatible legacy cent policies.
    #[serde(default, skip_serializing_if = "AtomicPerChip::is_cents")]
    pub atomic_per_chip: AtomicPerChip,
    /// The absolute amounts this version carries; omitted for EDGE-1, whose CHIP register is
    /// implicit so that its bytes and hash stay as they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<Register>,
}

impl Policy {
    /// EDGE-1 quote parameters for a profile.
    #[must_use]
    pub fn edge1(profile: Profile) -> Self {
        Self {
            name: "EDGE-1".into(),
            profile,
            kappa: 1,
            fresh_shoe_decks: 8,
            craps_window_rolls: 1,
            lightning_carry_life_epochs: crate::economy::quote::carry::CARRY_LIFE_EPOCHS,
            atomic_per_chip: AtomicPerChip::CENTS,
            register: None,
        }
    }

    /// EDGE-2 for a profile: EDGE-1's rules, carrying the resized COREMINE register.
    #[must_use]
    pub fn edge2(profile: Profile) -> Self {
        Self {
            name: "EDGE-2".into(),
            register: Some(Register::edge2()),
            ..Self::edge1(profile)
        }
    }

    /// EDGE-2 as it ran before CM-13: EDGE-1's rules carrying EDGE-1's numbers in COREMINE.
    #[must_use]
    pub fn edge2_pre_resize(profile: Profile) -> Self {
        Self {
            register: Some(Register::edge2_pre_resize()),
            ..Self::edge2(profile)
        }
    }

    /// The register whose absolute amounts this version runs.
    #[must_use]
    pub fn register(&self) -> Register {
        self.register.clone().unwrap_or_else(Register::edge1)
    }

    /// Digest bound into every quote and Accepted event.
    ///
    /// # Errors
    ///
    /// Fails when the policy cannot be encoded.
    pub fn hash(&self) -> Result<Digest, serde_json::Error> {
        Digest::of_json(self)
    }
}
