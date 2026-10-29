//! Real Normal coups for the browser's theme conformance runner (LB-15): the Table Server deals
//! them on the local ledger through its own interface, and the web fixture
//! `fixtures/normal-coups.json` is these coups exactly, with the Commit at 0 and every stamp in
//! ms after it (`LB_BLESS_CADENCE=1` rewrites it). The Turbo coups are LB-09's
//! (`lightning_baccarat_turbo.rs`).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const GAME: &str = "lightning-baccarat";

fn server(seed: u8) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let opened = server
        .execute("test", Command::OpenTable { game: GAME.into() })
        .to_json();
    assert!(opened["ok"].is_object(), "{opened}");
    server
}

fn place(server: &mut TableServer, target: &str, chips: u32) -> Value {
    server
        .execute(
            "test",
            Command::Place {
                target: target.into(),
                chips,
            },
        )
        .to_json()
}

fn commit(server: &mut TableServer) -> Vec<Value> {
    let reply = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    reply["events"].as_array().cloned().unwrap_or_default()
}

/// A coup's reveal as the browser's planner reads it: its `committed`, charged cards, cards and
/// outcome, the Commit at 0 and every stamp in ms after it.
fn reveal_of(events: &[Value]) -> Value {
    let at = events
        .iter()
        .find(|e| e["kind"] == "committed")
        .and_then(|e| e["at"].as_u64())
        .unwrap_or_default();
    let kinds = [
        "committed",
        "game_state",
        "dealt",
        "turned",
        "outcome_determined",
    ];
    Value::Array(
        events
            .iter()
            .filter(|e| kinds.iter().any(|k| e["kind"] == *k))
            .map(|e| {
                let mut e = e.clone();
                if let Some(map) = e.as_object_mut() {
                    map.remove("seq");
                    if map.contains_key("at") {
                        map.insert("at".into(), 0.into());
                    }
                    if let Some(r) = map.get("reveal_at").and_then(Value::as_u64) {
                        map.insert("reveal_at".into(), (r - at).into());
                    }
                }
                e
            })
            .collect(),
    )
}

#[test]
fn the_web_fixture_is_real_normal_coups_with_thirds_and_arcs() {
    let mut server = server(11);
    let mut coups = Vec::new();
    for coup in 0..16 {
        let target = if coup % 2 == 0 { "player" } else { "banker" };
        assert!(place(&mut server, target, 1)["ok"].is_object(), "coup {coup}");
        let events = commit(&mut server);
        assert!(
            events.iter().any(|e| e["kind"] == "outcome_determined"),
            "coup {coup}: {events:?}"
        );
        coups.push(reveal_of(&events));
    }
    let text = serde_json::to_string(&coups).unwrap_or_default();
    assert!(text.contains("\"arcs\":[{"), "no coup with an arc");
    let coups = Value::Array(coups);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/lightning-baccarat/fixtures/normal-coups.json");
    if std::env::var_os("LB_BLESS_CADENCE").is_some() {
        let text = serde_json::to_string_pretty(&coups).unwrap_or_default() + "\n";
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let fixture: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    assert_eq!(
        fixture,
        coups,
        "{} differs from the served Normal coups",
        path.display()
    );
}
