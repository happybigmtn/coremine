//! The parameter register: every absolute amount of a policy version (ECONOMY §3.13).
//!
//! EDGE-1's register is in CHIP and is implicit in its policy bytes, which stay as they
//! were so that EDGE-1 logs and evidence keep their hash. EDGE-2 carries its register in
//! its policy, so the register's amounts are bound into EDGE-2's hash. EDGE-2 first ran
//! EDGE-1's numbers restated 1 CHIP = 1 COREMINE ([`EDGE2_PRE_RESIZE_REGISTER`], kept so
//! that those logs reopen and the devnet rehearsal keeps its label); CM-13 re-sized it for a
//! COREMINE demand forecast of 200 COREMINE of expected cost a day ([`EDGE2_REGISTER`]).
//! The ledger applies the register its instance's genesis records
//! ([`crate::economy::journal::ledger::Genesis::register`]).
//!
//! `scripts/check-economy-doc` reads these literals against ECONOMY's parameter table and
//! `scripts/tests/test_register_sizing.py` against the sizing rule
//! (`research/economics/model/experiments/cm13-coremine-register/register.py`); keep each
//! field a plain integer literal.
use crate::economy::hash::Digest;
use serde::{Deserialize, Serialize};

/// Absolute amounts in hundredths of the register's currency (the genesis stake in
/// hundredths of EDGE). Unit-free parameters are not here: they belong to the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterAmounts {
    /// K0, the donated floor (§3.6).
    pub genesis_floor: i64,
    /// The queue fund's prefund and full balance (§3.6).
    pub queue_fund: i64,
    /// The treasury prefund: 540 days of the forecast cost (§3.12).
    pub treasury_prefund: i64,
    /// The lifetime recap-note facility (§3.8).
    pub note_facility: i64,
    /// The operator standby committed at launch (§3.6).
    pub standby_commitment: i64,
    /// `K_min`, the smallest capacity (§3.4).
    pub minimum_capacity: i64,
    /// `B_min`, the smallest buffer and the genesis buffer B₀ (§3.3).
    pub minimum_buffer: i64,
    /// The forecast (and local modelled) cost per hour (§3.12, §13).
    pub forecast_cost_per_hour: i64,
    /// `S_v`, the virtual genesis stake, in hundredths of EDGE (§3.2).
    pub genesis_stake_edge: i64,
    /// The local profile's one-time opening deposit into a new account, journaled as mined.
    pub opening_deposit: i64,
}

/// EDGE-1's amounts in hundredths of a CHIP.
pub const EDGE1_REGISTER: RegisterAmounts = RegisterAmounts {
    genesis_floor: 50_000_000,
    queue_fund: 6_000_000,
    treasury_prefund: 1_944_000,
    note_facility: 10_000_000,
    standby_commitment: 2_500_000,
    minimum_capacity: 2_500_000,
    minimum_buffer: 2_500_000,
    forecast_cost_per_hour: 150,
    genesis_stake_edge: 30_625_000,
    opening_deposit: 100_000,
};

/// EDGE-2's first COREMINE register: EDGE-1's numbers, 1 CHIP = 1 COREMINE.
pub const EDGE2_PRE_RESIZE_REGISTER: RegisterAmounts = RegisterAmounts {
    genesis_floor: 50_000_000,
    queue_fund: 6_000_000,
    treasury_prefund: 1_944_000,
    note_facility: 10_000_000,
    standby_commitment: 2_500_000,
    minimum_capacity: 2_500_000,
    minimum_buffer: 2_500_000,
    forecast_cost_per_hour: 150,
    genesis_stake_edge: 30_625_000,
    opening_deposit: 100_000,
};

/// EDGE-2's amounts in hundredths of a COREMINE, sized for 200 COREMINE of C a day (CM-13):
/// EDGE-1's capital scaled by 200/304 and rounded up to a whole 100, the forecast cost to a
/// whole hundredth an hour, the prefund 540 days of it and S_v 2.76 years of the forecast.
pub const EDGE2_REGISTER: RegisterAmounts = RegisterAmounts {
    genesis_floor: 32_900_000,
    queue_fund: 3_950_000,
    treasury_prefund: 1_283_040,
    note_facility: 6_580_000,
    standby_commitment: 1_650_000,
    minimum_capacity: 1_650_000,
    minimum_buffer: 1_650_000,
    forecast_cost_per_hour: 99,
    genesis_stake_edge: 20_148_000,
    opening_deposit: 100_000,
};

/// The largest virtual genesis stake of any register this build runs: the bound a
/// denomination must represent (EDGE-1's).
pub(crate) const LARGEST_GENESIS_STAKE: i64 = EDGE1_REGISTER.genesis_stake_edge;

// The ledger's unsigned arithmetic and `whole` read every amount as a positive count, and
// the denomination bound must cover every register.
const _: () = assert!(
    EDGE1_REGISTER.all_positive()
        && EDGE2_PRE_RESIZE_REGISTER.all_positive()
        && EDGE2_REGISTER.all_positive(),
    "a register amount is not positive"
);
const _: () = assert!(
    EDGE2_PRE_RESIZE_REGISTER.genesis_stake_edge <= LARGEST_GENESIS_STAKE
        && EDGE2_REGISTER.genesis_stake_edge <= LARGEST_GENESIS_STAKE,
    "a register's genesis stake exceeds the denomination bound"
);

impl RegisterAmounts {
    const fn all_positive(&self) -> bool {
        self.genesis_floor > 0
            && self.queue_fund > 0
            && self.treasury_prefund > 0
            && self.note_facility > 0
            && self.standby_commitment > 0
            && self.minimum_capacity > 0
            && self.minimum_buffer > 0
            && self.forecast_cost_per_hour > 0
            && self.genesis_stake_edge > 0
            && self.opening_deposit > 0
    }

    /// EDGE-1's amounts: what a genesis that records no register runs.
    #[must_use]
    pub const fn edge1() -> Self {
        EDGE1_REGISTER
    }

    /// Whether these are EDGE-1's amounts (a genesis then omits them, so EDGE-1 and
    /// pre-resize EDGE-2 state keeps its bytes).
    #[must_use]
    pub const fn is_edge1(&self) -> bool {
        self.same_as(&EDGE1_REGISTER)
    }

    const fn same_as(&self, other: &Self) -> bool {
        self.genesis_floor == other.genesis_floor
            && self.queue_fund == other.queue_fund
            && self.treasury_prefund == other.treasury_prefund
            && self.note_facility == other.note_facility
            && self.standby_commitment == other.standby_commitment
            && self.minimum_capacity == other.minimum_capacity
            && self.minimum_buffer == other.minimum_buffer
            && self.forecast_cost_per_hour == other.forecast_cost_per_hour
            && self.genesis_stake_edge == other.genesis_stake_edge
            && self.opening_deposit == other.opening_deposit
    }
}

/// The label of EDGE-2's register before CM-13 re-sized it (spec "Policy label"; Q235): the
/// devnet rehearsal instance, whose compiled amounts are EDGE-1's, keeps it.
pub const EDGE2_PRE_RESIZE_LABEL: &str = "EDGE-2 rehearsal register (pre-resize)";
/// The label of EDGE-2's resized register (CM-13).
pub const EDGE2_LABEL: &str = "EDGE-2 register r1 (200 COREMINE/day forecast)";

/// Whole units of an amount the register states in whole units (every amount but the
/// hourly cost, which callers scale from hundredths).
#[must_use]
pub(crate) const fn whole(hundredths: i64) -> u64 {
    hundredths.unsigned_abs() / 100
}

/// A named register: its amounts and the currency they are counted in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Register {
    /// How an instance running this register is labelled.
    pub label: String,
    /// The currency the amounts count.
    pub currency: String,
    pub amounts: RegisterAmounts,
}

impl Register {
    /// EDGE-1's implicit CHIP register.
    #[must_use]
    pub fn edge1() -> Self {
        Self {
            label: "EDGE-1".into(),
            currency: "CHIP".into(),
            amounts: EDGE1_REGISTER,
        }
    }

    /// EDGE-2's first COREMINE register, EDGE-1's numbers (the devnet rehearsal's label).
    #[must_use]
    pub fn edge2_pre_resize() -> Self {
        Self {
            label: EDGE2_PRE_RESIZE_LABEL.into(),
            currency: "COREMINE".into(),
            amounts: EDGE2_PRE_RESIZE_REGISTER,
        }
    }

    /// EDGE-2's COREMINE register, re-sized by CM-13.
    #[must_use]
    pub fn edge2() -> Self {
        Self {
            label: EDGE2_LABEL.into(),
            currency: "COREMINE".into(),
            amounts: EDGE2_REGISTER,
        }
    }

    /// The register's own digest, shown beside its label as the instance identity.
    ///
    /// # Errors
    /// Fails when the register cannot be encoded.
    pub fn hash(&self) -> Result<Digest, serde_json::Error> {
        Digest::of_json(self)
    }
}
