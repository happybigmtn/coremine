//! The Table Server (ADRs 0002, 0007, 0018): one Rust process that owns sessions and serves
//! one command API to every client. Its UI-free side is the per-game book models over each
//! game's target roster, the roster artifacts the browser's hit map is checked against (the
//! first, American Roulette's, in [`american_roulette::roster`]), and the one
//! [`house_view::HouseView`] projection. Its serving side is the core
//! ([`server::TableServer`]) between two seams, the game module seam ([`game`]) and the
//! ledger-backend seam ([`backend`]); the versioned public event stream and snapshot
//! ([`protocol`]); the JSONL transcript ([`transcript`]); and MCP over Streamable HTTP
//! ([`mcp`], [`runtime`]) with a stdio proxy ([`proxy`]), the browser's WebSocket
//! ([`browser`], [`websocket`]) carrying the same tool calls ([`tools`]), the table's web
//! bundle ([`web`]), the audit journeys check exported runs with ([`audit`]), and the node's
//! projection worker with the identity's projection-CPU budget ([`projection`]), and the
//! identity's own favourites ([`favourites`]). In front of
//! the sessions stand the identities ([`identity`]), their per-identity limits
//! ([`limits`]) and the node that holds one session per writer ([`node`]).
pub mod american_roulette;
pub mod audit;
pub mod backend;
pub mod browser;
pub mod cards;
pub mod care;
pub mod decide;
pub mod favourites;
pub mod game;
pub mod games;
pub mod hooks;
pub mod house_view;
pub mod http;
pub mod identity;
pub mod limits;
pub mod mcp;
pub mod miner;
pub mod node;
pub mod price;
pub mod projection;
pub mod protocol;
pub mod proxy;
pub mod run;
pub mod runtime;
pub mod seat;
pub mod server;
pub mod tools;
pub mod tournament;
pub mod transcript;
pub mod web;
pub mod websocket;

/// Lowercase hex of `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}
