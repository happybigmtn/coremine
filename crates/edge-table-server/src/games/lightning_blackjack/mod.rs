//! Leyden Twenty-One's table-drawn slot: the Rust table, hidden offer and account carry
//! are played through the shared seat and staged decision protocol (LJ-02).
use crate::game::{GameRegistry, TableListing};
use craps_terminal::economy::quote::types::GameId;

pub mod book;
pub mod cadence;
pub mod carry;
pub mod geometry;
pub mod guide;
pub mod module;
pub mod offers;
pub mod refusals;
pub mod roster;
pub mod round;
pub mod state;
pub mod statistics;

/// Lists the table.
pub fn register(registry: &mut GameRegistry) {
    let lineage: module::Lineage = std::rc::Rc::default();
    registry.register(
        TableListing::open(
            GameId::LightningBlackjack,
            module::NAME,
            "one hand against the dealer; a win keeps its multiplier for your next hand",
        )
        .table_drawn()
        .with_targets(&[module::MAIN]),
        move || {
            Box::new(module::LeydenTable::on_lineage(std::rc::Rc::clone(
                &lineage,
            )))
        },
    );
}

#[cfg(test)]
mod fixture_tests;
#[cfg(test)]
mod recorded_tests;
