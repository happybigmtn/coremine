//! Deterministic fixed-point model arithmetic for the EDGE-1 economy.
//!
//! The buffer, the Lundberg certificate and the boost set balances, so ECONOMY §3.3 and
//! §3.4 require them to be computed in integers with directed rounding, identically in the
//! terminal and in the onchain program. This crate is that arithmetic: `no_std`, no
//! dependencies, no floating point.
//!
//! Every [`Fixed`] value is an `i128` at scale 10¹⁸, per atomic unit (a rate, a mean, a
//! variance) or per unit for dimensionless numbers. Amounts of money are whole atomic
//! units, [`Atomic`].
//!
//! Error bounds, all in units of 10⁻¹⁸ (one raw unit):
//!
//! - [`exp`]: `down ≤ eˣ ≤ up` and `up − down ≤ 2 + up / 10³⁰`.
//! - [`ln`]: `down ≤ ln x ≤ up` and `up − down ≤ 2`.
//! - [`Law::cumulant_up`]: `K ≤ up ≤ K + 2 + ⌈(n + 2)·10¹⁸ / S⌉`, where `n` is the number of
//!   outcomes and `S = 10¹⁸·Σ pᵢ·exp(aᵢ − max a)` with `aᵢ = −r·gᵢ` (so `S ≥ 10¹⁸·p` for the
//!   probability `p` of the positive-weight outcome with the smallest net gain, when r > 0).
//! - [`RootGrid::rate`] and [`RootGrid::interpolate_root`] are exact floors of their inputs.
//! - [`unit_value_up`]: `Û₅ ≤ Û₅⁺ ≤ Û₅ + 10⁻⁹` (the boost's farmer cap, ECONOMY §3.7).
#![no_std]

mod admission;
mod boost;
mod constants;
mod error;
mod fixed;
mod law;
mod root;
mod transcendental;
mod variance;
mod wide;

pub use admission::{a5_admits, certificate_rate};
pub use boost::{posted_multiplier, pro_rata, unit_value_up, UnitValue, UnitValueInputs, RHO};
pub use constants::{A5_C, D_168, D_2160, D_720, L, LN_365_OVER_PSI_C};
pub use error::MathError;
pub use fixed::{Atomic, Fixed, Rounding, RunningPower, SCALE};
pub use law::{aggregate_by_net, Law, Outcome, TwoPointBound};
pub use root::{RootGrid, GRID_POINTS};
pub use transcendental::{exp, ln};
pub use variance::WideVariance;
pub use wide::{mul_div_ceil, mul_div_floor};
