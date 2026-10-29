//! DT-02's public journey through the real server and its stdio MCP proxy. The stream,
//! served snapshot and persisted economy journal must describe the same hand.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::path::Path;
use support::{journal, journal_available, serve, serve_with, state_dir, Client};

const GAME: &str = "dragon-tiger";

fn assert_no_private_shoe(value: &Value) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                assert!(
                    ![
                        "origin_seed",
                        "seed",
                        "continuation",
                        "transition",
                        "quote_shoe"
                    ]
                    .contains(&key.as_str()),
                    "private shoe field {key} escaped: {value}"
                );
                assert_no_private_shoe(value);
            }
        }
        Value::Array(items) => items.iter().for_each(assert_no_private_shoe),
        _ => {}
    }
}

fn assert_no_card(value: &Value) {
    match value {
        Value::Object(fields) => {
            assert!(
                !(fields.contains_key("rank") && fields.contains_key("suit")),
                "a card escaped before the first commit: {value}"
            );
            fields.values().for_each(assert_no_card);
        }
        Value::Array(items) => items.iter().for_each(assert_no_card),
        _ => {}
    }
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    let stream = client.call("events", &json!({"since": 0}));
    assert_no_private_shoe(&reply);
    assert_no_private_shoe(&stream);
    if events_of(&stream, "committed").is_empty() {
        assert_no_card(&reply);
        assert_no_card(&stream);
    }
    let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
        .unwrap_or_else(|e| unreachable!("typed stream: {e}: {stream}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        reply["state"],
        "{tool}: the public stream folds to the served snapshot"
    );
    reply
}

fn accepted(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = step(client, tool, arguments);
    assert!(reply["ok"].is_object(), "{tool}: {reply}");
    reply
}

fn open(client: &mut Client) -> Value {
    accepted(client, "open_table", &json!({"game": GAME}))
}

#[test]
fn an_agent_quotes_and_deals_dragon_tie_and_suited_tie() {
    let dir = state_dir("dragon-tiger-mcp-journey");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let tables = accepted(&mut client, "list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|table| table["game"] == GAME))
        .unwrap_or_else(|| unreachable!("Dragon Tiger listing: {tables}"));
    assert_eq!(listing["name"], "Meridian Dragon Tiger");
    assert_eq!(listing["available"], true);
    for offer in ["projection", "runs"] {
        assert_eq!(listing[offer]["available"], false);
        assert_eq!(
            listing[offer]["reason"],
            "Runs unavailable · rounds share a shoe"
        );
    }
    let opened = open(&mut client);
    assert_eq!(opened["events"][0]["table"]["unit"]["atomic_per_unit"], 100);
    let shoe = &opened["state"]["shoe"];
    assert_eq!(shoe["shoe"], 1);
    assert_eq!(shoe["decks"], 8);
    assert_eq!(shoe["remaining"], 416);
    assert_eq!(shoe["dealt"], 0);
    assert_eq!(shoe["burned"], 0);
    assert!(shoe["burn_card"].is_null());
    assert_eq!(shoe["unseen"]["9"]["S"], 8);
    let start = journal_available(&dir);
    let before = journal(&dir).0.len();
    accepted(&mut client, "select_chip", &json!({"value": 100}));
    for target in ["dragon", "tie", "suited_tie"] {
        accepted(&mut client, "place", &json!({"target": target, "chips": 1}));
    }
    let quoted = accepted(&mut client, "quote", &json!({}));
    let before_commit = client.call("events", &json!({"since": 0}));
    assert!(events_of(&before_commit, "dealt").is_empty());
    assert!(events_of(&before_commit, "turned").is_empty());
    assert!(
        quoted["state"]["cards"].is_null()
            || quoted["state"]["cards"]
                .as_object()
                .is_some_and(serde_json::Map::is_empty)
    );
    assert_eq!(
        quoted["state"]["book"],
        json!({"dragon": 100, "tie": 100, "suited_tie": 100})
    );
    assert_eq!(quoted["state"]["balance"], start - 300);
    assert_eq!(quoted["ok"]["quote"]["admissibility"], json!({"ok": true}));
    assert_eq!(
        journal(&dir).0.len(),
        before,
        "edits and reads journal nothing"
    );
    let quote_id = quoted["ok"]["quote"]["quote_id"].clone();
    let committed = accepted(&mut client, "commit", &json!({"quote_id": quote_id}));
    assert_deal_protocol(&committed, &quote_id);
    assert_settlement(&committed, &dir, start);
}

fn assert_deal_protocol(committed: &Value, quote_id: &Value) {
    let kinds: Vec<&str> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "committed",
            "accepted",
            "dealt",
            "turned",
            "dealt",
            "turned",
            "outcome_determined",
            "settled",
            "credited",
            "shoe",
            "game_state"
        ]
    );
    let acceptance = events_of(committed, "accepted")[0];
    assert_eq!(acceptance["quote_id"], *quote_id);
    assert_eq!(acceptance["stake"], 300);
    let dealt = events_of(committed, "dealt");
    let turned = events_of(committed, "turned");
    let outcome = events_of(committed, "outcome_determined")[0];
    for (index, spot) in ["dragon", "tiger"].iter().enumerate() {
        assert_eq!(dealt[index]["spot"], *spot);
        assert_eq!(dealt[index]["index"], 0);
        assert!(dealt[index]["card"].is_null(), "cards land face down");
        assert_eq!(turned[index]["spot"], *spot);
        assert_eq!(turned[index]["index"], 0);
        assert_eq!(outcome["outcome"][*spot], turned[index]["card"]);
        assert_eq!(committed["state"]["cards"][*spot][0], turned[index]["card"]);
    }
    let stamps: Vec<u64> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["reveal_at"].as_u64())
        .collect();
    // Six public beats, and the next hand's compose disclosures at the closing shoe's time (DT-04).
    assert_eq!(stamps.len(), 7);
    assert!(
        stamps.windows(2).all(|pair| pair[0] <= pair[1]),
        "{stamps:?}"
    );
    assert!(stamps[0] >= committed["events"][0]["at"].as_u64().unwrap_or_default());
}

fn assert_settlement(committed: &Value, dir: &Path, start: i64) {
    let outcome = events_of(committed, "outcome_determined")[0];
    assert_eq!(outcome["outcome"]["shoe"], 1);
    assert_eq!(outcome["outcome"]["hand"], 1);
    let rows = outcome["outcome"]["settlement"]
        .as_array()
        .unwrap_or_else(|| unreachable!("rows: {outcome}"));
    assert_eq!(rows.len(), 3);
    let mut gross = 0;
    for target in ["dragon", "tie", "suited_tie"] {
        let row = rows
            .iter()
            .find(|row| row["target"] == target)
            .unwrap_or_else(|| unreachable!("{target}: {outcome}"));
        assert_eq!(row["stake"], 100);
        assert!(["win", "half_back", "lost"].contains(&row["kind"].as_str().unwrap_or_default()));
        assert_eq!(outcome["returns"][target], row["gross"]);
        gross += row["gross"].as_i64().unwrap_or_default();
    }
    assert_eq!(
        outcome["outcome"]["total"],
        json!({"stake": 300, "gross": gross, "net": gross - 300})
    );
    let settled = events_of(committed, "settled")[0];
    assert_eq!(settled["gross"], gross);
    assert_eq!(settled["net"], gross - 300);
    let balance = journal_available(dir);
    assert_eq!(balance, start - 300 + gross);
    assert_eq!(events_of(committed, "credited")[0]["balance"], balance);
    assert_eq!(committed["state"]["balance"], balance);
    assert_eq!(committed["state"]["last_net"], gross - 300);
    assert_eq!(committed["state"]["history"][0], outcome["outcome"]);
    let after = &events_of(committed, "shoe")[0]["view"];
    assert_eq!(after["dealt"], 2);
    assert_eq!(after["remaining"], 414);
    assert_eq!(committed["state"]["shoe"], *after);
    // The hand ends with the next hand's compose disclosures (DT-04): the shoe now runs, so the
    // Suited Tie is served unpriced in EDGE's words.
    let disclosed = &events_of(committed, "game_state")[0]["state"]["compose"];
    assert_eq!(
        disclosed["legs"]["suited_tie"]["text"], "Suited Tie · not priced on a running shoe",
        "{disclosed}"
    );
}

#[test]
fn ultra_names_the_shared_shoe_reason_over_mcp() {
    let dir = state_dir("dragon-tiger-mcp-no-ultra");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    open(&mut client);
    accepted(
        &mut client,
        "place",
        &json!({"target": "dragon", "chips": 2}),
    );
    let before = journal(&dir).0;
    let ultra = step(&mut client, "set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
    // The listing's Runs reason, served whole (S3 R4, shared-server reconcile ca9c784).
    assert_eq!(
        ultra["refused"]["reason"], "Runs unavailable · rounds share a shoe",
        "{ultra}"
    );
    assert_eq!(journal(&dir).0, before);
}

fn seed_file(dir: &Path, byte: u8) -> (std::path::PathBuf, [u8; 32]) {
    let path = dir.with_extension("seed");
    std::fs::write(&path, format!("{byte:02x}").repeat(32))
        .unwrap_or_else(|e| unreachable!("seed: {e}"));
    (path, [byte; 32])
}

/// Reopen twice and use the recovered last book, testing the identity's continuing shoe.
fn script(client: &mut Client) -> Value {
    open(client);
    accepted(client, "select_chip", &json!({"value": 100}));
    accepted(client, "place", &json!({"target": "dragon", "chips": 1}));
    accepted(client, "place", &json!({"target": "tie", "chips": 1}));
    accepted(client, "commit", &json!({}));
    let mut last = Value::Null;
    for hand in 2..=3 {
        let reopened = open(client);
        assert_eq!(reopened["state"]["shoe"]["dealt"], 2 * (hand - 1));
        let repeated = accepted(client, "rebet", &json!({}));
        assert_eq!(
            repeated["state"]["book"],
            json!({"dragon": 100, "tie": 100})
        );
        last = accepted(client, "commit", &json!({}));
        assert_eq!(
            events_of(&last, "outcome_determined")[0]["outcome"]["hand"],
            hand
        );
    }
    last
}

#[test]
fn the_mcp_transcript_replays_to_the_same_snapshot_and_economy_journal() {
    use craps_terminal::economy::{
        clock::{ScriptedClock, UnixTime},
        units::Cents,
    };
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let dir = state_dir("dragon-tiger-mcp-replay");
    let (seed_path, seed) = seed_file(&dir, 0x3b);
    let server = serve_with(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    let served = script(&mut client)["state"].clone();
    drop(client);
    drop(server);
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    for line in text.lines() {
        let value: Value =
            serde_json::from_str(line).unwrap_or_else(|e| unreachable!("transcript JSON: {e}"));
        assert_no_private_shoe(&value);
    }
    let audit =
        edge_table_server::audit::audit(&dir).unwrap_or_else(|e| unreachable!("audit: {e}"));
    assert_no_private_shoe(&audit);
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let mut ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    if let Some(amount) = header.house_donation {
        ledger = ledger
            .with_house_donation(Cents(amount))
            .unwrap_or_else(|e| unreachable!("donation: {e}"));
    }
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let journal_handle = ledger.journal_handle();
    let mut replayed = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(journal_handle.envelopes(), journal(&dir).0);
    assert_eq!(
        serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
        served
    );
    assert_eq!(served["shoe"]["dealt"], 6);
}

#[test]
fn two_servers_on_one_seed_deal_the_same_shoe_across_reopens() {
    use edge_table_server::transcript::{canonical_journal, parse};
    let mut runs = Vec::new();
    for name in ["dragon-tiger-mcp-seed-a", "dragon-tiger-mcp-seed-b"] {
        let dir = state_dir(name);
        let (seed_path, _) = seed_file(&dir, 0x6e);
        let server = serve_with(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let last = script(&mut client);
        drop(client);
        drop(server);
        let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
        let (_, records) = parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
        runs.push((
            canonical_journal(&records),
            last["state"]["shoe"].clone(),
            last["state"]["history"].clone(),
        ));
    }
    assert!(!runs[0].0.is_empty());
    assert_eq!(
        runs[0], runs[1],
        "same commands and seed give the same public hands and canonical journal"
    );
}
