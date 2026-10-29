//! Exact quote service (ECONOMY §3.1, §3.11; issue 02).
//!
//! `QuoteService::quote` prices a whole book under one model ID: exact rational C in cents
//! from the game's integer settlement (each leg's gross floored to cents), all-in and
//! stake-only rates, max profit, the draw law and its moments where the joint law is
//! modelled, the pinned model ID and law hash, the policy hash, the information state and the
//! book's eligibility. Legs are summed as a signed total; no leg is clamped.
//! `QuoteService::confirm` refuses a stale quote: any change of model, weight, policy or
//! information state changes the quote ID. `QuoteService::verify` re-quotes a sealed quote
//! from its own terms, so a forged or tampered quote is refused without its request.
mod book;
mod boosted;
pub mod carry;
pub mod craps;
mod games;
mod law;
mod legs;
pub mod policy;
pub mod registry;
mod roulette;
pub mod shoe;
pub mod types;
pub mod validate;

use crate::economy::{
    hash::Digest,
    quote::{
        legs::Context,
        policy::Policy,
        registry::{Registry, RegistryError},
        types::{GameId, Quote, QuoteRequest, Target},
        validate::{InvalidBook, ValidateBook},
    },
    ratio::RatioError,
    units::{Cents, IdError},
};

/// A book could not be quoted; the book is refused.
#[derive(Debug, thiserror::Error)]
pub enum QuoteError {
    #[error("a book needs at least one leg")]
    EmptyBook,
    #[error("stake {0} cents is not positive")]
    InvalidStake(Cents),
    #[error("{game} {family} {target:?} is not an enabled wager")]
    UnknownWager {
        game: GameId,
        family: String,
        target: Target,
    },
    #[error("{game} {family} is not offered in this table mode")]
    UnavailableInState { game: GameId, family: String },
    #[error("{game} quotes need a {expected} table state")]
    WrongTableState {
        game: GameId,
        expected: &'static str,
    },
    #[error("law row {0:?} is missing from the registry")]
    MissingLaw(String),
    #[error("legs of one book resolve on different draws")]
    MixedDraws,
    #[error(
        "legs of one book have different horizons, or a resolved-life contract shares its book"
    )]
    MixedHorizons,
    #[error("the book fails the game's settlement rules: {0}")]
    InvalidBook(#[from] InvalidBook),
    #[error("exact i128 arithmetic overflowed; the quote and its book are refused")]
    Overflow,
    #[error("exact arithmetic failed: {0}")]
    Arithmetic(RatioError),
    #[error("invalid identifier: {0}")]
    Id(#[from] IdError),
    #[error("quote terms could not be encoded: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error(
        "stale quote {quoted}: the current terms hash to {current}; re-quote before accepting"
    )]
    Stale { quoted: Digest, current: Digest },
}

impl From<RatioError> for QuoteError {
    fn from(error: RatioError) -> Self {
        match error {
            RatioError::Overflow => Self::Overflow,
            other => Self::Arithmetic(other),
        }
    }
}

impl QuoteError {
    /// The refusal reason a quote error maps to (ECONOMY §11 "Refusal reasons"); `None` for
    /// errors that are not refusals of a well-formed request.
    #[must_use]
    pub fn refusal_reason(&self) -> Option<&'static str> {
        match self {
            Self::InvalidBook(_) => Some("invalid_book"),
            Self::Stale { .. } => Some("stale_quote"),
            Self::Overflow => Some("quote_overflow"),
            Self::EmptyBook
            | Self::InvalidStake(_)
            | Self::UnknownWager { .. }
            | Self::UnavailableInState { .. }
            | Self::WrongTableState { .. }
            | Self::MissingLaw(_)
            | Self::MixedDraws
            | Self::MixedHorizons
            | Self::Arithmetic(_)
            | Self::Id(_)
            | Self::Encoding(_) => None,
        }
    }
}

/// Quotes books against one registry and one policy version.
#[derive(Clone, Debug)]
pub struct QuoteService {
    registry: Registry,
    policy: Policy,
}

impl QuoteService {
    /// A service over the compiled-in registry.
    ///
    /// # Errors
    ///
    /// Fails when the compiled-in registry fails to parse.
    pub fn embedded(policy: Policy) -> Result<Self, RegistryError> {
        Ok(Self::new(Registry::embedded()?, policy))
    }

    #[must_use]
    pub fn new(registry: Registry, policy: Policy) -> Self {
        Self { registry, policy }
    }

    #[must_use]
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    #[must_use]
    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    /// Prices a whole book.
    ///
    /// # Errors
    ///
    /// Fails when the book is empty, a leg is not an enabled wager or not offered in this
    /// table state, a law row is missing, the legs mix draws or horizons, or exact arithmetic
    /// overflows.
    pub fn quote(&self, request: &QuoteRequest) -> Result<Quote, QuoteError> {
        if request.legs.is_empty() {
            return Err(QuoteError::EmptyBook);
        }
        for leg in &request.legs {
            if leg.stake.0 <= 0 {
                return Err(QuoteError::InvalidStake(leg.stake));
            }
            if !self
                .registry
                .is_enabled(request.game, &leg.family, leg.target)
            {
                return Err(QuoteError::UnknownWager {
                    game: request.game,
                    family: leg.family.clone(),
                    target: leg.target,
                });
            }
        }
        let ctx = Context {
            registry: &self.registry,
            policy: &self.policy,
            table: &request.table,
        };
        let legs = games::price_legs(ctx, request.game, &request.legs)?;
        Ok(Quote::seal(book::assemble(ctx, request.game, legs)?)?)
    }

    /// Refuses `quote` unless re-quoting the request rebuilt from its own terms
    /// ([`QuoteRequest::from_terms`]) reproduces it exactly (D64).
    ///
    /// # Errors
    ///
    /// [`QuoteError::Stale`] when the quote ID differs, or the error re-quoting returns.
    pub fn verify(&self, quote: &Quote) -> Result<(), QuoteError> {
        self.confirm(quote, &QuoteRequest::from_terms(&quote.terms)?)
    }

    /// Validates `request` with its game's `validate_book` hook, then prices it.
    ///
    /// # Errors
    ///
    /// Fails when the game hook refuses the book (`InvalidBook`), or any error of [`Self::quote`].
    pub fn quote_valid(
        &self,
        request: &QuoteRequest,
        rules: &impl ValidateBook,
    ) -> Result<Quote, QuoteError> {
        rules.validate_book(request)?;
        self.quote(request)
    }

    /// Refuses `quote` unless re-quoting `request` now reproduces it exactly.
    ///
    /// # Errors
    ///
    /// Fails when re-quoting fails, or the quote is stale (`Stale`).
    pub fn confirm(&self, quote: &Quote, request: &QuoteRequest) -> Result<(), QuoteError> {
        let current = self.quote(request)?;
        if current.id == quote.id && quote.is_sealed() {
            Ok(())
        } else {
            Err(QuoteError::Stale {
                quoted: quote.id,
                current: current.id,
            })
        }
    }
}
