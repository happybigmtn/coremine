//! The game-free boosted core: the Table Server's wrap of `craps_terminal::boosted_baccarat`,
//! built from a `&'static` [`module::Profile`] and naming no table, so that it can be moved
//! out of this slot into a shared server kit unchanged. The slot's kit-readiness test fails on
//! any table's name in these files and on any import from another game's slot.
pub mod book;
pub mod coup;
pub mod module;
pub mod outcome;
pub mod refusals;
/// The roads drawn from public outcomes.
pub mod roads;
pub mod roster;
pub mod shoe;
/// The statistics drawer over public outcomes.
pub mod statistics;
