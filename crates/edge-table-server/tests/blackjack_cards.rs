//! Blackjack's card family (seam S3, ADR 0004): its crate numbers suits clubs first, so the
//! public card of each crate integer prints as the crate's `label()` and parses back with the
//! crate's own `Card::parse`.
use craps_terminal::{blackjack::rules::Card, economy::quote::shoe::ShoeState};
use edge_table_server::cards::{CardFamily, PublicCard, Suit};

/// The family Blackjack's crate numbers its suits in.
const FAMILY: CardFamily = CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES;

fn rank_text(card: PublicCard) -> String {
    serde_json::to_value(card.rank)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn letter(suit: Suit) -> &'static str {
    match suit {
        Suit::S => "S",
        Suit::H => "H",
        Suit::D => "D",
        Suit::C => "C",
    }
}

fn glyph(suit: Suit) -> &'static str {
    match suit {
        Suit::S => "♠",
        Suit::H => "♥",
        Suit::D => "♦",
        Suit::C => "♣",
    }
}

#[test]
fn every_card_prints_as_the_rule_crates_label_and_parses_back() {
    for rank in 1..=13 {
        for suit in 0..4 {
            let card = FAMILY
                .card(rank, suit)
                .unwrap_or_else(|| unreachable!("{rank}/{suit} is a card"));
            let crate_card = Card { rank, suit };
            assert_eq!(
                format!("{}{}", rank_text(card), glyph(card.suit)),
                crate_card.label(),
                "{rank}/{suit}"
            );
            assert_eq!(
                Card::parse(&format!("{}{}", rank_text(card), letter(card.suit))),
                Ok(crate_card),
                "{rank}/{suit}"
            );
            assert_eq!(FAMILY.suit_index(card.suit), suit);
        }
    }
}

#[test]
fn the_unseen_composition_is_keyed_by_letter_not_by_the_crates_integer() {
    // The crate's suit 0 is clubs: seeing the ace of suit 0 leaves seven clubs aces.
    let dealt = ShoeState::fresh(6)
        .seen(1, 0)
        .unwrap_or_else(|| unreachable!("an ace seen"));
    let letters = serde_json::to_value(FAMILY.unseen(&dealt)).unwrap_or_default();
    assert_eq!(letters["A"]["C"], 5);
    assert_eq!(letters["A"]["S"], 6);
    assert_eq!(FAMILY.shoe_state(&FAMILY.unseen(&dealt)), Some(dealt));
}
