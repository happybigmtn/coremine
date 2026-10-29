//! The per-game `validate_book` hook: a book is checked against the game's own settlement
//! rules before it is quoted and accepted, so an accepted book cannot fail settlement
//! (ECONOMY §11 "Validation before Accept"; D31, D75). Each game adapter implements
//! [`ValidateBook`]; admission enforces the A7 table maxima through it.
use crate::economy::{quote::types::QuoteRequest, units::Cents};

/// Why a book fails its game's own settlement rules. Refused as `invalid_book`.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidBook {
    #[error("leg {leg}: stake {stake} is not a multiple of the {quantum} quantum")]
    StakeQuantum {
        leg: usize,
        stake: Cents,
        quantum: Cents,
    },
    #[error("leg {leg}: stake {stake} is below the minimum {minimum}")]
    BelowMinimum {
        leg: usize,
        stake: Cents,
        minimum: Cents,
    },
    #[error("leg {leg}: stake {stake} is above the target maximum {maximum}")]
    AboveMaximum {
        leg: usize,
        stake: Cents,
        maximum: Cents,
    },
    /// A7: the book's total stake exceeds the table maximum (e.g. Mega Ball's round stake).
    #[error("book stake {stake} is above the table maximum {maximum}")]
    AboveTableMaximum { stake: Cents, maximum: Cents },
    /// Mega Ball: the card price is not in the offered price set.
    #[error("leg {leg}: price {price} is not an offered price")]
    PriceNotOffered { leg: usize, price: Cents },
    /// Any other rule of the game (card shape, boosted rules, legs that cannot coexist).
    #[error("{0}")]
    Rule(String),
}

/// A game's settlement rules applied to a whole book before quote and Accept.
pub trait ValidateBook {
    /// `Ok` exactly when the game would settle `request` without error for every outcome.
    ///
    /// # Errors
    ///
    /// Fails when the book fails one of the game's settlement rules.
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook>;
}
