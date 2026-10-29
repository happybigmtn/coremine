#![warn(clippy::pedantic)]
//! Deterministic keyboard demand, not a second settlement engine or a Stage2 verdict.
mod acceptance;
mod accounting;
mod config;
mod export;
mod invariants;
mod journeys;
mod observe;
mod population;
mod replay;
mod runner;
mod seeds;
mod transcript;

pub use config::{RunConfig, SeedFamily};
pub use export::{cli, read, write};
pub use invariants::{audit, InvariantReport};
pub use observe::FinalState;
pub use population::Archetype;
pub use replay::replay;
pub use runner::run;
pub use seeds::derive_seed;
pub use transcript::{Evidence, InputRecord};

/// A run stops at its first unsupported input, invariant violation or replay divergence.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("agent configuration: {0}")]
    Config(String),
    #[error("agent I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("agent encoding: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("agent economy: {0}")]
    Economy(#[from] crate::economy::owner::EconomyError),
    #[error("agent projection: {0}")]
    Projection(#[from] crate::economy::journal::ledger::DomainError),
    #[error("agent event log: {0}")]
    Store(#[from] crate::economy::journal::store::StoreError),
    #[error("agent invariant {rule} at event {seq}: {detail}")]
    Invariant { rule: u8, seq: u64, detail: String },
    #[error("agent replay at input {input}: {detail}")]
    Diverged { input: usize, detail: String },
}
