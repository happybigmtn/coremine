//! Model values the projection carries between boundaries, and the derived events built
//! from them (ECONOMY §3.3 "Genesis state", §10 band, §11; D21, D81).
//!
//! The owner builds `hour_closed` and `epoch_closed` with [`LedgerState::hour_closed`] and
//! [`LedgerState::epoch_closed`]; on apply, the projection rebuilds both with the same
//! functions and refuses any field that differs, so a tampered hour end or close is
//! quarantined. Ticket 08 holds the genesis model values (B = 25,000, every average 0,
//! m = 1.00, no split); ticket 10 moves B, μ̂, `μ̂_slow`, v̂, `R_W` and B* at every hour end
//! (step 3, computed from [`ModelInputs`] when `hour_closed` is applied) and reports the full
//! band; the engine tickets 11–17 move the rest at their D12 steps by extending these
//! functions (the split with ticket 11, the boost with ticket 16).
use crate::economy::{
    journal::{
        buffer::{ModelInputs, STALL_AGE_HOURS},
        events::{EpochClosed, HourClosed, HouseBand},
        ledger::{add, DomainError, LedgerState},
    },
    register::EDGE1_REGISTER,
    units::{Cents, Scaled, Tranche},
    wide::{ModelMoney, Variance},
};
use serde::{Deserialize, Serialize};

/// EDGE-1's genesis buffer B₀ = 25,000 CHIP (ECONOMY §3.3); a ledger starts at its own
/// register's `B_min`.
pub const GENESIS_BUFFER: ModelMoney =
    ModelMoney::from_u128(EDGE1_REGISTER.minimum_buffer.unsigned_abs() as u128);

/// The model state of ECONOMY §3.3 and §3.4 that hour ends and closes read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelState {
    /// K0, the donated floor (the genesis floor capital).
    pub donated_floor: Cents,
    /// A, the achieved buffer.
    pub achieved: Cents,
    /// B, the buffer.
    pub buffer: ModelMoney,
    /// `F_anc`, the anchor of the certificate (A + R at the last healthy close).
    pub anchor: Cents,
    pub funded_floor: Cents,
    /// μ̂, expected C per day, at scale 10¹⁸ per cent.
    pub mu_hat: Scaled,
    /// `μ̂_slow`, the slow measure of expected C per day that capacity and the boost read.
    pub mu_slow: Scaled,
    /// v̂, the daily variance of the house gain of the draws, cents² at scale 10¹⁸.
    pub v_hat: Variance,
    /// `R_W`, the Lundberg root of the 720-hour window, per cent at scale 10¹⁸.
    pub root: Scaled,
    /// B*, the buffer the last hour end's risk called for.
    pub star: ModelMoney,
    /// Whether the underwater test is armed.
    pub armed: bool,
}

impl Default for ModelState {
    fn default() -> Self {
        Self {
            donated_floor: Cents::ZERO,
            achieved: Cents::ZERO,
            buffer: GENESIS_BUFFER,
            anchor: Cents::ZERO,
            funded_floor: Cents::ZERO,
            mu_hat: Scaled(0),
            mu_slow: Scaled(0),
            v_hat: Variance::ZERO,
            root: Scaled(0),
            star: GENESIS_BUFFER,
            armed: true,
        }
    }
}

impl ModelState {
    /// The genesis floor K0 sets A = `F_anc` = funded floor = K0 (D21): genesis is a healthy
    /// close.
    pub(crate) fn fund_genesis(self, amount: Cents) -> Result<Self, DomainError> {
        Ok(Self {
            donated_floor: add(self.donated_floor, amount)?,
            achieved: add(self.achieved, amount)?,
            anchor: add(self.anchor, amount)?,
            funded_floor: add(self.funded_floor, amount)?,
            ..self
        })
    }

    /// `funded_floor := min(floor, max(funded_floor, E))`, at every hour end, close and
    /// capital event (ECONOMY §3.3, D11).
    #[must_use]
    pub fn with_funded_floor(self, floor: Cents, equity: Cents) -> Self {
        Self {
            funded_floor: floor.min(self.funded_floor.max(equity)),
            ..self
        }
    }

    /// T = max(K0, B).
    /// # Errors
    /// A negative donated floor is refused.
    pub fn target(self) -> Result<ModelMoney, DomainError> {
        Ok(ModelMoney::try_from(self.donated_floor)?.max(self.buffer))
    }

    /// The announced decrease: B* when it is below B, which B decays toward once every
    /// higher B* has left the 168-hour window (ECONOMY §3.3 "Smoothing").
    #[must_use]
    pub fn pending_decrease(self) -> Option<ModelMoney> {
        (self.star < self.buffer).then_some(self.star)
    }
}

impl LedgerState {
    /// Equity E = house cash − queue debt.
    ///
    /// # Errors
    ///
    /// Overflow if the queue debt does not fit in `i64` cents.
    pub fn equity(&self) -> Result<Cents, DomainError> {
        self.custody
            .house_cash
            .checked_sub(self.queue_debt()?)
            .ok_or(DomainError::Overflow)
    }

    /// The floor A + R.
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn floor(&self) -> Result<Cents, DomainError> {
        add(self.model.achieved, self.custody.retained)
    }

    pub(crate) fn owes_capital(&self) -> bool {
        let a = self.custody.advances;
        [a.fund, a.treasury, a.standby, a.operator_queue]
            .into_iter()
            .chain(self.notes.values().copied())
            .any(|owed| owed.0 > 0)
    }

    /// The house status band (ECONOMY §10) of the current state, as of the last closed hour.
    ///
    /// # Errors
    ///
    /// Overflow in the equity, floor or activity sums.
    pub fn band(&self) -> Result<HouseBand, DomainError> {
        let hour = self.clock.last_hour.map(|closed| closed.hour);
        self.band_at(hour, &self.model, &self.inputs)
    }

    /// The band at the end of `hour` with these model values, first match wins. Stalled: a
    /// queue whose head is at least 720 hours older than the hour, with less C accepted in
    /// the last 168 hours than half of 7/90 of the C accepted in the last 2,160.
    fn band_at(
        &self,
        hour: Option<Tranche>,
        model: &ModelState,
        inputs: &ModelInputs,
    ) -> Result<HouseBand, DomainError> {
        let queue = self.queue_state()?;
        if queue.debt.0 > 0 {
            let aged = hour
                .zip(queue.head)
                .is_some_and(|(hour, head)| hour.0.saturating_sub(head.0) >= STALL_AGE_HOURS);
            let stalled = aged && inputs.activity()?.stalled()?;
            return Ok(if stalled {
                HouseBand::Stalled
            } else {
                HouseBand::Queued
            });
        }
        let equity = self.equity()?;
        let below_half_funded = 2 * i128::from(equity.0) < i128::from(model.funded_floor.0);
        Ok(if below_half_funded {
            HouseBand::Underwater
        } else if equity < add(model.achieved, self.custody.retained)? || self.owes_capital() {
            HouseBand::Rebuilding
        } else if model.target()? > ModelMoney::try_from(model.achieved)? {
            HouseBand::BuildingBuffer
        } else {
            HouseBand::Healthy
        })
    }

    /// The model values and inputs after hour end steps 3 and 5 of `hour` (ECONOMY §3.3,
    /// §11): every hour after the last closed one is closed, the skipped ones as empty hours,
    /// and then the funded floor is updated. Steps 4–6 of the same hour end read B and T
    /// from here.
    ///
    /// # Errors
    ///
    /// Overflow or a fixed-point failure in the model arithmetic.
    pub fn model_after_hour(
        &self,
        hour: Tranche,
    ) -> Result<(ModelState, ModelInputs), DomainError> {
        let last = self.clock.last_hour.map(|closed| closed.hour);
        let (inputs, out) = self.inputs.closed(last, hour, self.model.buffer)?;
        let model = ModelState {
            buffer: out.buffer,
            mu_hat: out.mu_hat,
            mu_slow: out.mu_slow,
            v_hat: out.v_hat,
            root: out.root,
            star: out.star,
            ..self.model
        };
        let model = model.with_funded_floor(self.floor()?, self.equity()?);
        Ok((model, inputs))
    }

    /// The hour-end record of `hour` (§11 hour end step 7) as this state derives it.
    ///
    /// # Errors
    ///
    /// Overflow in the queue, band or model sums.
    pub fn hour_closed(&self, hour: Tranche) -> Result<HourClosed, DomainError> {
        let (model, inputs) = self.model_after_hour(hour)?;
        self.hour_record(hour, &model, &inputs)
    }

    pub(crate) fn hour_record(
        &self,
        hour: Tranche,
        model: &ModelState,
        inputs: &ModelInputs,
    ) -> Result<HourClosed, DomainError> {
        Ok(HourClosed {
            hour,
            queue: self.queue_state()?,
            band: self.band_at(Some(hour), model, inputs)?,
            buffer: model.buffer,
            mu_hat: model.mu_hat,
            mu_slow: model.mu_slow,
            v_hat: model.v_hat,
        })
    }

    /// The close record of the open epoch (§11 close step 8) as this state derives it: the
    /// target, and A, the floor, X, its parts, the index and the carry from close step 3
    /// ([`LedgerState::daily_split`]); the underwater test, m for the next epoch, Û₅⁺, the
    /// room and `f_e` from close step 6 ([`LedgerState::boost_close`]).
    ///
    /// # Errors
    ///
    /// Overflow in the split or the boost.
    pub fn epoch_closed(&self) -> Result<EpochClosed, DomainError> {
        let split = self.daily_split()?;
        let boost = self.boost_close(add(split.treasury_part, split.holder_part)?)?;
        Ok(EpochClosed {
            epoch: self.clock.open_epoch,
            buffer_target: self.model.target()?,
            buffer_achieved: split.achieved,
            floor: split.floor,
            distributable: split.distributable,
            treasury_part: split.treasury_part,
            holder_part: split.holder_part,
            retained: split.retained,
            index: split.index,
            carry: split.carry,
            underwater: boost.underwater,
            next_multiplier: boost.next_multiplier,
            unit_value: boost.unit_value_ratio()?,
            budget_room: boost.room_ratio()?,
            pro_rata: boost.pro_rata_ratio()?,
        })
    }
}
