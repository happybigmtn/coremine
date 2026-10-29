//! Ball draw's slot (ADR 0001): this directory is the game's own. The table is table-drawn
//! (ADR 0002): the cards a player buys are generated from table chance and drawn by the
//! economy's native round through the table seat.
pub mod admission;
pub mod book;
pub mod commands;
pub mod favourites;
mod listing;
mod module;
// MB-12: Gilt Ball's words for the projection's answers, and the one-card alternative.
pub mod projection;
pub mod roster;
// MB-11: the statistics drawer's figures and the favourite's placement (hooks only; the module
// serves them under CR-MB8, `module.rs` and `commands.rs` wiring).
pub mod statistics;

use crate::game::{Availability, GameRegistry, TableListing};
use craps_terminal::economy::quote::types::GameId;

pub use module::BallDraw;

/// The working title (ADR 0008).
pub const NAME: &str = "Gilt Ball";

/// Lists Ball draw, open where the backend offers a table seat.
pub fn register(registry: &mut GameRegistry) {
    let mut listing = TableListing::open(
        GameId::MegaBall,
        NAME,
        "One draw of twenty balls against the cards you buy",
    )
    .table_drawn()
    // The purchase target, for MCP discovery: the roster artifact names none (codex-8584d308).
    .with_targets(&[commands::TARGET]);
    // One card is an independent draw; several share one draw and reserve EXACT MOMENTS
    // (`run_projection`), so the projection is offered for one card.
    if listing.projection.available {
        listing.projection = Availability {
            available: true,
            reason: Some("For one card".into()),
        };
    }
    registry.register(listing, || Box::new(BallDraw::new()));
}

// MB-17: the draw facts, a pure function the module emits at commit (MB-05, CR-MB6).
mod facts;

// MB-05: the cadence and the drawn round's public steps, which the module serves (CR-MB6, MB-29).
mod cadence;
mod outcome;
