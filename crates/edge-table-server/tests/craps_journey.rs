//! Craps over MCP (seam S5, the game's walking skeleton): an agent drives the real binary
//! through the stdio proxy, rolling dice the table drew from its chance, with a Pass Line that
//! outlives the round. Assertions are on the public stream, the served snapshot (always equal
//! to the fold of the stream) and the economy's own exported journal.
mod support;

use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    protocol::{PublicEvent, Snapshot},
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::{journal, journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "craps";

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == kind)
        .collect()
}

/// Calls `tool` and checks the fold of the whole stream against the served snapshot.
fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    let all = client.call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {all}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        reply["state"],
        "fold of {} events differs from the served snapshot after {tool}",
        events.len()
    );
    reply
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// A fixed development seed beside `dir` (never inside a state directory).
fn seed_file(dir: &Path, byte: u8) -> (PathBuf, [u8; 32]) {
    let seed = [byte; 32];
    let path = dir.with_extension("seed");
    std::fs::write(&path, hex(&seed)).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    (path, seed)
}

fn seeded(name: &str, byte: u8) -> (PathBuf, Server, [u8; 32]) {
    let dir = state_dir(name);
    let (path, seed) = seed_file(&dir, byte);
    let server = serve_with(&dir, &["--seed-file", path.to_str().unwrap_or_default()]);
    (dir, server, seed)
}

/// Rolls and checks the credit against the economy journal.
fn roll(client: &mut Client, dir: &Path) -> Value {
    let rolled = step(client, "commit", &json!({}));
    assert!(rolled["ok"].is_object(), "{rolled}");
    let credited = events_of(&rolled, "credited");
    assert_eq!(credited.len(), 1, "{rolled}");
    let journal = journal_available(dir);
    assert_eq!(credited[0]["balance"], journal, "{rolled}");
    // What is left to place is the journal's balance less the layout's reservations (its
    // stake less what open ledger books already hold).
    let state = &rolled["state"];
    let locked: i64 = state["locked"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| state["book"][t.as_str().unwrap_or_default()].as_i64())
        .sum();
    let reserved = state["total_bet"].as_i64().unwrap_or(0) - locked;
    assert_eq!(state["balance"], journal - reserved, "{rolled}");
    rolled
}

fn dice(reply: &Value) -> Value {
    events_of(reply, "outcome_determined")
        .first()
        .map(|e| e["outcome"]["dice"].clone())
        .unwrap_or_default()
}

#[test]
fn an_agent_plays_a_pass_line_through_its_point_over_mcp() {
    let (dir, server, _) = seeded("craps-journey", 0x05);
    let mut client = Client::connect(&server);
    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert_eq!(opened["state"]["table"]["game"], GAME, "{opened}");
    step(&mut client, "select_chip", &json!({"value": 500}));

    // Pass 5.00; roll until a point (re-placing the Pass if a come-out resolves it).
    let mut point = None;
    for _ in 0..50 {
        let state = client.call("state", &json!({}));
        if state["state"]["book"].get("craps.pass").is_none() {
            let placed = step(
                &mut client,
                "place",
                &json!({"target": "craps.pass", "chips": 1}),
            );
            assert_eq!(placed["state"]["book"]["craps.pass"], 500, "{placed}");
        }
        let rolled = roll(&mut client, &dir);
        if let Some(p) = rolled["state"]["game"]["point"].as_u64() {
            point = Some(p);
            assert_eq!(rolled["state"]["locked"], json!(["craps.pass"]), "{rolled}");
            let carried = events_of(&rolled, "book_changed");
            assert_eq!(carried.len(), 1);
            assert_eq!(carried[0]["command"], "carry");
            break;
        }
    }
    let point = point.unwrap_or_else(|| unreachable!("no point"));

    // The contract is locked: remove refused, the table cannot be left.
    let refused = step(&mut client, "remove", &json!({"target": "craps.pass"}));
    assert_eq!(refused["refused"]["rule"], "contract_locked", "{refused}");
    let leave = step(
        &mut client,
        "open_table",
        &json!({"game": "american-roulette"}),
    );
    assert_eq!(leave["refused"]["rule"], "obligation", "{leave}");
    assert!(
        leave["refused"]["reason"]
            .as_str()
            .is_some_and(|r| r.starts_with(&format!("Pass Line working on {point}"))),
        "{leave}"
    );

    // Odds on it; place 6 (8 when the point is 6) placed, pressed, then taken down.
    let odds = step(
        &mut client,
        "place",
        &json!({"target": "craps.pass.odds", "chips": 1}),
    );
    assert_eq!(odds["state"]["book"]["craps.pass.odds"], 500, "{odds}");
    let number = if point == 6 {
        "craps.win.8"
    } else {
        "craps.win.6"
    };
    step(&mut client, "select_chip", &json!({"value": 100}));
    let placed = step(&mut client, "place", &json!({"target": number, "chips": 6}));
    assert_eq!(placed["state"]["book"][number], 600, "{placed}");
    let pressed = step(&mut client, "place", &json!({"target": number, "chips": 6}));
    assert_eq!(pressed["state"]["book"][number], 1_200, "{pressed}");
    let down = step(&mut client, "remove", &json!({"target": number}));
    assert!(down["state"]["book"].get(number).is_none(), "{down}");

    roll_until_resolved(&mut client, &dir);
    let leave = step(
        &mut client,
        "open_table",
        &json!({"game": "american-roulette"}),
    );
    assert!(leave["ok"].is_object(), "{leave}");
    assert!(server.log().contains("listening"));
}

/// The first `rolls` rolls of a Pass Line kept on the layout.
fn play_passes(client: &mut Client, dir: &Path, rolls: usize) -> Vec<Value> {
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 500}));
    let mut seen = Vec::new();
    for _ in 0..rolls {
        let state = client.call("state", &json!({}));
        if state["state"]["book"].get("craps.pass").is_none() {
            client.call("place", &json!({"target": "craps.pass", "chips": 1}));
        }
        seen.push(dice(&roll(client, dir)));
    }
    seen
}

#[test]
fn two_servers_on_one_seed_roll_the_same_dice_from_table_chance() {
    use edge_table_server::seat::table_seed;
    use rand::{rngs::StdRng, Rng as _, SeedableRng as _};
    let mut rolls = Vec::new();
    let mut seed = [0; 32];
    for name in ["craps-seed-a", "craps-seed-b"] {
        let (dir, server, s) = seeded(name, 0x3c);
        let mut client = Client::connect(&server);
        rolls.push(play_passes(&mut client, &dir, 8));
        seed = s;
    }
    assert_eq!(rolls[0], rolls[1], "the same dice");
    // Table chance is public in its derivation: generation 0 of the development identity at
    // Craps seeds the first opening's dice.
    let mut rng = StdRng::seed_from_u64(table_seed(&seed, DEVELOPMENT, GAME, 0));
    let expected: Vec<Value> = (0..8)
        .map(|_| json!([rng.random_range(1..=6_u8), rng.random_range(1..=6_u8)]))
        .collect();
    assert_eq!(rolls[0], expected);
}

#[test]
fn the_transcript_replays_to_the_same_snapshot_and_journal_with_books_renumbered() {
    use edge_table_server::{
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let (dir, server, seed) = seeded("craps-replay", 0x41);
    let mut client = Client::connect(&server);
    play_passes(&mut client, &dir, 6);
    client.call("place", &json!({"target": "craps.field", "chips": 1}));
    let served = roll(&mut client, &dir)["state"].clone();
    drop(client);
    drop(server);

    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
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
    assert_eq!(
        journal_handle.envelopes(),
        journal(&dir).0,
        "the same journal"
    );
    let snapshot = serde_json::to_value(replayed.snapshot()).unwrap_or_default();
    assert_eq!(snapshot, served, "the same snapshot");

    // The canonical journal renumbers every book, `settled.book_id` included, by first
    // appearance: a settled book is always one an earlier `accepted` introduced.
    let canonical = transcript::canonical_journal(replayed.transcript());
    let mut introduced = Vec::new();
    let mut named = 0;
    for entry in &canonical {
        for event in entry["events"].as_array().into_iter().flatten() {
            match event["kind"].as_str() {
                Some("accepted") => introduced.push(event["book_id"].clone()),
                Some("settled") if !event["book_id"].is_null() => {
                    named += 1;
                    assert!(event["book_id"].is_u64(), "{event}");
                    assert!(introduced.contains(&event["book_id"]), "{event}");
                }
                _ => {}
            }
        }
    }
    assert!(named > 0, "the field roll names its books");
    assert_eq!(introduced.first(), Some(&json!(1)));
}

/// Rolls until the point resolves, with a one-roll field bet every roll: the first roll
/// admits the odds' book; the resolving roll settles the field, the Pass and the odds, each
/// under its own `book_id`.
fn roll_until_resolved(client: &mut Client, dir: &Path) {
    // Roll until the point resolves, with a one-roll field bet every roll.
    let mut odds_book = None;
    let mut pass_and_odds = None;
    for n in 0..80 {
        let field = step(
            client,
            "place",
            &json!({"target": "craps.field", "chips": 1}),
        );
        assert!(field["ok"].is_object(), "{field}");
        let rolled = roll(client, dir);
        let accepted = events_of(&rolled, "accepted");
        let settled = events_of(&rolled, "settled");
        if n == 0 {
            assert_eq!(
                accepted.len(),
                2,
                "the field's book and the odds' book: {rolled}"
            );
            odds_book = Some(accepted[1]["book_id"].clone());
        }
        let field_book = &accepted[0]["book_id"];
        let field_settled = settled.iter().any(|s| {
            &s["book_id"] == field_book || (s.get("book_id").is_none() && settled.len() == 1)
        });
        assert!(
            field_settled,
            "the one-roll bet settles every roll: {rolled}"
        );
        let nets: i64 = settled.iter().filter_map(|s| s["net"].as_i64()).sum();
        assert_eq!(rolled["state"]["last_net"], nets, "{rolled}");
        if rolled["state"]["game"]["point"].is_null() {
            pass_and_odds = Some(rolled);
            break;
        }
        assert_eq!(
            rolled["state"]["locked"],
            json!(["craps.pass", "craps.pass.odds"]),
            "{rolled}"
        );
    }
    let resolved = pass_and_odds.unwrap_or_else(|| unreachable!("the point never resolved"));
    let settled = events_of(&resolved, "settled");
    assert_eq!(
        settled.len(),
        3,
        "field, Pass and odds, each its own book: {resolved}"
    );
    let ids: Vec<&Value> = settled.iter().map(|s| &s["book_id"]).collect();
    assert!(ids.iter().all(|id| id.is_string()), "{resolved}");
    assert!(ids.contains(&&odds_book.unwrap_or_default()), "{resolved}");
    assert_eq!(resolved["state"]["book"], json!({}));
}
