//! Operator policy commands; every successful change is replayable.
use crate::economy::{
    journal::{
        events::{EconomicEvent, PolicyActivated},
        policy::PolicyPublished,
    },
    owner::{Economy, EconomyError},
    quote::{policy::Policy, QuoteService},
    units::Epoch,
};

impl Economy {
    /// Publish an immutable accepted parameter set with at least thirty epochs notice.
    ///
    /// # Errors
    /// Refuses denomination changes before processing overdue boundaries. Also refuses
    /// mainnet, unsupported parameters, duplicate versions and short notice.
    pub fn publish_policy(
        &mut self,
        policy: Policy,
        effective_epoch: Epoch,
    ) -> Result<(), EconomyError> {
        self.ensure_ready()?;
        self.state().check_unit(policy.atomic_per_chip.get())?;
        self.catch_up()?;
        let published = PolicyPublished {
            policy_hash: policy.hash()?,
            policy,
            published_epoch: self.state().clock.open_epoch,
            effective_epoch,
        };
        self.state().check_publication(&published)?;
        self.emit(EconomicEvent::PolicyPublished(published))
    }

    pub(super) fn activate_due_policy(&mut self) -> Result<(), EconomyError> {
        let epoch = self.state().clock.open_epoch;
        if let Some(version) = self.state().versions.0.get(&epoch).cloned() {
            if !self.state().policies.contains_key(&epoch) {
                self.emit(EconomicEvent::PolicyActivated(PolicyActivated {
                    policy_hash: version.policy_hash,
                    effective_epoch: epoch,
                    genesis: None,
                }))?;
            }
        }
        self.sync_policy();
        Ok(())
    }

    pub(super) fn sync_policy(&mut self) {
        let active = self.state().active_policy();
        if let Some(version) = self
            .state()
            .versions
            .0
            .values()
            .find(|v| v.policy_hash == active)
        {
            self.quotes = QuoteService::new(self.quotes.registry().clone(), version.policy.clone());
        }
    }
}
