//! Blackjack's slot (ADR 0001): this directory is the game's own. The table is table-drawn
//! (ADR 0002): a shoe of table chance, its hands dealt through the table seat, and the round
//! waits for the player's decisions (seam S4).
pub mod book;
pub mod cadence;
pub mod favourite;
mod module;
pub mod offers;
pub mod roster;
pub mod shoe;
pub mod stage;
pub mod statistics;

use crate::game::{GameRegistry, TableListing};
use craps_terminal::economy::quote::types::GameId;
use std::rc::Rc;

pub use module::{Blackjack, Lineage};

/// The working title (ADR 0008).
pub const NAME: &str = "Blackjack";

/// Lists Blackjack, open where the backend offers a table seat. The registry is one
/// identity's, so the identity's table at this game lives in the factory for the server's
/// life (see [`Lineage`]).
pub fn register(registry: &mut GameRegistry) {
    let lineage: Lineage = Rc::default();
    registry.register(
        TableListing::open(
            GameId::Blackjack,
            NAME,
            "Five hands against the dealer's hole card, from an eight-deck shoe",
        )
        // CR-S6-1: a few examples an agent can `place` and `quote`. Main spots only: a side
        // target is quoted only beside its spot's Main (CR-BJ6 §2), so it is no first example.
        .with_targets(&["hand-1.main", "hand-3.main", "hand-5.main"])
        .table_drawn(),
        move || Box::new(Blackjack::new(Rc::clone(&lineage))),
    );
}
