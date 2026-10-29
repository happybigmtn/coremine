//! LB-12: the table notes' figures, served inside this table's own `game_state` (CR-LB6 asks
//! for a `TableInfo` field; until then the slot serves them here, as ADR LB-0001's amendment
//! records). The browser reads every number of its notes page from this object, so the
//! expected values below are the authored rules as the spec and guide copy state them
//! (`src/lightning_baccarat/rules.rs`), not recomputed the way the module computes them.
use edge_table_server::{
    game::GameModule, games::lightning_baccarat::module::LightningBaccarat, seat::Step,
};
use serde_json::{json, Value};

fn opening_state() -> Value {
    let mut table = LightningBaccarat::new(7);
    table
        .opening()
        .into_iter()
        .find_map(|step| match step {
            Step::GameState { state, .. } => Some(state),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("the opening carries a game_state"))
}

#[test]
fn the_opening_game_state_carries_the_notes_figures_from_the_rules() {
    let notes = opening_state()["notes"].clone();
    assert_eq!(
        notes,
        json!({
            "fee_divisor": 5,
            "stake_quantum": 100,
            "shoe_decks": 8,
            "profit_cap": 50_000_000,
            "late_shoe": {"cards": 312, "pair_share_divisor": 5},
            "selection": {
                "model": "lightning-baccarat/authored-v3",
                "counts": [[1, 26], [2, 22], [3, 20], [4, 18], [5, 14]],
                "charges": [[2, 26], [3, 22], [4, 20], [5, 18], [8, 14]],
            },
            "runs": "Runs unavailable · rounds share a shoe",
            "targets": [
                {"id": "player", "name": "Player", "limit": 200_000, "principal": 100, "profit": 100, "scope": "hand", "max_charge": 512},
                {"id": "banker", "name": "Banker", "limit": 200_000, "principal": 95, "profit": 100, "scope": "hand", "max_charge": 512},
                {"id": "tie", "name": "Tie", "limit": 25_000, "principal": 100, "profit": 500, "scope": "both_hands", "max_charge": null},
                {"id": "player_pair", "name": "Player Pair", "limit": 50_000, "principal": 100, "profit": 900, "scope": "first_two", "max_charge": 64},
                {"id": "banker_pair", "name": "Banker Pair", "limit": 50_000, "principal": 100, "profit": 900, "scope": "first_two", "max_charge": 64},
            ],
        })
    );
}

/// The browser's fixture (`web/src/games/lightning-baccarat/fixtures/notes.json`), which its
/// unit tests and journeys read as the server's object, is the served object.
#[test]
fn the_browser_fixture_is_the_served_object() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/lightning-baccarat/fixtures/notes.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("{}: {e}", path.display()));
    let fixture: Value = serde_json::from_str(&text).unwrap_or_default();
    assert_eq!(fixture, opening_state()["notes"]);
}

#[test]
fn the_betting_shape_keeps_its_fields_beside_the_notes() {
    let state = opening_state();
    assert_eq!(state["charged"], json!([]));
    assert_eq!(state["late_shoe"], false);
}

mod support;
use support::{serve_with, state_dir, Client};

#[test]
fn every_game_state_of_a_coup_and_the_snapshot_carry_the_same_notes() {
    let dir = state_dir("lightning-baccarat-notes");
    let server = serve_with(&dir, &[]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": "lightning-baccarat"}));
    let notes = opened["state"]["game"]["notes"].clone();
    assert_eq!(notes["fee_divisor"], 5, "{opened}");
    client.call("select_chip", &json!({"value": 100}));
    client.call("place", &json!({"target": "player", "chips": 1}));
    let quoted = client.call("quote", &json!({}));
    let quote_id = quoted["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let committed = client.call("commit", &json!({"quote_id": quote_id}));
    let states: Vec<&Value> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "game_state")
        .collect();
    assert_eq!(states.len(), 2, "{committed}");
    for state in states {
        assert_eq!(state["state"]["notes"], notes);
    }
    assert_eq!(committed["state"]["game"]["notes"], notes);
}
