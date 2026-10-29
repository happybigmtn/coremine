//! Private shoe continuation for an accepted Dragon Tiger deal.
//!
//! The serialized descriptor pins the existing seed/shuffle algorithm and ordered shoe.
//! Validation and restore replay O(generation × 416) shuffle work. It is not public quote
//! material: persisting it requires the same private authority as the original shoe.

use super::{Card, Round, ShoeState, StdRng, Table, DECKS};
use rand::SeedableRng;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const SHOE_CARDS: usize = 416;
const ROUNDS_PER_SHOE: u64 = 208;

/// A refusal leaves both the table and the prepared continuation unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum ContinuationError {
    #[error("Dragon Tiger continuation counter overflow")]
    Overflow,
    #[error("Invalid Dragon Tiger shoe continuation")]
    InvalidShoe,
    #[error("Invalid Dragon Tiger prepared transition")]
    InvalidTransition,
    #[error("Dragon Tiger continuation does not match the current shoe")]
    StalePrestate,
}

/// An opaque, independently reproducible private shoe snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShoeContinuation {
    origin_seed: u64,
    generation: u64,
    cards_dealt: usize,
    shoe: Vec<Card>,
    unseen: ShoeState,
}

impl ShoeContinuation {
    #[must_use]
    pub const fn origin_seed(&self) -> u64 {
        self.origin_seed
    }

    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    #[must_use]
    pub const fn cards_dealt(&self) -> usize {
        self.cards_dealt
    }

    #[must_use]
    pub const fn unseen(&self) -> ShoeState {
        self.unseen
    }

    /// The number of two-card deals across all preceding shuffles and this cursor.
    ///
    /// # Errors
    /// Refuses an invalid generation/cursor or arithmetic overflow.
    pub fn revision(&self) -> Result<u64, ContinuationError> {
        self.check_cursor()?;
        let prior = self
            .generation
            .checked_sub(1)
            .ok_or(ContinuationError::InvalidShoe)?;
        let cursor =
            u64::try_from(self.cards_dealt / 2).map_err(|_| ContinuationError::Overflow)?;
        prior
            .checked_mul(ROUNDS_PER_SHOE)
            .and_then(|value| value.checked_add(cursor))
            .ok_or(ContinuationError::Overflow)
    }

    fn check_cursor(&self) -> Result<(), ContinuationError> {
        if self.generation == 0
            || self.cards_dealt > SHOE_CARDS
            || !self.cards_dealt.is_multiple_of(2)
        {
            return Err(ContinuationError::InvalidShoe);
        }
        Ok(())
    }

    fn regenerate(&self) -> Result<(Vec<Card>, ShoeState, StdRng), ContinuationError> {
        self.revision()?;
        let mut rng = StdRng::seed_from_u64(self.origin_seed);
        let mut shoe = Vec::new();
        for _ in 0..self.generation {
            shoe = Table::shuffled_shoe(&mut rng);
        }
        let remaining = SHOE_CARDS
            .checked_sub(self.cards_dealt)
            .ok_or(ContinuationError::InvalidShoe)?;
        shoe.truncate(remaining);
        let unseen = ShoeState::from_cards(shoe.iter().map(|card| (card.rank, card.suit)))
            .ok_or(ContinuationError::InvalidShoe)?;
        Ok((shoe, unseen, rng))
    }

    fn checked_state(&self) -> Result<(Vec<Card>, ShoeState, StdRng), ContinuationError> {
        let state = self.regenerate()?;
        if self.shoe != state.0 || self.unseen != state.1 {
            return Err(ContinuationError::InvalidShoe);
        }
        Ok(state)
    }

    /// Checks the exact private order and public composition against generator replay.
    ///
    /// # Errors
    /// Refuses malformed counters, overflow or any changed shoe identity/order.
    pub fn validate(&self) -> Result<(), ContinuationError> {
        self.checked_state().map(|_| ())
    }
}

/// A staged two-card transition; it does not consume the live table until installed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedContinuation {
    before: ShoeContinuation,
    after: ShoeContinuation,
    round: Round,
    quote_shoe: ShoeState,
}

impl PreparedContinuation {
    #[must_use]
    pub const fn before(&self) -> &ShoeContinuation {
        &self.before
    }

    #[must_use]
    pub const fn after(&self) -> &ShoeContinuation {
        &self.after
    }

    #[must_use]
    pub const fn round(&self) -> Round {
        self.round
    }

    #[must_use]
    pub const fn quote_shoe(&self) -> ShoeState {
        self.quote_shoe
    }

    /// Regenerates both ends and checks the exact staged shuffle and two-card draw.
    ///
    /// # Errors
    /// Refuses invalid descriptors or a changed round, quote or successor state.
    pub fn validate(&self) -> Result<(), ContinuationError> {
        let (shoe, unseen, rng) = self.before.checked_state()?;
        self.after.validate()?;
        let expected = Self::stage(self.before.clone(), shoe, unseen, rng)?;
        if self != &expected {
            return Err(ContinuationError::InvalidTransition);
        }
        Ok(())
    }

    fn stage(
        before: ShoeContinuation,
        mut shoe: Vec<Card>,
        mut unseen: ShoeState,
        mut rng: StdRng,
    ) -> Result<Self, ContinuationError> {
        let mut generation = before.generation;
        let mut cards_dealt = before.cards_dealt;
        if shoe.is_empty() {
            generation = generation
                .checked_add(1)
                .ok_or(ContinuationError::Overflow)?;
            shoe = Table::shuffled_shoe(&mut rng);
            unseen = ShoeState::fresh(DECKS);
            cards_dealt = 0;
        }
        let quote_shoe = unseen;
        let dragon = shoe.pop().ok_or(ContinuationError::InvalidShoe)?;
        let tiger = shoe.pop().ok_or(ContinuationError::InvalidShoe)?;
        let round = Round { dragon, tiger };
        for card in [dragon, tiger] {
            unseen = unseen
                .seen(card.rank, card.suit)
                .ok_or(ContinuationError::InvalidShoe)?;
        }
        let after = ShoeContinuation {
            origin_seed: before.origin_seed,
            generation,
            cards_dealt: cards_dealt
                .checked_add(2)
                .ok_or(ContinuationError::Overflow)?,
            shoe,
            unseen,
        };
        after.revision()?;
        Ok(Self {
            before,
            after,
            round,
            quote_shoe,
        })
    }

    /// Allows genuine free deals between accepted transitions on the same seed history.
    ///
    /// # Errors
    /// Refuses any descriptor or transition that fails deterministic validation.
    pub fn follows(&self, prior: &Self) -> Result<(), ContinuationError> {
        self.validate()?;
        prior.validate()?;
        if self.before.origin_seed != prior.after.origin_seed
            || self.before.revision()? < prior.after.revision()?
        {
            return Err(ContinuationError::InvalidTransition);
        }
        Ok(())
    }
}

impl Table {
    fn shoe_continuation(&self) -> ShoeContinuation {
        ShoeContinuation {
            origin_seed: self.origin_seed,
            generation: self.shuffle_generation,
            cards_dealt: self.cards_dealt,
            shoe: self.shoe.clone(),
            unseen: self.unseen,
        }
    }

    /// Prepares the next deal without changing the shoe, RNG, wager or financial state.
    ///
    /// # Errors
    /// Refuses an inconsistent live shoe or checked counter overflow.
    pub fn prepare_continuation(&self) -> Result<PreparedContinuation, ContinuationError> {
        let before = self.shoe_continuation();
        before.validate()?;
        PreparedContinuation::stage(before, self.shoe.clone(), self.unseen, self.rng.clone())
    }

    /// Installs one accepted transition only when its exact original shoe is still current.
    ///
    /// # Errors
    /// Refuses invalid transitions or stale prestate without mutating the table.
    pub fn install_continuation(
        &mut self,
        prepared: &PreparedContinuation,
    ) -> Result<Round, ContinuationError> {
        prepared.validate()?;
        if self.shoe_continuation() != prepared.before {
            return Err(ContinuationError::StalePrestate);
        }
        self.restore_continuation(&prepared.after)?;
        Ok(prepared.round)
    }

    /// Restores only private shoe state; balance, books and completed UI remain untouched.
    /// Replay cost is O(generation × 416), with the existing pinned shuffle algorithm.
    ///
    /// # Errors
    /// Refuses any descriptor not exactly reproduced from its seed and checked cursor.
    pub fn restore_continuation(
        &mut self,
        continuation: &ShoeContinuation,
    ) -> Result<(), ContinuationError> {
        let (shoe, unseen, rng) = continuation.checked_state()?;
        self.shoe = shoe;
        self.unseen = unseen;
        self.rng = rng;
        self.cards_dealt = continuation.cards_dealt;
        self.origin_seed = continuation.origin_seed;
        self.shuffle_generation = continuation.generation;
        Ok(())
    }
}
