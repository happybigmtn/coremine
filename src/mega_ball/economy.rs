//! Mega Ball's side of the adapter contract (ticket 23): a purchase as a quote request and
//! the table's `validate_book` hook, which checks before Accept everything `Round::validate`
//! would refuse after the draw (ECONOMY §11 "Validation before Accept").
use super::rules::{cap_cannot_bind, Card, MAX_CARDS, MAX_ROUND_STAKE, STAKES};
use crate::economy::{
    adapter::refusal_text_with,
    journal::events::RefusalReason,
    quote::{
        types::{GameId, Leg, QuoteRequest, TableState, Target},
        validate::{InvalidBook, ValidateBook},
    },
    units::Cents,
};
use std::collections::BTreeSet;

/// The wager-ledger family of one card.
pub const FAMILY: &str = "CardPurchase";

/// A purchase of `cards` cards at `price` cents each: one leg per card, in purchase order.
#[must_use]
pub fn request(cards: usize, price: i64) -> QuoteRequest {
    QuoteRequest {
        game: GameId::MegaBall,
        legs: vec![Leg::new(FAMILY, Target::None, Cents(price)); cards],
        table: TableState::Stateless,
    }
}

/// Why A6 refuses a book of several cards whose shared cap can bind: no certified bound on
/// its joint law exists (ECONOMY §14 "Per-game qualification gates", ticket 24).
pub const SHARED_CAP_GAP: &str = "no exact multi-card law (shared cap may bind)";

/// The status-line text of a refusal of `cards` cards at `price` cents: at A6 a book whose
/// shared cap can bind names the missing law.
#[must_use]
pub fn refusal_text(reason: RefusalReason, cards: usize, price: i64) -> String {
    let gap = reason == RefusalReason::A6 && cards > 1 && !cap_cannot_bind(&vec![price; cards]);
    refusal_text_with(reason, gap.then_some(SHARED_CAP_GAP))
}

/// The table's rules for a purchase: the offered price set, one price per round, the card
/// count, the 10,000 CHIP round stake (A7) and, when the cards are known, their layout and
/// uniqueness.
pub struct Purchase<'a> {
    cards: Option<&'a [Card]>,
}

/// The rules for a purchase of exactly `cards`.
#[must_use]
pub fn rules(cards: &[Card]) -> Purchase<'_> {
    Purchase { cards: Some(cards) }
}

/// The rules for a purchase whose cards are not dealt yet (a bet-menu preview): everything
/// but the card layouts.
#[must_use]
pub fn bundle_rules() -> Purchase<'static> {
    Purchase { cards: None }
}

fn rule(text: String) -> InvalidBook {
    InvalidBook::Rule(text)
}

/// The book's one price, once every leg is a card at the same offered price.
fn price_of(request: &QuoteRequest) -> Result<Cents, InvalidBook> {
    if request.game != GameId::MegaBall {
        return Err(rule(format!(
            "a {} book cannot be played at the mega-ball table",
            request.game
        )));
    }
    let Some(first) = request.legs.first() else {
        return Err(rule("a round needs at least one card".into()));
    };
    if request.legs.len() > MAX_CARDS {
        return Err(rule(format!("a round holds at most {MAX_CARDS} cards")));
    }
    for (leg, wager) in request.legs.iter().enumerate() {
        if wager.family != FAMILY || wager.target != Target::None {
            return Err(rule(format!("leg {leg}: {} is not a card", wager.family)));
        }
        if wager.stake != first.stake {
            return Err(rule(format!(
                "leg {leg}: every card of a round has one price"
            )));
        }
    }
    if !STAKES.contains(&first.stake.0) {
        return Err(InvalidBook::PriceNotOffered {
            leg: 0,
            price: first.stake,
        });
    }
    Ok(first.stake)
}

/// Each card's layout, the count against the legs, and no card twice.
fn check_cards(cards: &[Card], legs: usize) -> Result<(), InvalidBook> {
    if cards.len() != legs {
        return Err(rule(format!("{legs} legs for {} cards", cards.len())));
    }
    let mut seen = BTreeSet::new();
    for (leg, card) in cards.iter().enumerate() {
        card.validate()
            .map_err(|error| rule(format!("card {leg}: {error}")))?;
        if !seen.insert(card.numbers) {
            return Err(rule(format!("card {leg} repeats an earlier card")));
        }
    }
    Ok(())
}

impl ValidateBook for Purchase<'_> {
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook> {
        let price = price_of(request)?;
        let cards = i64::try_from(request.legs.len()).unwrap_or(i64::MAX);
        let stake = Cents(price.0.saturating_mul(cards));
        if stake.0 > MAX_ROUND_STAKE {
            return Err(InvalidBook::AboveTableMaximum {
                stake,
                maximum: Cents(MAX_ROUND_STAKE),
            });
        }
        match self.cards {
            Some(cards) => check_cards(cards, request.legs.len()),
            None => Ok(()),
        }
    }
}
