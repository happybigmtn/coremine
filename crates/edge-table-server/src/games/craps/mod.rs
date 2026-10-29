//! Craps' slot (ADR 0001): this directory is the game's own. The table is table-drawn
//! (ADR 0002): its dice come from table chance and each roll is the economy's
//! `craps::economy::Seat::roll` through the table seat, with books that outlive the round
//! (ADR 0006).
//!
//! The pieces over the rule crate (`craps_terminal::craps`): the roster artifact, the
//! contract target IDs, the book model at a wallet seat, a roll reported as plain steps, the
//! game state and obligation, and the module that wires them to the core.
use crate::game::{GameRegistry, TableListing};
use craps_terminal::economy::quote::types::GameId;

pub mod book;
pub mod cadence;
pub mod contracts;
mod module;
pub mod roll;
pub mod roster;
pub mod state;

pub use module::Craps;

/// The economy's game.
pub const GAME: GameId = GameId::Craps;

/// The working title (ADR 0008).
pub const NAME: &str = "Craps";

/// Lists Craps, open where the backend offers a table seat. Its projection and Runs lines
/// are the economy's refusal ("decision or contract policy"): rolls are not independent.
pub fn register(registry: &mut GameRegistry) {
    registry.register(
        TableListing::open(
            GAME,
            NAME,
            "Dice rolls with a point; contracts that last several rolls",
        )
        .table_drawn(),
        || Box::new(Craps::new()),
    );
}
