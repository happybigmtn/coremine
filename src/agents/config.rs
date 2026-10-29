use super::AgentError;
use serde::{Deserialize, Serialize};

/// Independent predeclared seed families; holdout is never an alias for development.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeedFamily {
    Dev,
    Holdout,
}

/// Public demand parameters. Neither output paths nor wall time enter a run's identity.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RunConfig {
    pub agents: u16,
    pub hours: u16,
    pub root_seed: u64,
    pub seed_family: SeedFamily,
    pub genesis: i64,
}
impl Default for RunConfig {
    fn default() -> Self {
        Self {
            agents: 100,
            hours: 48,
            root_seed: 1,
            seed_family: SeedFamily::Dev,
            genesis: 1_792_108_800,
        }
    }
}
impl RunConfig {
    pub(super) fn validate(&self) -> Result<(), AgentError> {
        if self.agents == 0 || self.agents > 1000 {
            return Err(AgentError::Config("--agents must be 1..=1000".into()));
        }
        if self.hours == 0 || self.hours > 2160 {
            return Err(AgentError::Config("--hours must be 1..=2160".into()));
        }
        if self
            .genesis
            .checked_add(i64::from(self.hours) * 3600)
            .is_none()
        {
            return Err(AgentError::Config("clock overflow".into()));
        }
        Ok(())
    }
}
