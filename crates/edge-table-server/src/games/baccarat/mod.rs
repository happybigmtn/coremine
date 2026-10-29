//! Baccarat's slot (ADR 0001): this directory is the game's own. The table is table-drawn
//! (ADR 0002): a shoe of table chance, its coups played through the table seat. BA-15's pure
//! roads engine and statistics live beside it; nothing here holds a rule, price or draw:
//! outcomes come from `craps_terminal::baccarat::rules`.
pub mod book;
pub mod coup;
mod module;
pub mod refusals;
pub mod roads;
pub mod roster;
pub mod shoe;
pub mod statistics;
pub mod submission;

use crate::game::{GameRegistry, TableListing};
use craps_terminal::economy::quote::types::GameId;

pub use module::Baccarat;

/// The working title (ADR 0008).
pub const NAME: &str = "Baccarat";

/// Lists Baccarat, open where the backend offers a table seat.
pub fn register(registry: &mut GameRegistry) {
    registry.register(
        TableListing::open(GameId::Baccarat, NAME, "A coup dealt from a shared shoe")
            .table_drawn()
            .with_targets(&["player", "banker", "tie"]),
        || Box::new(Baccarat::new()),
    );
}
