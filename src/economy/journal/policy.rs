//! Prospective, immutable policy publication and activation (ECONOMY §3.13).
use crate::economy::{
    hash::Digest,
    journal::{
        events::PolicyActivated,
        ledger::{DomainError, LedgerState},
    },
    quote::policy::{Policy, PolicyVersion, Profile},
    units::Epoch,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Full immutable version, retained in the journal rather than just its hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPublished {
    pub policy: Policy,
    pub policy_hash: Digest,
    pub published_epoch: Epoch,
    pub effective_epoch: Epoch,
}

/// Published versions, including versions waiting for their effective boundary.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Versions(pub BTreeMap<Epoch, PolicyPublished>);

impl Versions {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl LedgerState {
    /// Validate a prospective version before the owner writes it.
    ///
    /// # Errors
    /// Refuses denomination changes, short notice, reused names/epochs and unsupported parameters.
    pub fn check_publication(&self, e: &PolicyPublished) -> Result<(), DomainError> {
        self.check_unit(e.policy.atomic_per_chip.get())?;
        let earliest = self
            .clock
            .open_epoch
            .0
            .checked_add(30)
            .ok_or(DomainError::Overflow)?;
        if self.genesis.profile == Profile::Mainnet {
            return Err(DomainError::Policy("mainnet policy is immutable"));
        }
        if e.published_epoch != self.clock.open_epoch || e.effective_epoch.0 < earliest {
            return Err(DomainError::Policy(
                "a version requires thirty epochs notice",
            ));
        }
        self.check_version_identity(e)?;
        let mut supported = self
            .genesis_version()
            .policy_at(self.genesis.profile, self.genesis.atomic_per_chip);
        supported.name.clone_from(&e.policy.name);
        if e.policy != supported {
            return Err(DomainError::Policy("unsupported policy parameters"));
        }
        Ok(())
    }

    /// The known version this ledger's genesis runs: a successor keeps its parameters and
    /// register, so an EDGE-1 instance never becomes EDGE-2 by publication, nor the reverse.
    /// A genesis of no known version is held to EDGE-1's parameters, as before EDGE-2.
    fn genesis_version(&self) -> PolicyVersion {
        let genesis = &self.genesis;
        PolicyVersion::of_hash(
            genesis.profile,
            genesis.atomic_per_chip,
            genesis.policy_hash,
        )
        .unwrap_or(PolicyVersion::Edge1)
    }

    fn check_version_identity(&self, e: &PolicyPublished) -> Result<(), DomainError> {
        let hash = e
            .policy
            .hash()
            .map_err(|_| DomainError::Policy("invalid policy encoding"))?;
        let reserved = PolicyVersion::ALL
            .into_iter()
            .any(|version| version.policy(self.genesis.profile).name == e.policy.name);
        if e.policy.name.trim().is_empty() || reserved || hash != e.policy_hash {
            return Err(DomainError::Policy("invalid policy name or hash"));
        }
        if self.versions.0.contains_key(&e.effective_epoch)
            || self
                .versions
                .0
                .values()
                .any(|old| old.policy.name == e.policy.name)
        {
            return Err(DomainError::Policy(
                "immutable policy version already published",
            ));
        }
        Ok(())
    }

    pub(crate) fn publish_policy(&mut self, e: &PolicyPublished) -> Result<(), DomainError> {
        self.check_publication(e)?;
        self.versions.0.insert(e.effective_epoch, e.clone());
        Ok(())
    }

    pub(crate) fn activate_policy(&mut self, e: &PolicyActivated) -> Result<(), DomainError> {
        if let Some(genesis) = e.genesis {
            if self.clock.genesis.is_some() {
                return Err(DomainError::Genesis("the genesis instant is already set"));
            }
            if e.effective_epoch != Epoch(0) {
                return Err(DomainError::Genesis(
                    "the genesis policy takes effect at epoch 0",
                ));
            }
            if e.policy_hash != self.genesis.policy_hash {
                return Err(DomainError::Genesis(
                    "genesis policy hash differs from deployment",
                ));
            }
            self.clock.genesis = Some(genesis);
        } else {
            self.check_activation(e)?;
        }
        self.policies.insert(e.effective_epoch, e.policy_hash);
        Ok(())
    }

    fn check_activation(&self, e: &PolicyActivated) -> Result<(), DomainError> {
        let published = self
            .versions
            .0
            .get(&e.effective_epoch)
            .ok_or(DomainError::Policy("activation has no published policy"))?;
        if e.effective_epoch != self.clock.open_epoch
            || e.policy_hash != published.policy_hash
            || self.policies.contains_key(&e.effective_epoch)
            || self.current_hour().0 != u64::from(e.effective_epoch.0) * 24
        {
            return Err(DomainError::Policy(
                "activation is not at its effective boundary",
            ));
        }
        Ok(())
    }
}
