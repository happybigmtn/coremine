//! The compound charges as the arcs land (spec user story 32; Codex ca58a537): a coup's public
//! outcome carries one compound snapshot per compound beat, in order. The opening snapshot
//! follows the fourth turn when one of the first four cards matches; then one per matching
//! third card at its turn. Each is the crate's own `Round::multiplier` over the cards turned
//! by then, and the last equals the outcome's final `charges`.
use craps_terminal::baccarat::rules::{Card, Hand, Winner};
use craps_terminal::boosted_baccarat::rules::{Bet, LightningCard, Round};
use edge_table_server::games::lightning_baccarat::coup::{outcome, Place};
use serde_json::{json, Value};

const fn c(rank: u8, suit: u8) -> Card {
    Card { rank, suit }
}

fn lit(card: Card, multiplier: u16) -> LightningCard {
    LightningCard { card, multiplier }
}

fn round(
    player: Vec<Card>,
    banker: Vec<Card>,
    winner: Winner,
    lightning: Vec<LightningCard>,
) -> Round {
    Round {
        hand: Hand {
            player,
            banker,
            winner,
            natural: false,
        },
        lightning,
    }
}

/// Every target's charge, ×1 unless named.
fn charges(named: &[(&str, u64)]) -> Value {
    let mut all = json!({"player": 1, "banker": 1, "tie": 1, "player_pair": 1, "banker_pair": 1});
    for (id, charge) in named {
        all[*id] = json!(charge);
    }
    all
}

fn compound(round: &Round) -> Vec<Value> {
    let published = outcome(round, Place { shoe: 1, coup: 1 });
    let snapshots = published["compound"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| unreachable!("compound snapshots: {published}"));
    assert_eq!(
        snapshots.last().map(|s| s["charges"].clone()),
        Some(published["charges"].clone()),
        "the last snapshot is the outcome's charges"
    );
    snapshots
}

#[test]
fn an_opening_match_then_a_third_card_match_compound_in_two_beats() {
    // Player K♥ 7♠ (7) draws 5♦; Banker 2♣ 4♣ (6) stands. 7♠ ×3 opens (Player, Tie and the
    // Player Pair's first two cards); 5♦ ×5 on the third (Player and Tie only).
    let coup = round(
        vec![c(13, 1), c(7, 0), c(5, 2)],
        vec![c(2, 3), c(4, 3)],
        Winner::Banker,
        vec![lit(c(7, 0), 3), lit(c(5, 2), 5)],
    );
    assert_eq!(
        compound(&coup),
        [
            json!({"beat": "opening", "charges": charges(&[("player", 3), ("tie", 3), ("player_pair", 3)])}),
            json!({"beat": "third", "spot": "player", "index": 2, "charges": charges(&[("player", 15), ("tie", 15), ("player_pair", 3)])}),
        ]
    );
}

#[test]
fn an_opening_match_and_both_third_cards_compound_in_three_beats() {
    // Player A♠ 2♠ (3) draws 4♥; Banker 3♦ 2♦ (5) draws 6♣ on a Player third of 4.
    let coup = round(
        vec![c(1, 0), c(2, 0), c(4, 1)],
        vec![c(3, 2), c(2, 2), c(6, 3)],
        Winner::Player,
        vec![lit(c(3, 2), 2), lit(c(4, 1), 3), lit(c(6, 3), 4)],
    );
    assert_eq!(
        compound(&coup),
        [
            json!({"beat": "opening", "charges": charges(&[("banker", 2), ("tie", 2), ("banker_pair", 2)])}),
            json!({"beat": "third", "spot": "player", "index": 2, "charges": charges(&[("player", 3), ("banker", 2), ("tie", 6), ("banker_pair", 2)])}),
            json!({"beat": "third", "spot": "banker", "index": 2, "charges": charges(&[("player", 3), ("banker", 8), ("tie", 24), ("banker_pair", 2)])}),
        ]
    );
}

#[test]
fn a_third_card_match_alone_compounds_once_at_its_turn() {
    let coup = round(
        vec![c(13, 1), c(7, 0), c(5, 2)],
        vec![c(2, 3), c(4, 3)],
        Winner::Banker,
        vec![lit(c(5, 2), 5)],
    );
    assert_eq!(
        compound(&coup),
        [
            json!({"beat": "third", "spot": "player", "index": 2, "charges": charges(&[("player", 5), ("tie", 5)])})
        ]
    );
}

#[test]
fn a_coup_without_an_arc_has_no_compound_beat() {
    let coup = round(
        vec![c(13, 1), c(9, 0)],
        vec![c(2, 3), c(4, 3)],
        Winner::Player,
        vec![lit(c(5, 2), 5)],
    );
    let published = outcome(&coup, Place { shoe: 1, coup: 1 });
    assert_eq!(published["compound"], json!([]));
    for bet in Bet::ALL {
        assert_eq!(coup.multiplier(bet), 1);
    }
}
