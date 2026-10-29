//! DT-04 (grill Q33, Q34, Q35, C3, C14; seam gaps G7, G8): the module serves its compose
//! disclosures in EDGE's words as its public game state, so the browser shows what is served
//! and computes nothing: an unpriced running-shoe Suited Tie, the "ties earn no EDGE" note of a
//! book holding a tie leg, and admission's warning for a book the house would refuse at the deal.
#![expect(clippy::expect_used)]

use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    game::{GameCommand, GameModule, OpenContext},
    games::dragon_tiger::module::MeridianDragonTiger as DragonTiger,
    protocol::EventBody,
    seat::Step,
};
use serde_json::{json, Value};

const NOW: i64 = 1_792_000_000;
const SEED: [u8; 32] = [73; 32];

fn ledger() -> LocalLedger {
    LocalLedger::development(ScriptedClock::at(UnixTime(NOW)), SEED).expect("local ledger")
}

fn opened(ledger: &LocalLedger) -> DragonTiger {
    let mut game = DragonTiger::new();
    let seat = ledger.seat(DEVELOPMENT).expect("development seat");
    game.open(OpenContext {
        spendable: seat.available(),
        backend: "local".into(),
        unit: ledger.currency(),
        seat: Some(seat),
    });
    game
}

/// The compose state among `events`, if one was published.
fn published(events: &[EventBody]) -> Option<Value> {
    events.iter().rev().find_map(|event| match event {
        EventBody::GameState { state, .. } => Some(state["compose"].clone()),
        _ => None,
    })
}

fn opening_state(game: &mut DragonTiger) -> Value {
    game.opening()
        .into_iter()
        .find_map(|step| match step {
            Step::GameState { state, .. } => Some(state["compose"].clone()),
            _ => None,
        })
        .expect("the opening publishes the compose state")
}

fn edit(game: &mut DragonTiger, command: &GameCommand) -> Vec<EventBody> {
    game.command(command).expect("accepted").events
}

fn chip(game: &mut DragonTiger, value: i64) {
    edit(game, &GameCommand::SelectChip { value });
}

fn place(game: &mut DragonTiger, target: &str) -> Vec<EventBody> {
    edit(
        game,
        &GameCommand::Place {
            target: target.into(),
            chips: 1,
        },
    )
}

/// Plays one hand of a one-unit Dragon book and returns its steps.
fn hand(game: &mut DragonTiger) -> Vec<Step> {
    chip(game, 100);
    place(game, "dragon");
    game.commit().expect("committed");
    game.play().expect("dealt")
}

#[test]
fn a_fresh_shoe_with_an_empty_book_discloses_nothing() {
    let ledger = ledger();
    let mut game = opened(&ledger);
    assert_eq!(
        opening_state(&mut game),
        json!({"legs": {}, "refused": {}, "notes": [], "admission": null})
    );
}

#[test]
fn a_book_holding_a_tie_leg_is_served_the_ties_earn_no_edge_note() {
    let ledger = ledger();
    let mut game = opened(&ledger);
    chip(&mut game, 100);
    let dragon = place(&mut game, "dragon");
    // A Dragon-only book earns: nothing changed, nothing republished.
    assert_eq!(published(&dragon), None);
    let tie = published(&place(&mut game, "tie")).expect("the note is published");
    assert_eq!(
        tie["notes"],
        json!([{"code": "shoe_side_bet", "text": "ties earn no EDGE"}])
    );
    let undone = published(&edit(&mut game, &GameCommand::Undo)).expect("republished");
    assert_eq!(undone["notes"], json!([]));
}

#[test]
fn after_the_first_hand_of_a_shoe_the_suited_tie_is_served_its_disclosure() {
    let ledger = ledger();
    let mut game = opened(&ledger);
    assert_eq!(opening_state(&mut game)["legs"], json!({}));
    let steps = hand(&mut game);
    // The hand's closing steps end with the compose state of the running shoe, at the credit.
    let Some(Step::GameState { state, offset_ms }) = steps.last() else {
        unreachable!("the hand ends with its compose state: {steps:?}");
    };
    assert!(offset_ms.is_some(), "paced with the closing shoe");
    assert_eq!(
        state["compose"]["legs"],
        json!({"suited_tie": {
            "code": "remaining_shoe_law_open",
            "text": "Suited Tie · not priced on a running shoe",
        }})
    );
    assert_eq!(opening_state(&mut game)["legs"], state["compose"]["legs"]);
}

#[test]
fn a_book_past_admissions_room_is_warned_and_the_placement_is_accepted() {
    let ledger = ledger();
    let mut game = opened(&ledger);
    chip(&mut game, 50_000);
    let warned = published(&place(&mut game, "suited_tie")).expect("the warning is published");
    let admission = &warned["admission"];
    assert_eq!(admission["rule"], "A1", "{warned}");
    assert_eq!(
        admission["text"],
        "The house would refuse this book at the deal: A1 single-book profit"
    );
    assert!(admission["live_limit"].as_i64().is_some_and(|l| l > 0));
    let cleared = published(&edit(&mut game, &GameCommand::Clear)).expect("republished");
    assert_eq!(cleared["admission"], Value::Null);
}

#[test]
fn each_target_the_selected_chip_would_be_refused_on_is_served_with_the_tables_words() {
    let ledger = ledger();
    let mut game = opened(&ledger);
    chip(&mut game, 50_000);
    let state = published(&place(&mut game, "suited_tie")).expect("compose state");
    assert_eq!(
        state["refused"]["suited_tie"],
        json!({"rule": "target_limit", "reason": "Suited Tie limit 500.00", "live_limit": 50_000})
    );
    assert_eq!(state["refused"]["dragon"], Value::Null, "{state}");
    // Once the target takes the chip again, its entry goes (the Suited Tie at its limit refuses
    // every chip, so clearing the book is what frees it).
    let cleared = published(&edit(&mut game, &GameCommand::Clear)).expect("republished");
    assert_eq!(cleared["refused"]["suited_tie"], Value::Null, "{cleared}");
}
