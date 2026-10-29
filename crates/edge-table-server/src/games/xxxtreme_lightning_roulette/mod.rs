//! Stormglass Roulette's slot (ADR 0001): this directory is the game's own. Its module plays
//! a ledger-drawn spin of a single-zero wheel with strikes before every spin, over the
//! roster artifact, the public outcome and the cadence table.
use crate::game::GameRegistry;

pub mod book;
pub mod cadence;
pub mod module;
pub mod outcome;
pub mod roster;
pub mod statistics;

/// Registers Stormglass Roulette.
pub fn register(registry: &mut GameRegistry) {
    module::register(registry);
}
