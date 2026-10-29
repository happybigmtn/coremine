//! The shoe's public view over the boosted rule crate's table (seam S3's `ShoeView`). The
//! boosted crates count the burn indicator seen and keep the face-down burns unseen, so
//! `unseen` is the crate's own `unseen_cards()`, the composition every quote conditions on.
//! The crate keeps no record of the indicator's face, but right after a shuffle its unseen
//! cards are exactly the fresh shoe less the indicator, so [`indicator`] recovers the face
//! there and the module keeps it for the shoe's life; `burn_card` shows it (Q22; Codex
//! e62b2fd9, which satisfies CR-LB7 in the adapter).
use crate::cards::{CardFamily, PublicCard, ShoeView, Unseen};
use craps_terminal::baccarat::rules::Card;
use craps_terminal::boosted_baccarat::economy::table_state;
use craps_terminal::boosted_baccarat::rules::Table;
use craps_terminal::economy::quote::types::TableState;

/// The crate prints suit 0 as spades, then hearts, diamonds, clubs (`Card::label`).
pub const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

/// The shoe's decks.
pub const DECKS: u16 = 8;

/// A new shoe begins before the quote when fewer than this many cards remain
/// (`Table::reshuffle_if_short`).
pub const RESHUFFLE_BELOW: usize = 6;

/// A crate card as the protocol carries it. The crate deals only ranks 1..=13 and suits
/// 0..4, so `None` is unreachable from a dealt card.
#[must_use]
pub fn public(card: Card) -> Option<PublicCard> {
    FAMILY.card(card.rank, card.suit)
}

/// The unseen composition of `table` by letter, exactly as its quote request carries it.
#[must_use]
pub fn unseen(table: &Table) -> Unseen {
    match table_state(table) {
        Ok(TableState::Shoe { shoe }) => FAMILY.unseen(&shoe),
        _ => Unseen(std::collections::BTreeMap::new()),
    }
}

/// The burn indicator of a shoe `table` has just shuffled (no card dealt since): the one
/// card of the fresh decks its unseen cards lack. `None` when exactly one card is not
/// missing, i.e. when called after a deal.
#[must_use]
pub fn indicator(table: &Table) -> Option<Card> {
    let mut counts = [[usize::from(DECKS); 4]; 13];
    for card in table.unseen_cards() {
        let slot = counts
            .get_mut(usize::from(card.rank).checked_sub(1)?)?
            .get_mut(usize::from(card.suit))?;
        *slot = slot.checked_sub(1)?;
    }
    let mut missing = counts.iter().enumerate().flat_map(|(rank, row)| {
        row.iter()
            .enumerate()
            .flat_map(move |(suit, left)| std::iter::repeat_n((rank, suit), *left))
    });
    let (rank, suit) = missing.next()?;
    if missing.next().is_some() {
        return None;
    }
    Some(Card {
        rank: u8::try_from(rank + 1).ok()?,
        suit: u8::try_from(suit).ok()?,
    })
}

/// The view of `table`'s shoe, the `number`th at this table, whose indicator was `burn`. The crate counts the indicator,
/// the burns and every dealt card in `cards_dealt`; what remains to deal is the rest of the
/// decks, and the burns are the unseen cards that do not remain.
#[must_use]
pub fn view(table: &Table, number: u32, burn: Option<Card>) -> ShoeView {
    let size = usize::from(DECKS) * 52;
    let remaining = size.saturating_sub(table.cards_dealt);
    let burned = table.unseen_cards().count().saturating_sub(remaining);
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    ShoeView {
        decks: DECKS,
        remaining: count(remaining),
        dealt: count(table.cards_dealt.saturating_sub(burned)),
        burned: count(burned),
        burn_card: burn.and_then(public),
        cut_reached: remaining < RESHUFFLE_BELOW,
        shoe: number,
        unseen: unseen(table),
    }
}
