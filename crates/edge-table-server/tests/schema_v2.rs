//! Event schema v2 (seam S2, ADR 0004) leaves American Roulette's stream as it was: the same
//! fixed-seed journey's canonical journal and final snapshot equal the fixture captured
//! under schema v1 once each event's `v` and the snapshot's `schema` are set aside, and the
//! snapshot carries no `game`.
//!
//! The fixture was written by this test (`EDGE_WRITE_FIXTURE=1`) on the commit before the
//! schema changed; it is never rewritten after.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::EVENT_SCHEMA,
    server::{Command, Identity, TableServer},
    transcript::canonical_journal,
};
use serde_json::{json, Value};
use std::path::Path;

const FIXTURE: &str = "fixtures/american-roulette/v1-journey.json";

fn place(target: &str, chips: u32) -> Command {
    Command::Place {
        target: target.into(),
        chips,
    }
}

/// Place, quote, commit, a refused edit, a deposit and a second round, on a fixed seed and
/// a scripted clock.
fn journey() -> (Vec<Value>, Value) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [11; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    for command in [
        Command::OpenTable {
            game: "american-roulette".into(),
        },
        Command::SelectChip { value: 100 },
        place("straight-17", 1),
        place("red", 2),
        Command::Quote,
        Command::Commit { quote_id: None },
        place("no-such-target", 1),
        Command::Deposit { amount: 500 },
        place("red", 1),
        Command::Commit { quote_id: None },
    ] {
        clock.advance(3);
        server.execute("journey", command);
    }
    let journal = canonical_journal(server.transcript());
    let snapshot = serde_json::to_value(server.snapshot()).unwrap_or_default();
    (journal, snapshot)
}

/// The journal with each event's `v` removed, and the snapshot without `schema`.
fn unversioned(journal: &[Value], snapshot: &Value) -> Value {
    let mut journal = journal.to_vec();
    for entry in &mut journal {
        if let Some(events) = entry["events"].as_array_mut() {
            for event in events {
                if let Some(map) = event.as_object_mut() {
                    map.remove("v");
                }
            }
        }
    }
    let mut snapshot = snapshot.clone();
    if let Some(map) = snapshot.as_object_mut() {
        map.remove("schema");
    }
    json!({ "journal": journal, "snapshot": snapshot })
}

#[test]
fn american_roulette_differs_from_schema_v1_only_in_its_version() {
    let (journal, snapshot) = journey();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
    let now = unversioned(&journal, &snapshot);
    if std::env::var_os("EDGE_WRITE_FIXTURE").is_some() {
        let text = serde_json::to_string_pretty(&now).unwrap_or_default() + "\n";
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("write fixture: {e}"));
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("fixture: {e}"));
    let fixture: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("fixture json: {e}"));
    assert_eq!(now, fixture, "American Roulette's stream moved beyond `v`");
    let events: Vec<&Value> = journal
        .iter()
        .flat_map(|entry| entry["events"].as_array().into_iter().flatten())
        .collect();
    assert!(!events.is_empty());
    for event in events {
        assert_eq!(event["v"], json!(EVENT_SCHEMA), "{event}");
    }
    assert_eq!(snapshot["schema"], json!(EVENT_SCHEMA));
    assert!(snapshot.get("game").is_none(), "{snapshot}");
}
