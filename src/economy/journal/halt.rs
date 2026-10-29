//! Bounded admission halts and durable detected faults (ECONOMY §3.13, D86).
use crate::economy::{
    journal::{
        events::{Admission, HaltReason},
        ledger::{DomainError, LedgerState},
    },
    units::Tranche,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Sources of a detected fault. Clearing one does not clear another source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultKind {
    OwnerJournal,
    Settlement,
    ModelRisk,
}

/// A fault detector's durable latest observation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultReported {
    pub kind: FaultKind,
    pub detail: String,
    pub detected: bool,
}

/// Contiguous halt duration survives security re-halts; an actual recovery resets it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HaltState {
    pub started: Option<Tranche>,
    pub faults: BTreeMap<FaultKind, String>,
}

impl HaltState {
    pub(crate) fn is_empty(&self) -> bool {
        self.started.is_none() && self.faults.is_empty()
    }
}

impl LedgerState {
    /// Validate a halt without moving any money or altering accepted rights.
    ///
    /// # Errors
    /// Refuses an existing halt, invalid security deadlines, queued discretion, or a
    /// Mainnet security halt without a live detected fault.
    pub fn check_halt(&self, e: Admission) -> Result<(), DomainError> {
        if self.halt.is_some() && !self.can_replace_halt(e.reason) {
            return Err(DomainError::Admission("admission is already halted"));
        }
        match e.reason {
            HaltReason::Security => self.check_security_deadline(e)?,
            HaltReason::StopAdmission | HaltReason::Policy => self.check_discretionary_halt(e)?,
        }
        Ok(())
    }

    fn check_security_deadline(&self, e: Admission) -> Result<(), DomainError> {
        if self.genesis.profile == crate::economy::quote::policy::Profile::Mainnet
            && self.halts.faults.is_empty()
        {
            return Err(DomainError::Admission(
                "mainnet security halt requires a detected fault",
            ));
        }
        let until = self
            .current_hour()
            .0
            .checked_add(72)
            .ok_or(DomainError::Overflow)?;
        if e.until != Some(Tranche(until)) {
            return Err(DomainError::Admission(
                "a security halt lasts seventy-two hours",
            ));
        }
        Ok(())
    }

    fn check_discretionary_halt(&self, e: Admission) -> Result<(), DomainError> {
        if self.genesis.profile == crate::economy::quote::policy::Profile::Mainnet {
            return Err(DomainError::Admission("mainnet has no discretionary halt"));
        }
        if self.queue_debt()?.0 != 0 || e.until.is_some() {
            return Err(DomainError::Admission(
                "queued debt prevents discretionary halt",
            ));
        }
        Ok(())
    }

    fn can_replace_halt(&self, reason: HaltReason) -> bool {
        if reason != HaltReason::Security || self.halts.faults.is_empty() {
            return false;
        }
        self.halt.is_some_and(|halt| {
            halt.reason != HaltReason::Security
                || halt.until.is_some_and(|until| until <= self.current_hour())
        })
    }

    pub(crate) fn governed_halt(&mut self, e: Admission) -> Result<(), DomainError> {
        self.check_halt(e)?;
        if self.halt.is_some() {
            self.halt = Some(e);
        } else {
            self.halt_admission(e)?;
        }
        let hour = self.current_hour();
        self.halts.started.get_or_insert(hour);
        Ok(())
    }

    pub(crate) fn governed_resume(&mut self, e: Admission) -> Result<(), DomainError> {
        if self.winddown.active {
            return Err(DomainError::Admission("wind-down is irreversible"));
        }
        if self.halt.is_none() {
            return Err(DomainError::Admission("admission is not halted"));
        }
        if self.halt != Some(e) {
            return Err(DomainError::Admission(
                "resume must name exact halt reason and expiry",
            ));
        }
        if !self.halts.faults.is_empty() {
            return Err(DomainError::Admission("a detected fault prevents recovery"));
        }
        self.resume_admission(e)?;
        self.halts.started = None;
        Ok(())
    }

    pub(crate) fn record_fault(&mut self, e: &FaultReported) -> Result<(), DomainError> {
        if e.detail.trim().is_empty() {
            return Err(DomainError::Admission("fault detail is empty"));
        }
        if e.detected {
            self.halts.faults.insert(e.kind, e.detail.clone());
        } else {
            self.halts.faults.remove(&e.kind);
        }
        Ok(())
    }
}
