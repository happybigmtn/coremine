//! The Mine's emission schedule, as pure functions of a currency's immutable
//! parameters: the budget of each seeded epoch, the mined lifetime, and the
//! clock-bound ceiling on cumulative mined issuance.
//!
//! The budget halves every `era_length` seeded epochs and is zero from era
//! [`LAST_ERA`] on. The Token Gate enforces the same ceiling with its own
//! implementation on purpose (a defence in depth that shares no code); the
//! `emission_schedule` test checks the two agree across every era.
use crate::{CurrencyParameters, MiningError, NativeCurrency};
use anchor_lang::prelude::*;

/// The first era whose epochs carry no budget.
pub const LAST_ERA: u64 = 76;

/// The immutable inputs of the schedule.
#[derive(Clone, Copy, Debug)]
pub struct Schedule {
    pub epoch_budget: u64,
    pub era_length: u64,
    pub work_window: u64,
    pub earliest_start: u64,
}

impl Schedule {
    /// The schedule of a created currency.
    pub fn of(currency: &NativeCurrency) -> Self {
        Schedule {
            epoch_budget: currency.epoch_budget,
            era_length: currency.era_length,
            work_window: currency.work_window,
            earliest_start: currency.earliest_start,
        }
    }

    /// The schedule of the parameters a currency is created with.
    pub fn of_parameters(parameters: &CurrencyParameters) -> Self {
        Schedule {
            epoch_budget: parameters.epoch_budget,
            era_length: parameters.era_length,
            work_window: parameters.work_window,
            earliest_start: parameters.earliest_start,
        }
    }

    /// The budget of an epoch in `era`: the first budget halved once per era.
    fn era_budget(&self, era: u64) -> Result<u64> {
        Ok(self
            .epoch_budget
            .checked_shr(u32::try_from(era).map_err(|_| MiningError::IntegerOverflow)?)
            .unwrap_or(0))
    }

    /// The budget of the epoch seeded at `place` (1 for the first seeded epoch).
    pub fn budget(&self, place: u64) -> Result<u64> {
        let era = place
            .checked_sub(1)
            .ok_or(MiningError::IntegerOverflow)?
            .checked_div(self.era_length)
            .ok_or(MiningError::InvalidConfiguration)?;
        if era < LAST_ERA {
            self.era_budget(era)
        } else {
            Ok(0)
        }
    }

    /// Everything mining can ever issue: every era's budget times its length.
    pub fn lifetime(&self) -> Result<u128> {
        let mut sum = 0u128;
        for era in 0..LAST_ERA {
            sum = sum
                .checked_add(u128::from(self.era_budget(era)?))
                .ok_or(MiningError::IntegerOverflow)?;
        }
        sum.checked_mul(u128::from(self.era_length))
            .ok_or(MiningError::IntegerOverflow.into())
    }

    /// The most mining may have issued by `time`: one budget per elapsed work
    /// window since `earliest_start`, halving by era. From era [`LAST_ERA`] on
    /// it equals the lifetime, which creation requires to fit in a u64.
    pub fn mined_ceiling(&self, time: u64) -> Result<u64> {
        if time < self.earliest_start {
            return Ok(0);
        }
        let windows = time
            .checked_sub(self.earliest_start)
            .ok_or(MiningError::IntegerOverflow)?
            .checked_div(self.work_window)
            .ok_or(MiningError::InvalidConfiguration)?;
        let eras = windows
            .checked_div(self.era_length)
            .ok_or(MiningError::InvalidConfiguration)?;
        let remainder = windows
            .checked_rem(self.era_length)
            .ok_or(MiningError::InvalidConfiguration)?;
        let mut total = 0u128;
        for era in 0..eras.min(LAST_ERA) {
            total = total
                .checked_add(
                    u128::from(self.era_budget(era)?)
                        .checked_mul(u128::from(self.era_length))
                        .ok_or(MiningError::IntegerOverflow)?,
                )
                .ok_or(MiningError::IntegerOverflow)?;
        }
        if eras < LAST_ERA {
            total = total
                .checked_add(
                    u128::from(self.era_budget(eras)?)
                        .checked_mul(u128::from(remainder))
                        .ok_or(MiningError::IntegerOverflow)?,
                )
                .ok_or(MiningError::IntegerOverflow)?;
        }
        u64::try_from(total).map_err(|_| MiningError::SupplyExceeded.into())
    }
}
