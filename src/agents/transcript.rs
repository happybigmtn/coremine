use super::{
    config::RunConfig, invariants::InvariantReport, observe::FinalState, population::Identity,
};
use crate::economy::journal::events::Envelope;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// v2 selects constructor-only Testnet native qualification entropy; v1 is historical.
pub(super) const FORMAT: &str = "edge-agents-v2";

/// Every dispatched key, presentation tick or economic clock step, including no-ops.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InputRecord {
    pub ordinal: usize,
    /// None identifies scheduler clock/housekeeping; Some identifies a real session.
    pub identity: Option<usize>,
    pub time: i64,
    pub key: Option<String>,
    pub elapsed_ms: u64,
    pub events: Vec<Envelope>,
    pub screen_digest: Option<String>,
    /// Public warning/refusal text retained alongside its screen digest.
    pub notices: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub format: String,
    pub config: RunConfig,
    pub identities: Vec<Identity>,
    pub seed_domains: BTreeMap<String, String>,
    pub transcript: Vec<InputRecord>,
    pub economy: Vec<Envelope>,
    pub final_state: FinalState,
    pub invariants: InvariantReport,
    pub coverage: BTreeMap<String, u64>,
    pub limitations: Vec<String>,
}
