//! LJ-04: what the browser's compose and decision surfaces print, served by the module so the
//! browser computes nothing (ADR 0001, G5–G8): the stake each paid decision adds at the decision
//! (brief §4 Decisions: "+5.00, no fee", "Insurance 2:1 · costs 2.50"), and the target quote's
//! payout line ("1:1 · natural 3:2 · covered part ×m", grill Q99).
mod lightning_blackjack_support;

use craps_terminal::blackjack::rules::Phase;
use edge_table_server::server::Command;
use lightning_blackjack_support::*;

fn waits_at(phase: Phase, prefix: u8) -> [u8; 32] {
    seed_where(prefix, |seed| {
        let (mut table, mut lightning) = twin(seed);
        twin_deal(&mut table, &mut lightning, 500);
        table.phase == phase
    })
}

#[test]
fn insurance_names_what_it_adds_at_the_decision() {
    let seed = waits_at(Phase::Insurance, 0x41);
    let mut pair = pair(seed);
    place(&mut pair.human, 500, 1);
    let dealt = deal(&mut pair.human);
    let state = game(&dealt);
    assert_eq!(state["stage"], "insurance", "{state}");
    assert_eq!(state["adds"]["insurance"], 250, "{state}");
    assert!(state["adds"].get("double").is_none(), "{state}");
}

#[test]
fn a_hand_on_its_turn_names_what_double_adds() {
    let seed = waits_at(Phase::Player, 0x42);
    let mut pair = pair(seed);
    place(&mut pair.human, 500, 1);
    let dealt = deal(&mut pair.human);
    let state = game(&dealt);
    assert_eq!(state["stage"], "player", "{state}");
    assert_eq!(state["adds"]["double"], 500, "{state}");
    assert!(state["adds"].get("hit").is_none(), "{state}");
    assert!(state["adds"].get("insurance").is_none(), "{state}");
}

#[test]
fn the_target_quote_serves_the_payout_line() {
    let seed = waits_at(Phase::Player, 0x43);
    let mut pair = pair(seed);
    let quoted = ok(
        &mut pair.human,
        Command::QuoteTarget {
            target: MAIN.into(),
        },
    );
    assert_eq!(
        quoted["ok"]["target"]["payout_line"], "1:1 · natural 3:2",
        "{quoted}"
    );
}

#[test]
fn the_snapshot_publishes_the_peek_only_at_the_insurance_answers_decision() {
    // The browser journey's 3 3 against an ace, with a five in the hole.
    let mut seed = [0x4a; 32];
    seed[0] = 6;
    seed[1] = 0;
    for action in ["insurance", "no_insurance"] {
        let mut pair = pair(seed);
        place(&mut pair.human, 500, 1);
        let opening = deal(&mut pair.human);
        assert_ne!(game(&opening)["peek_no_natural"], true);
        let answered = decide(&mut pair.human, action, "answer");
        assert_eq!(game(&answered)["peek_no_natural"], true, "{answered}");
        let reloaded = ok(&mut pair.human, Command::State);
        assert_eq!(game(&reloaded)["peek_no_natural"], true);
        assert!(pair.human.snapshot().cards["dealer"][1].is_none());
        let split = decide(&mut pair.human, "split", "split");
        assert_ne!(game(&split)["peek_no_natural"], true);
        stand_out(&mut pair.human, split, "finish");
        place(&mut pair.human, 500, 1);
        let next = deal(&mut pair.human);
        assert_ne!(game(&next)["peek_no_natural"], true);
    }
}

/// The stage's `game_state` events with their offsets from the decision's anchor, ms.
fn stamped_states(reply: &serde_json::Value) -> Vec<(i64, serde_json::Value)> {
    let events = reply["events"].as_array().cloned().unwrap_or_default();
    let at = events
        .iter()
        .find(|e| e["kind"] == "decided")
        .and_then(|e| e["at"].as_i64())
        .unwrap_or_else(|| unreachable!("a decided anchor: {reply}"));
    events
        .iter()
        .filter(|e| e["kind"] == "game_state")
        .filter_map(|e| Some((e["reveal_at"].as_i64()? - at, e["state"].clone())))
        .collect()
}

/// When the reply's hole card turns, ms after the decision's anchor.
fn hole_turned(reply: &serde_json::Value) -> Option<i64> {
    let events = reply["events"].as_array().cloned().unwrap_or_default();
    let at = events
        .iter()
        .find(|e| e["kind"] == "decided")
        .and_then(|e| e["at"].as_i64())?;
    events
        .iter()
        .find(|e| e["kind"] == "turned" && e["spot"] == "dealer" && e["index"] == 1)
        .and_then(|e| Some(e["reveal_at"].as_i64()? - at))
}

/// LJ-33 (Codex 5bca5f57 B2): the server publishes the peek's result at the start of the
/// check line's 2000 ms (Normal), so the line stands for the whole interval; the stage's state
/// at its end carries the same fact, and the offers open there. Both answers.
#[test]
fn the_peek_result_is_published_at_the_start_of_the_check_interval() {
    let mut seed = [0x4a; 32];
    seed[0] = 6;
    seed[1] = 0;
    for action in ["insurance", "no_insurance"] {
        let mut pair = pair(seed);
        place(&mut pair.human, 500, 1);
        deal(&mut pair.human);
        let answered = decide(&mut pair.human, action, "answer");
        let states = stamped_states(&answered);
        assert_eq!(states.first().map(|(at, _)| *at), Some(0), "{answered}");
        assert!(
            states
                .iter()
                .all(|(_, state)| state["peek_no_natural"] == true && state["peek_natural"] != true),
            "{states:?}"
        );
        assert_eq!(
            states.last().map(|(at, _)| *at),
            Some(2000),
            "the stage's state at the interval's end: {answered}"
        );
    }
}

/// The dealer-natural branch: an ace up over a ten in the hole. The result ("Dealer has a
/// natural") is published at the start of the check interval, the hole card turns only after
/// the interval and the camera, and every later state of the hand carries the fact.
#[test]
fn a_dealer_natural_found_by_the_peek_is_published_at_the_start_of_the_check_interval() {
    let seed = seed_where(0x4b, |seed| {
        let (mut table, mut lightning) = twin(seed);
        twin_deal(&mut table, &mut lightning, 500);
        table.phase == Phase::Insurance
            && craps_terminal::blackjack::rules::score(&table.dealer).0 == 21
            && table.dealer.len() == 2
    });
    for action in ["insurance", "no_insurance"] {
        let mut pair = pair(seed);
        place(&mut pair.human, 500, 1);
        deal(&mut pair.human);
        let answered = decide(&mut pair.human, action, "answer");
        let states = stamped_states(&answered);
        let in_hand: Vec<&(i64, serde_json::Value)> = states
            .iter()
            .filter(|(_, s)| s["hands"].is_array())
            .collect();
        assert_eq!(in_hand.first().map(|(at, _)| *at), Some(0), "{answered}");
        assert!(
            in_hand
                .iter()
                .all(|(_, state)| state["peek_natural"] == true && state["peek_no_natural"] != true),
            "{in_hand:?}"
        );
        assert!(
            hole_turned(&answered) >= Some(2000),
            "the hole turns after the interval: {answered}"
        );
    }
}
