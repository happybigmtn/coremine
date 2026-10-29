//! Hour ends and daily closes in the canonical order of ECONOMY §11 and D12.
//!
//! Before any command the owner closes every hour the clock has passed, oldest first, and
//! runs the daily close right after the hour end that ends an epoch, so after a pause it
//! catches up every missed boundary in order. Each pipeline is an explicit list of the D12
//! steps; a step the projection carries out when it applies the step's record is a no-op
//! here.
use crate::economy::{
    clock::Timeline,
    journal::events::{CapitalEvent, CapitalKind, CarryForfeited, EconomicEvent},
    owner::{Economy, EconomyError, OPERATOR},
    units::Tranche,
};

/// Hour end h, in order (§11; D12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HourEndStep {
    /// 1. Harvest the queue from house cash.
    Harvest,
    /// 2. The treasury pays the hour's costs; the operator pays any shortfall.
    Costs,
    /// 3. The model inputs close the hour (ticket 10).
    ModelInputs,
    /// 4. While queued: fund, treasury spare and notes lend, each followed by a harvest.
    Backstops,
    /// 5. The funded floor is updated: the projection does it when it applies
    ///    `hour_closed`, after the model inputs.
    FundedFloor,
    /// 6. At a healthy hour: refill the fund, then sweep.
    RefillAndSweep,
    /// 7. Record `hour_closed`.
    Record,
}

/// The hour-end pipeline.
pub const HOUR_END: [HourEndStep; 7] = [
    HourEndStep::Harvest,
    HourEndStep::Costs,
    HourEndStep::ModelInputs,
    HourEndStep::Backstops,
    HourEndStep::FundedFloor,
    HourEndStep::RefillAndSweep,
    HourEndStep::Record,
];

/// Daily close of epoch e, after hour end steps 1–7 (§11; D12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseStep {
    /// 1. The standby lends while queued, harvest.
    Standby,
    /// 2. Activation of epoch e − 1's units: the projection activates them when it applies
    ///    `epoch_closed`, before it records the close (ticket 09).
    Activation,
    /// 3. Lightning Blackjack carries whose life ends at this close are forfeited (ECONOMY
    ///    §14); then, with an empty queue: half rule, floor, repayment, split, R, index. The
    ///    owner journals the forfeits and the repayments; the rest is `epoch_closed`, which
    ///    the projection derives and applies.
    Split,
    /// 4. Coupons accrue and issue.
    Coupons,
    /// 5. The healthy test, then `F_anc`: the projection does it when it applies
    ///    `epoch_closed`.
    HealthyTest,
    /// 6. The underwater test, `f_e`, m and `Û₅` (ticket 16).
    Underwater,
    /// 7. The funded floor is updated: the projection does it when it applies
    ///    `epoch_closed`.
    FundedFloor,
    /// 8. Record `epoch_closed`.
    Record,
}

/// The daily-close pipeline.
pub const DAILY_CLOSE: [CloseStep; 8] = [
    CloseStep::Standby,
    CloseStep::Activation,
    CloseStep::Split,
    CloseStep::Coupons,
    CloseStep::HealthyTest,
    CloseStep::Underwater,
    CloseStep::FundedFloor,
    CloseStep::Record,
];

impl Economy {
    /// Emits every hour end and close the clock has passed; returns the current hour, the
    /// settlement window of anything the command that follows does.
    pub(super) fn catch_up(&mut self) -> Result<Tranche, EconomyError> {
        self.ensure_ready()?;
        let now = self.clock.now();
        let current = self
            .timeline
            .hour_of(now)
            .ok_or(EconomyError::ClockBeforeGenesis { now })?;
        let last = self.state().clock.last_hour.map(|closed| closed.hour);
        let next = last.map_or(self.timeline.first_hour(), |hour| Tranche(hour.0 + 1));
        if current < next {
            return Err(EconomyError::ClockRegressed {
                now,
                hour: current,
                next,
            });
        }
        self.recover_owned_books()?;
        self.recover_controls()?;
        for hour in next.0..current.0 {
            self.end_hour(Tranche(hour))?;
        }
        Ok(current)
    }

    fn recover_owned_books(&mut self) -> Result<(), EconomyError> {
        self.recover_craps()?;
        self.recover_carry_award()?;
        self.recover_settled_books()?;
        self.recover_native_draws()
    }

    fn end_hour(&mut self, hour: Tranche) -> Result<(), EconomyError> {
        for step in HOUR_END {
            self.hour_step(step, hour)?;
        }
        #[cfg(test)]
        super::parity_tests::after_hour(self, hour);
        self.begin_due_winddown()?;
        if Timeline::ends_epoch(hour) {
            self.close_epoch()?;
        }
        self.service_winddown()?;
        self.finish_winddown()?;
        self.halt_boundary()?;
        self.activate_due_policy()?;
        Ok(())
    }

    fn hour_step(&mut self, step: HourEndStep, hour: Tranche) -> Result<(), EconomyError> {
        match step {
            HourEndStep::Harvest => self.harvest()?,
            HourEndStep::Costs => self.pay_costs(hour)?,
            HourEndStep::Backstops => self.lend_backstops()?,
            HourEndStep::RefillAndSweep => {
                if !self.state().winddown.active {
                    self.refill_and_sweep(hour)?;
                }
            }
            HourEndStep::ModelInputs | HourEndStep::FundedFloor => {}
            HourEndStep::Record => {
                let closed = self.state().hour_closed(hour)?;
                self.emit(EconomicEvent::HourClosed(closed))?;
            }
        }
        Ok(())
    }

    pub(super) fn close_epoch(&mut self) -> Result<(), EconomyError> {
        for step in DAILY_CLOSE {
            match step {
                CloseStep::Standby => self.standby_lends()?,
                CloseStep::Split => {
                    self.forfeit_carries()?;
                    self.repay_lenders()?;
                }
                CloseStep::Coupons => self.issue_coupons()?,
                CloseStep::Activation
                | CloseStep::HealthyTest
                | CloseStep::Underwater
                | CloseStep::FundedFloor => {}
                CloseStep::Record => {
                    let closed = self.state().epoch_closed()?;
                    self.emit(EconomicEvent::EpochClosed(closed))?;
                }
            }
        }
        Ok(())
    }

    /// Close step 3 first forfeits every carry whose last epoch is the one closing, each as
    /// one `carry_forfeited` that releases its payable (ECONOMY §14).
    fn forfeit_carries(&mut self) -> Result<(), EconomyError> {
        let epoch = self.state().clock.open_epoch;
        let expired: Vec<CarryForfeited> = self
            .state()
            .exposure
            .carries
            .values()
            .filter(|open| open.forfeit_at <= epoch)
            .map(|open| CarryForfeited {
                book: open.book,
                account: open.account,
                payable: open.payable,
            })
            .collect();
        for forfeit in expired {
            self.emit(EconomicEvent::CarryForfeited(forfeit))?;
        }
        Ok(())
    }

    /// Close step 3's repayments, in seniority order, each as the capital event that
    /// records it; nothing while the queue is not empty (ECONOMY §3.2, D05).
    pub(super) fn repay_lenders(&mut self) -> Result<(), EconomyError> {
        for repayment in self.state().daily_split()?.repayments {
            let counterparty = if let CapitalKind::NoteRepay { note } = repayment.kind {
                self.state()
                    .recap
                    .notes
                    .get(&note)
                    .map_or(OPERATOR, |terms| terms.lender)
            } else {
                OPERATOR
            };
            self.emit(EconomicEvent::CapitalEvent(CapitalEvent {
                kind: repayment.kind,
                amount: repayment.amount,
                counterparty,
            }))?;
        }
        Ok(())
    }
}
