//! Dragon Tiger's slot (ADR 0001): this directory is the game's own, split by concern so
//! parallel tickets touch one wiring line each (grill Q200): [`book`] (commands and
//! refusals over the rule crate's `Table`), [`roster`] (the roster artifact), [`roads`] and
//! [`statistics`], [`disclose`] (the compose disclosures), and [`module`], which only wires them to the server.
pub mod book;
pub mod disclose;
pub mod module;
pub mod outcome;
pub mod roads;
pub mod roster;
pub mod round;
pub mod statistics;

pub use module::register;
