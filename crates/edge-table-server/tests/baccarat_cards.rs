//! Baccarat's card family (seam S3, ADR 0004): every card the rule crate can deal prints, as a
//! public card, exactly what the crate's own `label()` prints, and the unseen composition
//! survives the trip to letters and back.
use craps_terminal::{baccarat::rules::Card, economy::quote::shoe::ShoeState};
use edge_table_server::cards::{CardFamily, PublicCard, Rank, Suit};

/// The family Baccarat's crate numbers its suits in.
const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

/// How a public card prints, by this test's own table of glyphs (independent of the crate).
fn printed(card: PublicCard) -> String {
    let rank = serde_json::to_value(card.rank)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    let suit = match card.suit {
        Suit::S => "♠",
        Suit::H => "♥",
        Suit::D => "♦",
        Suit::C => "♣",
    };
    format!("{rank}{suit}")
}

#[test]
fn every_card_prints_as_the_rule_crates_label() {
    for rank in 1..=13 {
        for suit in 0..4 {
            let card = FAMILY
                .card(rank, suit)
                .unwrap_or_else(|| unreachable!("{rank}/{suit} is a card"));
            assert_eq!(printed(card), Card { rank, suit }.label(), "{rank}/{suit}");
        }
    }
    assert_eq!(FAMILY.card(0, 0), None, "no rank 0");
    assert_eq!(FAMILY.card(14, 0), None, "no rank 14");
    assert_eq!(FAMILY.card(1, 4), None, "no suit 4");
}

#[test]
fn a_public_card_serializes_as_printed_rank_and_suit_letter() {
    let card = FAMILY
        .card(10, 1)
        .unwrap_or_else(|| unreachable!("ten of hearts"));
    assert_eq!(
        serde_json::to_value(card).unwrap_or_default(),
        serde_json::json!({"rank": "10", "suit": "H"})
    );
    assert_eq!(card.rank, Rank::Ten);
}

#[test]
fn the_unseen_composition_goes_to_letters_and_back() {
    let fresh = ShoeState::fresh(8);
    let unseen = FAMILY.unseen(&fresh);
    assert_eq!(
        serde_json::to_value(&unseen).unwrap_or_default()["A"],
        serde_json::json!({"S": 8, "H": 8, "D": 8, "C": 8})
    );
    assert_eq!(FAMILY.shoe_state(&unseen), Some(fresh));
    // The ace of spades (suit 0 here) and the king of clubs (suit 3) seen.
    let dealt = fresh
        .seen(1, 0)
        .and_then(|s| s.seen(13, 3))
        .unwrap_or_else(|| unreachable!("two cards seen"));
    let letters = serde_json::to_value(FAMILY.unseen(&dealt)).unwrap_or_default();
    assert_eq!(letters["A"]["S"], 7);
    assert_eq!(letters["K"]["C"], 7);
    assert_eq!(letters["K"]["S"], 8);
    assert_eq!(FAMILY.shoe_state(&FAMILY.unseen(&dealt)), Some(dealt));
}
