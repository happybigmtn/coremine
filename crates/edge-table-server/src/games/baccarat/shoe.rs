//! The shoe's public view over the rule crate's table (Baccarat grill Q96-Q97): classic
//! Baccarat burns face down and keeps the burn indicator in the unseen composition, so the
//! view shows how many cards were burned and never which.
use crate::cards::{CardFamily, PublicCard, ShoeView};
use craps_terminal::baccarat::rules::{Card, Table, DECKS, RESHUFFLE_BELOW};

/// The crate prints suit 0 as spades, then hearts, diamonds, clubs (`Card::label`).
pub const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

/// A crate card as the protocol carries it. The crate deals only ranks 1..=13 and suits 0..4,
/// so `None` is unreachable from a dealt card.
#[must_use]
pub fn public(card: Card) -> Option<PublicCard> {
    FAMILY.card(card.rank, card.suit)
}

/// The view of `table`'s shoe, the `number`th at this table.
#[must_use]
pub fn view(table: &Table, number: u32) -> ShoeView {
    let size = usize::from(DECKS) * 52;
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    ShoeView {
        decks: DECKS,
        remaining: count(table.shoe_remaining),
        dealt: count(table.cards_dealt),
        burned: count(
            size.saturating_sub(table.shoe_remaining)
                .saturating_sub(table.cards_dealt),
        ),
        burn_card: None,
        cut_reached: table.shoe_remaining < RESHUFFLE_BELOW,
        shoe: number,
        unseen: FAMILY.unseen(&table.unseen()),
    }
}
