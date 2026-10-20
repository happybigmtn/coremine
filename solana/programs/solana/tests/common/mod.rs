//! Shared Mine test fixture for the integration test binaries.
//!
//! `fixture` holds the instruction builders and senders that drive the deployed
//! Gate and Mine programs through their instruction interface in LiteSVM.
//! `mine` composes them into scenarios: a currency, a seeded epoch, a verified
//! proof and an admitted claim. Each test binary declares `mod common;` and uses
//! only part of it, hence the dead-code allowance.
#![allow(dead_code, unused_imports)]
mod fixture;
mod mine;
pub use fixture::*;
pub use mine::*;
