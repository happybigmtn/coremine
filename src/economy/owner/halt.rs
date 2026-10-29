//! Rule-bound halts; settlement, withdrawals and claims remain ordinary commands.
use crate::economy::{
    journal::{
        events::{Admission, CapitalEvent, CapitalKind, EconomicEvent, FundingSource, HaltReason},
        halt::{FaultKind, FaultReported},
        ledger::DomainError,
    },
    owner::{Economy, EconomyError, OPERATOR},
    units::Tranche,
};

impl Economy {
    /// Stop new admission. Security halts expire after seventy-two hours.
    ///
    /// # Errors
    /// Refuses mainnet discretion, queued discretionary halts and an already halted economy.
    pub fn halt_admission(&mut self, reason: HaltReason) -> Result<(), EconomyError> {
        if self.state().genesis.profile == crate::economy::quote::policy::Profile::Mainnet {
            return Err(DomainError::Admission("mainnet has no discretionary halt").into());
        }
        self.catch_up()?;
        self.halt_now(reason)
    }

    pub(super) fn halt_now(&mut self, reason: HaltReason) -> Result<(), EconomyError> {
        let until = match reason {
            HaltReason::Security => Some(Tranche(
                self.state()
                    .current_hour()
                    .0
                    .checked_add(72)
                    .ok_or(DomainError::Overflow)?,
            )),
            HaltReason::StopAdmission | HaltReason::Policy => None,
        };
        let event = Admission { reason, until };
        self.state().check_halt(event)?;
        self.emit(EconomicEvent::AdmissionHalted(event))
    }

    /// Resume a voluntary halt or a security halt whose detector is clear.
    ///
    /// # Errors
    /// Refuses an economy that is running, or any still-detected fault.
    pub fn resume_admission(&mut self) -> Result<(), EconomyError> {
        self.catch_up()?;
        if self.state().winddown.active {
            return Err(DomainError::Admission("wind-down admission is permanently closed").into());
        }
        let event = self
            .state()
            .halt
            .ok_or(DomainError::Admission("admission is not halted"))?;
        if !self.state().halts.faults.is_empty() {
            return Err(DomainError::Admission("a detected fault prevents recovery").into());
        }
        self.emit(EconomicEvent::AdmissionResumed(event))
    }

    /// Pay the whole outstanding queue as a separate, last-seniority operator advance.
    ///
    /// # Errors
    /// Fails on boundary, arithmetic or journal errors; a zero queue needs no event.
    pub fn operator_queue_advance(&mut self) -> Result<(), EconomyError> {
        self.catch_up()?;
        self.pay_operator_queue()
    }

    pub(super) fn pay_operator_queue(&mut self) -> Result<(), EconomyError> {
        let amount = self.state().queue_debt()?;
        if amount.0 > 0 {
            self.emit(EconomicEvent::CapitalEvent(CapitalEvent {
                kind: CapitalKind::OperatorQueueAdvance,
                amount,
                counterparty: OPERATOR,
            }))?;
            self.harvest_as(FundingSource::Operator)?;
        }
        Ok(())
    }

    /// Record a detected fault and halt immediately (also the model monitor's seam).
    ///
    /// # Errors
    /// Empty details, boundary failures, arithmetic overflow or a rejected journal event.
    pub fn report_fault(&mut self, kind: FaultKind, detail: &str) -> Result<(), EconomyError> {
        self.catch_up()?;
        self.fault_now(kind, detail)
    }

    pub(super) fn fault_now(&mut self, kind: FaultKind, detail: &str) -> Result<(), EconomyError> {
        if detail.trim().is_empty() {
            return Err(DomainError::Admission("fault detail is empty").into());
        }
        self.emit(EconomicEvent::FaultReported(FaultReported {
            kind,
            detail: detail.into(),
            detected: true,
        }))?;
        if self.state().winddown.active {
            return Ok(());
        }
        // A running security window remains bounded; a fresh fault never extends its deadline.
        if let Some(halt) = self.state().halt {
            if halt.reason == HaltReason::Security {
                return Ok(());
            }
        }
        self.halt_now(HaltReason::Security)
    }

    /// Record that this source no longer detects its fault; recovery occurs at expiry.
    ///
    /// # Errors
    /// Boundary or journal failures.
    pub fn clear_fault(&mut self, kind: FaultKind) -> Result<(), EconomyError> {
        self.catch_up()?;
        self.emit(EconomicEvent::FaultReported(FaultReported {
            kind,
            detail: "detector clear".into(),
            detected: false,
        }))
    }

    pub(super) fn halt_boundary(&mut self) -> Result<(), EconomyError> {
        if self.state().winddown.active {
            return Ok(());
        }
        let Some(halt) = self.state().halt else {
            return Ok(());
        };
        if halt
            .until
            .is_some_and(|until| until <= self.state().current_hour())
        {
            if self.state().halts.faults.is_empty() {
                self.emit(EconomicEvent::AdmissionResumed(halt))?;
            } else {
                self.halt_now(HaltReason::Security)?;
            }
        }
        Ok(())
    }
}
