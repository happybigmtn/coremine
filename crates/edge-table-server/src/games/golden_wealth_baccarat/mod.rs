//! This table's slot: profile values over the game-free boosted mechanism.
pub mod boosted;
pub mod cadence;
pub mod profile;

use crate::game::GameRegistry;

/// Opens this table where a local table seat is available.
pub fn register(registry: &mut GameRegistry) {
    boosted::module::register(registry, &profile::PROFILE);
}
