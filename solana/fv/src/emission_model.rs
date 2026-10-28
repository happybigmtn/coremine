//! Pure port of `programs/solana/src/emission.rs::Schedule` (budget, lifetime,
//! mined_ceiling) for the Bend differential. Same arithmetic, same checks; the
//! Anchor error type is replaced by `()`.
// MIRRORS emission.rs (whole file's functions; hashed by check-drift.py)
pub const LAST_ERA: u64 = 76;

#[derive(Clone, Copy, Debug)]
pub struct Schedule {
    pub epoch_budget: u64,
    pub era_length: u64,
    pub work_window: u64,
    pub earliest_start: u64,
}

type R<T> = Result<T, ()>;

impl Schedule {
    fn era_budget(&self, era: u64) -> R<u64> {
        Ok(self
            .epoch_budget
            .checked_shr(u32::try_from(era).map_err(|_| ())?)
            .unwrap_or(0))
    }

    pub fn budget(&self, place: u64) -> R<u64> {
        let era = place.checked_sub(1).ok_or(())?.checked_div(self.era_length).ok_or(())?;
        if era < LAST_ERA {
            self.era_budget(era)
        } else {
            Ok(0)
        }
    }

    pub fn lifetime(&self) -> R<u128> {
        let mut sum = 0u128;
        for era in 0..LAST_ERA {
            sum = sum.checked_add(u128::from(self.era_budget(era)?)).ok_or(())?;
        }
        sum.checked_mul(u128::from(self.era_length)).ok_or(())
    }

    pub fn mined_ceiling(&self, time: u64) -> R<u64> {
        if time < self.earliest_start {
            return Ok(0);
        }
        let windows = time.checked_sub(self.earliest_start).ok_or(())?.checked_div(self.work_window).ok_or(())?;
        let eras = windows.checked_div(self.era_length).ok_or(())?;
        let remainder = windows.checked_rem(self.era_length).ok_or(())?;
        let mut total = 0u128;
        for era in 0..eras.min(LAST_ERA) {
            total = total
                .checked_add(u128::from(self.era_budget(era)?).checked_mul(u128::from(self.era_length)).ok_or(())?)
                .ok_or(())?;
        }
        if eras < LAST_ERA {
            total = total
                .checked_add(u128::from(self.era_budget(eras)?).checked_mul(u128::from(remainder)).ok_or(())?)
                .ok_or(())?;
        }
        u64::try_from(total).map_err(|_| ())
    }
}
