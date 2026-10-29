//! The shoe's public facts, derived from the native unseen composition and settled hands.
use crate::cards::{CardFamily, PublicCard, ShoeView};
use craps_terminal::baccarat::rules::Card;
use craps_terminal::boosted_baccarat::rules::Table;
use craps_terminal::economy::quote::shoe::ShoeState;

/// The native card's suit order, matching `Card::label()`.
pub const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;
const DECKS: u16 = 8;
const SIZE: u32 = 416;

/// A native face in the public protocol.
#[must_use]
pub fn public(card: Card) -> Option<PublicCard> {
    FAMILY.card(card.rank, card.suit)
}

/// The indicator is the one seen card not in a settled hand from this shoe. Face-down burns
/// remain in `unseen`, so neither their identities nor the virtual selection enter this
/// reconstruction. Called at open and after native settlement (including after a shuffle).
fn indicator(table: &Table, unseen: &ShoeState) -> Option<PublicCard> {
    let dealt = SIZE.checked_sub(unseen.total())?.checked_sub(1)?;
    let mut seen_hands = ShoeState::fresh(DECKS);
    let mut left = usize::try_from(dealt).ok()?;
    for round in table.history.iter().rev() {
        if left == 0 {
            break;
        }
        let count = round.hand.player.len() + round.hand.banker.len();
        left = left.checked_sub(count)?;
        for card in round.hand.player.iter().chain(&round.hand.banker) {
            seen_hands = seen_hands.seen(card.rank, card.suit)?;
        }
    }
    if left != 0 {
        return None;
    }
    let mut found = None;
    for (rank_index, (hand_row, unseen_row)) in
        seen_hands.counts.iter().zip(&unseen.counts).enumerate()
    {
        for (suit_index, (&hand_count, &unseen_count)) in
            hand_row.iter().zip(unseen_row).enumerate()
        {
            match hand_count.checked_sub(unseen_count)? {
                0 => {}
                1 if found.is_none() => {
                    found = FAMILY.card(
                        u8::try_from(rank_index + 1).ok()?,
                        u8::try_from(suit_index).ok()?,
                    );
                }
                _ => return None,
            }
        }
    }
    found
}

/// The `number`th shoe at the native table, at open or after a settled coup.
#[must_use]
pub fn view(table: &Table, number: u32) -> ShoeView {
    let unseen = ShoeState::from_cards(table.unseen_cards().map(|c| (c.rank, c.suit)))
        .unwrap_or_else(|| unreachable!("native shoe holds valid identities"));
    let dealt = u32::try_from(table.cards_dealt).unwrap_or(u32::MAX);
    let remaining = SIZE.saturating_sub(dealt);
    ShoeView {
        decks: DECKS,
        remaining,
        // This native counter includes the indicator and face-down burns.
        dealt,
        burned: unseen.total().saturating_add(dealt).saturating_sub(SIZE),
        burn_card: indicator(table, &unseen),
        cut_reached: remaining < 6,
        shoe: number,
        unseen: FAMILY.unseen(&unseen),
    }
}
