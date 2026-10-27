//! Formal-verification models for the Coremine claim-gas change.
//!
//! Standalone crate (no dependencies). Each model mirrors one production
//! function; `check-drift.py` fails when the production source of a mirrored
//! function changes, so a stale model cannot silently pass. See `FV-STATUS.md`.
#![allow(clippy::needless_range_loop)]

/// The subset of `MiningError` the modelled paths can return, plus the one
/// Anchor constraint failure revoke_helper can raise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiningError {
    InvalidOperand,
    InvalidPrime,
    InvalidProof,
    AlreadyVerified,
    InvalidLength,
    IntegerOverflow,
    WrongDomain,
    ClockOutOfRange,
    HelperNotAuthorized,
    HelperExpired,
    HelperQuotaExhausted,
    HelperTermsInvalid,
    TipNotAuthorized,
    /// An Anchor account constraint (signer/address/seeds) failed.
    Constraint,
}
pub type Result<T> = core::result::Result<T, MiningError>;

/// The production `require!(cond, error)`, with the error fixed to a variant.
macro_rules! require {
    ($cond:expr, $err:expr) => {
        if !($cond) {
            return Err($err);
        }
    };
}
pub(crate) use require;

pub mod emission_model;
pub mod helper_model;
pub mod vesting;
pub mod verifier_model;

#[cfg(kani)]
mod proofs_helper;
#[cfg(kani)]
mod proofs_verifier;
#[cfg(kani)]
mod proofs_vesting;
