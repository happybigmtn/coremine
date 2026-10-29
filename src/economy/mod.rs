//! The EDGE economy (EDGE-1, `docs/ECONOMY.md`), phase 1: the local, deterministic core.
//!
//! - [`journal`]: typed, append-only, idempotent economic events with a durable applied
//!   index, checkpoints and quarantine (ECONOMY §11).
//! - [`clock`]: the injected clock and the genesis timeline of hours and epochs (§3.10).
//! - [`owner`]: the one owner of balances, its commands and the D12 boundary pipelines (§11).
//! - [`admission`]: rules A1–A8 and the Lundberg certificate, run by every commit, and the
//!   live stake limits (ECONOMY §3.4).
//! - [`register`]: each policy version's absolute amounts; EDGE-2 carries its COREMINE
//!   register in its hash (§3.13).
//! - [`quote`]: exact quotes of whole books from the embedded wager ledger and model laws
//!   (ECONOMY §3.1, §3.11).
//! - [`adapter`]: the contract every game pack follows: one shared wallet, placements as
//!   reservations, and commit, draw and settle in one call (D76).
//!
//! Everything is integer or exact-rational (`i128`) arithmetic; no balance, cost or credit
//! uses floating point, so the module ports to the onchain program (`docs/ONCHAIN.md`). The
//! shared event-log format for the Python oracle is documented in `src/economy/README.md`.
//! American Roulette, `XXXtreme` Lightning Roulette, Baccarat and Dragon Tiger are wired
//! through [`adapter`]; the other packs arrive with tickets 20–23.
pub mod account_analytics;
pub mod account_provider;
pub mod account_queue;
pub mod account_ui;
pub mod adapter;
pub mod admission;
pub mod baccarat_continuation;
pub mod boosted_continuation;
pub mod clock;
pub mod dragon_continuation;
pub mod hash;
pub mod journal;
pub mod owner;
pub mod quote;
pub mod quote_ui;
pub mod ratio;
pub mod register;
pub mod run_draw;
pub mod run_preflight;
pub mod run_pricing;
pub mod run_projection;
pub mod run_session;
pub mod run_ui;
pub mod units;
pub mod wide;

pub mod blackjack_continuation;
