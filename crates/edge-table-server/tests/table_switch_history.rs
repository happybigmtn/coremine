//! A snapshot's outcomes belong to its open game, including after leaving and returning.
//! The same funded-local journey runs over MCP and the browser's socket, folds every
//! served state from public events, and replays each transcript and economy journal.
mod support;

use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{Draws, GameRegistry},
    protocol::{PublicEvent, Snapshot},
    server::{Identity, TableServer},
    transcript::{self, canonical_journal},
};
use serde_json::{json, Value};
use std::path::Path;
use support::{journal, serve_with, socket::Socket, state_dir, Client};

const SEED: [u8; 32] = [0x41; 32];

/// Find the independent, table-drawn game through its listing, keeping this seam
/// regression independent of game identifiers and titles (the slot boundary).
fn card_table() -> String {
    let games: Vec<String> = GameRegistry::standard()
        .listings()
        .filter(|listing| listing.draws == Draws::Table && listing.projection.available)
        .map(|listing| listing.game.clone())
        .collect();
    assert_eq!(games.len(), 1, "one independent, table-drawn game");
    games[0].clone()
}

fn step(call: &mut impl FnMut(&str, &Value) -> Value, tool: &str, arguments: &Value) -> Value {
    let reply = call(tool, arguments);
    assert!(reply["ok"].is_object(), "{tool}: {}", reply["refused"]);
    let all = call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        reply["state"],
        "fold equals served snapshot after {tool}"
    );
    reply
}

fn journey(mut call: impl FnMut(&str, &Value) -> Value) -> Value {
    let cards = card_table();
    let opened = step(&mut call, "open_table", &json!({"game": cards}));
    assert_eq!(opened["state"]["history"], json!([]));
    step(&mut call, "select_chip", &json!({"value": 1}));
    step(&mut call, "place", &json!({"target": "cards", "chips": 1}));
    let draw = step(&mut call, "commit", &json!({}));
    assert_card_history(&draw["state"]["history"]);

    let reopened = step(&mut call, "open_table", &json!({"game": cards}));
    assert_eq!(reopened["state"]["history"], draw["state"]["history"]);

    let wheel = step(
        &mut call,
        "open_table",
        &json!({"game": "american-roulette"}),
    );
    assert_eq!(wheel["state"]["history"], json!([]));
    step(
        &mut call,
        "select_chip",
        &json!({"value": wheel["state"]["table"]["chips"][0]}),
    );
    step(&mut call, "place", &json!({"target": "red", "chips": 1}));
    let spin = step(&mut call, "commit", &json!({}));
    let history = spin["state"]["history"]
        .as_array()
        .unwrap_or_else(|| unreachable!("history"));
    assert_eq!(history.len(), 1);
    assert!(history[0]["pocket"].is_string(), "{history:?}");
    assert!(history[0].get("balls").is_none(), "{history:?}");
    let reopened = step(
        &mut call,
        "open_table",
        &json!({"game": "american-roulette"}),
    );
    assert_eq!(reopened["state"]["history"], spin["state"]["history"]);

    let returned = step(&mut call, "open_table", &json!({"game": cards}));
    assert_eq!(returned["state"]["history"], json!([]));
    step(&mut call, "select_chip", &json!({"value": 1}));
    step(&mut call, "place", &json!({"target": "cards", "chips": 1}));
    let draw = step(&mut call, "commit", &json!({}));
    assert_card_history(&draw["state"]["history"]);
    draw["state"].clone()
}

fn assert_card_history(history: &Value) {
    let history = history
        .as_array()
        .unwrap_or_else(|| unreachable!("history"));
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["balls"].as_array().map(Vec::len), Some(20));
    assert!(history[0]["gilt"].is_array(), "{history:?}");
    assert!(history[0].get("pocket").is_none(), "{history:?}");
}

fn replay(dir: &Path, served: &Value) -> Vec<Value> {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
        .unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let (header, records) = transcript::parse(&text).unwrap_or_else(|e| unreachable!("parse: {e}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let mut ledger = LocalLedger::development(clock.clone(), SEED)
        .and_then(|ledger| {
            ledger.with_house_donation(Cents(
                header
                    .house_donation
                    .unwrap_or_else(|| unreachable!("funded-local donation recorded")),
            ))
        })
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let journal_handle = ledger.journal_handle();
    let mut server = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut server, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(
        serde_json::to_value(server.snapshot()).unwrap_or_default(),
        *served,
        "replayed snapshot equals served snapshot"
    );
    assert_eq!(journal_handle.envelopes(), journal(dir).0);
    assert_eq!(
        canonical_journal(server.transcript()),
        canonical_journal(&records)
    );
    canonical_journal(&records)
}

#[test]
fn switching_tables_scopes_history_with_mcp_browser_parity_and_replay() {
    let mut canonical = Vec::new();
    for browser in [false, true] {
        let dir = state_dir(if browser { "history-ws" } else { "history-mcp" });
        let seed_path = dir.with_extension("seed");
        std::fs::write(&seed_path, format!("{}\n", "41".repeat(32)))
            .unwrap_or_else(|e| unreachable!("seed: {e}"));
        let server = serve_with(
            &dir,
            &[
                "--funded-local",
                "--seed-file",
                seed_path.to_str().unwrap_or_default(),
            ],
        );
        let served = if browser {
            let mut socket = Socket::connect(&server.url, &dir);
            journey(|tool, arguments| socket.call(tool, arguments))
        } else {
            let mut client = Client::connect(&server);
            journey(|tool, arguments| client.call(tool, arguments))
        };
        drop(server);
        canonical.push(replay(&dir, &served));
    }
    assert!(!canonical[0].is_empty());
    assert_eq!(canonical[0], canonical[1], "browser/MCP journal parity");
}
