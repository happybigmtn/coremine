//! BJ-23: the hidden-card probe's own fixtures. The served and in-process hole-card probes
//! (`blackjack_skeleton.rs`, `blackjack_decisions.rs`) share `hole_probe`; these fixtures pin
//! what it must catch. Each negative fixture passes the predicate BJ-01 and S4 shipped (kept
//! below as `old`) and fails the probe, so the probe establishes the property it claims.
#[path = "blackjack_support/hole_probe.rs"]
mod hole_probe;

use edge_table_server::cards::PublicCard;
use hole_probe::HoleProbe;
use serde_json::{json, Value};

fn card(rank: &str, suit: &str) -> PublicCard {
    serde_json::from_value(json!({"rank": rank, "suit": suit}))
        .unwrap_or_else(|e| unreachable!("a card: {e}"))
}

fn hole() -> PublicCard {
    card("K", "C")
}

fn dealt(spot: &str, index: u32, face: Option<(&str, &str)>) -> Value {
    json!({
        "kind": "dealt", "intent": 1, "spot": spot, "index": index,
        "card": face.map(|(rank, suit)| json!({"rank": rank, "suit": suit})),
        "reveal_at": 0,
    })
}

fn turned_hole() -> Value {
    json!({"kind": "turned", "intent": 1, "spot": "dealer", "index": 1,
           "card": {"rank": "K", "suit": "C"}, "reveal_at": 0})
}

/// The opening: spot 1's two cards, the dealer's up card and the hole face down.
fn opening() -> Vec<Value> {
    vec![
        dealt("hand-1/1", 0, Some(("9", "H"))),
        dealt("dealer", 0, Some(("7", "S"))),
        dealt("hand-1/1", 1, Some(("8", "D"))),
        dealt("dealer", 1, None),
    ]
}

/// The probe's verdict on a whole stream: the first leak, if any.
fn probe(stream: &[Value]) -> Result<(), String> {
    let mut probe = HoleProbe::new(hole());
    stream.iter().try_for_each(|event| probe.event(event))
}

#[test]
fn the_split_of_kings_is_one_move() {
    let mut probe = HoleProbe::new(hole());
    for event in split_of_kings() {
        probe.event(&event).unwrap_or_else(|e| unreachable!("{e}"));
    }
    assert_eq!(probe.moves(), 1);
}

/// The predicate BJ-01 and S4 shipped: two-field card objects only, and an allowance taken
/// from the final snapshot's cards.
mod old {
    use super::*;

    fn cards_in(value: &Value, out: &mut Vec<PublicCard>) {
        match value {
            Value::Object(map) => {
                if map.len() == 2 && map.contains_key("rank") && map.contains_key("suit") {
                    if let Ok(card) = serde_json::from_value(value.clone()) {
                        out.push(card);
                    }
                    return;
                }
                map.values().for_each(|v| cards_in(v, out));
            }
            Value::Array(items) => items.iter().for_each(|v| cards_in(v, out)),
            _ => {}
        }
    }

    fn shown_like(value: &Value, card: PublicCard) -> usize {
        let mut shown = Vec::new();
        cards_in(value, &mut shown);
        shown.into_iter().filter(|seen| *seen == card).count()
    }

    /// Whether the old probe passes `stream`, whose final snapshot's cards are `last_cards`.
    pub fn passes(stream: &[Value], last_cards: &Value) -> bool {
        let others = shown_like(last_cards, hole()).saturating_sub(1);
        let at = stream
            .iter()
            .position(|e| e["kind"] == "turned" && e["spot"] == "dealer" && e["index"] == 1)
            .unwrap_or(stream.len());
        stream[..at]
            .iter()
            .all(|event| shown_like(event, hole()) <= others)
    }
}

#[test]
fn a_clean_round_passes() {
    let mut stream = opening();
    stream.push(json!({"kind": "game_state", "state": {"cards": {
        "hand-1/1": [{"rank": "9", "suit": "H"}, {"rank": "8", "suit": "D"}],
        "dealer": [{"rank": "7", "suit": "S"}, null]}}}));
    stream.push(turned_hole());
    stream.push(dealt("dealer", 2, Some(("K", "C"))));
    assert_eq!(probe(&stream), Ok(()));
}

#[test]
fn another_physical_card_of_the_holes_face_may_show_once_it_is_dealt_face_up() {
    let mut stream = opening();
    stream.push(dealt("hand-1/1", 2, Some(("K", "C"))));
    stream.push(json!({"kind": "game_state", "state": {"cards": {
        "hand-1/1": [{"rank": "9", "suit": "H"}, {"rank": "8", "suit": "D"},
                     {"rank": "K", "suit": "C"}],
        "dealer": [{"rank": "7", "suit": "S"}, null]}}}));
    stream.push(turned_hole());
    assert_eq!(probe(&stream), Ok(()));
}

#[test]
fn a_decorated_hole_card_is_a_leak_the_old_probe_missed() {
    let mut stream = opening();
    stream.push(json!({"kind": "game_state", "state": {"dealer": {
        "hole": {"rank": "K", "suit": "C", "total": 10}}}}));
    stream.push(turned_hole());
    let last = json!({"dealer": [{"rank": "7", "suit": "S"}, {"rank": "K", "suit": "C"}]});
    assert!(old::passes(&stream, &last), "the old probe missed it");
    assert!(probe(&stream).is_err(), "the probe catches it");
}

#[test]
fn a_premature_hole_card_masked_by_a_later_dealer_draw_is_a_leak_the_old_probe_missed() {
    let mut stream = opening();
    stream.push(json!({"kind": "offered", "offers": [], "hint": {"rank": "K", "suit": "C"}}));
    stream.push(turned_hole());
    stream.push(dealt("dealer", 2, Some(("K", "C"))));
    let last = json!({"dealer": [{"rank": "7", "suit": "S"}, {"rank": "K", "suit": "C"},
                                 {"rank": "K", "suit": "C"}]});
    assert!(old::passes(&stream, &last), "the old probe missed it");
    assert!(probe(&stream).is_err(), "the probe catches it");
}

#[test]
fn a_hole_dealt_face_up_is_a_leak() {
    let mut stream = opening();
    stream[3] = dealt("dealer", 1, Some(("K", "C")));
    stream.push(turned_hole());
    assert!(probe(&stream).is_err());
}

#[test]
fn a_hole_dealt_face_up_is_a_leak_even_when_it_is_not_the_holes_face() {
    let mut stream = opening();
    stream[3] = dealt("dealer", 1, Some(("2", "C")));
    stream.push(turned_hole());
    assert!(probe(&stream).is_err());
}

#[test]
fn a_snapshot_is_held_to_the_cards_public_when_it_was_taken() {
    let mut probe = HoleProbe::new(hole());
    opening()
        .iter()
        .try_for_each(|event| probe.event(event))
        .unwrap_or_else(|e| unreachable!("{e}"));
    let hidden = json!({"cards": {"dealer": [{"rank": "7", "suit": "S"}, null]}});
    assert_eq!(probe.snapshot(&hidden), Ok(()));
    let shown = json!({"cards": {"dealer": [{"rank": "7", "suit": "S"},
                                            {"rank": "K", "suit": "C", "face": "up"}]}});
    assert!(
        probe.snapshot(&shown).is_err(),
        "a decorated hole in a snapshot"
    );
    let filled = json!({"cards": {"dealer": [{"rank": "7", "suit": "S"},
                                             {"rank": "2", "suit": "C"}]}});
    assert!(
        probe.snapshot(&filled).is_err(),
        "dealer index 1 filled before the turn"
    );
    probe
        .event(&turned_hole())
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert!(probe.turned());
    assert_eq!(
        probe.snapshot(&shown),
        Ok(()),
        "after the turn anything goes"
    );
}

/// The predicate BJ-23 shipped: every face-up `dealt` of the hole's face before the turn
/// adds to the allowance, a split's move of the parent's second card included.
mod bj23 {
    use super::*;

    /// Whether the BJ-23 probe passes `stream`.
    pub fn passes(stream: &[Value]) -> bool {
        let mut public = 0;
        for event in stream {
            let kind = &event["kind"];
            if *kind == "turned" && event["spot"] == "dealer" && event["index"] == 1 {
                return true;
            }
            if (*kind == "dealt" || *kind == "turned")
                && serde_json::from_value::<PublicCard>(event["card"].clone())
                    .is_ok_and(|card| card == hole())
            {
                public += 1;
            }
            if hole_probe::shown_like(event, hole()) > public {
                return false;
            }
        }
        true
    }
}

/// BJ-26: two public K♣ split on spot 1 (dealer 7♠ up, K♣ in the hole), then 9♥ to the
/// parent and 8♦ to the new hand. The split's first `dealt` moves the parent's K♣: two
/// physical K♣ are public, not three.
fn split_of_kings() -> Vec<Value> {
    vec![
        dealt("hand-1/1", 0, Some(("K", "C"))),
        dealt("dealer", 0, Some(("7", "S"))),
        dealt("hand-1/1", 1, Some(("K", "C"))),
        dealt("dealer", 1, None),
        dealt("hand-1/2", 0, Some(("K", "C"))),
        dealt("hand-1/1", 1, Some(("9", "H"))),
        dealt("hand-1/2", 1, Some(("8", "D"))),
    ]
}

/// The snapshot after the split: both hands, the dealer's up card, and `dealer` as given.
fn after_split(dealer: &Value) -> Value {
    json!({"kind": "game_state", "state": {
        "cards": {
            "hand-1/1": [{"rank": "K", "suit": "C"}, {"rank": "9", "suit": "H"}],
            "hand-1/2": [{"rank": "K", "suit": "C"}, {"rank": "8", "suit": "D"}],
            "dealer": [{"rank": "7", "suit": "S"}, null]},
        "dealer": dealer}})
}

#[test]
fn a_split_leaking_the_hole_is_a_leak_the_bj23_probe_missed() {
    let mut stream = split_of_kings();
    stream.push(after_split(
        &json!({"total": 7, "hint": {"rank": "K", "suit": "C", "total": 10}}),
    ));
    stream.push(turned_hole());
    assert!(bj23::passes(&stream), "the BJ-23 probe missed it");
    assert!(probe(&stream).is_err(), "the probe catches it");
}

#[test]
fn a_clean_split_passes_both_probes() {
    let mut stream = split_of_kings();
    stream.push(after_split(&json!({"total": 7})));
    stream.push(turned_hole());
    assert!(bj23::passes(&stream), "the BJ-23 probe passes it");
    assert_eq!(probe(&stream), Ok(()));
}

#[test]
fn a_split_hands_real_draws_of_the_holes_face_still_count() {
    // The parent's draw after the split is a new physical K♣: three are public.
    let mut stream = split_of_kings();
    stream[5] = dealt("hand-1/1", 1, Some(("K", "C")));
    stream.push(json!({"kind": "game_state", "state": {"cards": {
        "hand-1/1": [{"rank": "K", "suit": "C"}, {"rank": "K", "suit": "C"}],
        "hand-1/2": [{"rank": "K", "suit": "C"}, {"rank": "8", "suit": "D"}],
        "dealer": [{"rank": "7", "suit": "S"}, null]}}}));
    stream.push(turned_hole());
    assert_eq!(probe(&stream), Ok(()));
}
