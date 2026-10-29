//! DT-02's real-binary walking skeleton through the MCP stdio proxy. Rules and money
//! remain Rust/economy facts; these checks observe the shared public protocol and journal.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::{journal, journal_available, serve, serve_with, state_dir, Client};

const GAME: &str = "dragon-tiger";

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
    let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {stream}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        reply["state"],
        "fold after {tool} differs from served snapshot: {reply}"
    );
    reply
}

fn accepted(reply: &Value) {
    assert!(reply["ok"].is_object(), "{reply}");
}

fn place(client: &mut Client, target: &str, chips: u32) {
    accepted(&step(
        client,
        "place",
        &json!({"target": target, "chips": chips}),
    ));
}

fn assert_shoe(shoe: &Value, dealt: u64) {
    assert_eq!(shoe["shoe"], 1, "{shoe}");
    assert_eq!(shoe["decks"], 8);
    assert_eq!(shoe["burned"], 0);
    assert_eq!(shoe["burn_card"], Value::Null);
    assert_eq!(shoe["dealt"], dealt);
    assert_eq!(shoe["remaining"], 416 - dealt);
    assert_eq!(shoe["cut_reached"], false);
    let unseen: u64 = shoe["unseen"]
        .as_object()
        .into_iter()
        .flat_map(|ranks| ranks.values())
        .filter_map(Value::as_object)
        .flat_map(|suits| suits.values())
        .filter_map(Value::as_u64)
        .sum();
    assert_eq!(unseen, 416 - dealt, "unseen is the remaining shoe: {shoe}");
}

fn assert_declared_offsets(committed: &Value, cadence: &Value) {
    assert!(cadence["source"]
        .as_str()
        .is_some_and(|source| source.contains("placeholder")));
    let at = events_of(committed, "committed")[0]["at"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("commit timestamp: {committed}"));
    for event in committed["events"].as_array().into_iter().flatten() {
        let kind = event["kind"].as_str().unwrap_or_default();
        let key = match kind {
            "dealt" | "turned" => format!("{kind}_{}", event["spot"].as_str().unwrap_or_default()),
            "outcome_determined" | "shoe" => kind.to_owned(),
            _ => continue,
        };
        let offset = cadence["offsets_ms"][&key]
            .as_u64()
            .unwrap_or_else(|| unreachable!("missing served cadence offset {key}: {cadence}"));
        assert_eq!(event["reveal_at"], at + offset, "{event}");
    }
}

fn assert_committed_hand(committed: &Value, quote_id: &Value) -> i64 {
    let kinds: Vec<&str> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(kinds[..2], ["committed", "accepted"], "{kinds:?}");
    // One game state: the next hand's compose disclosures, at the hand's close (DT-04).
    assert_eq!(events_of(committed, "game_state").len(), 1);
    let admission = events_of(committed, "accepted")[0];
    assert_eq!(admission["stake"], 700);
    assert_eq!(admission["quote_id"], *quote_id);
    let dealt = events_of(committed, "dealt");
    assert_eq!(dealt.len(), 2, "{committed}");
    assert_eq!(dealt[0]["spot"], "dragon");
    assert_eq!(dealt[1]["spot"], "tiger");
    assert!(dealt
        .iter()
        .all(|event| event["index"] == 0 && event["card"].is_null()));
    let turned = events_of(committed, "turned");
    assert_eq!(turned.len(), 2);
    assert_eq!(turned[0]["spot"], "dragon");
    assert_eq!(turned[1]["spot"], "tiger");
    let stamps: Vec<u64> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["reveal_at"].as_u64())
        .collect();
    assert!(stamps.len() >= 5, "{committed}");
    assert!(
        stamps.windows(2).all(|pair| pair[0] <= pair[1]),
        "{stamps:?}"
    );
    let committed_at = committed["events"][0]["at"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("commit timestamp: {committed}"));
    assert!(dealt[0]["reveal_at"]
        .as_u64()
        .is_some_and(|at| at >= committed_at));
    let outcome_event = events_of(committed, "outcome_determined")[0];
    let outcome = &outcome_event["outcome"];
    assert_eq!(outcome["shoe"], 1);
    assert_eq!(outcome["hand"], 1);
    assert_eq!(outcome["dragon"], turned[0]["card"]);
    assert_eq!(outcome["tiger"], turned[1]["card"]);
    assert_eq!(
        committed["state"]["cards"]["dragon"],
        json!([turned[0]["card"].clone()])
    );
    assert_eq!(
        committed["state"]["cards"]["tiger"],
        json!([turned[1]["card"].clone()])
    );
    let rows = outcome["settlement"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{outcome}"));
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert!(
            ["dragon", "tie", "suited_tie"].contains(&row["target"].as_str().unwrap_or_default())
        );
        assert!(["win", "half_back", "lost"].contains(&row["kind"].as_str().unwrap_or_default()));
        assert_eq!(
            outcome_event["returns"][row["target"].as_str().unwrap_or_default()],
            row["gross"]
        );
    }
    let gross: i64 = rows.iter().filter_map(|row| row["gross"].as_i64()).sum();
    assert_eq!(
        outcome["total"],
        json!({"stake": 700, "gross": gross, "net": gross - 700})
    );
    let settled = events_of(committed, "settled")[0];
    assert_eq!(settled["gross"], gross);
    assert_eq!(settled["net"], gross - 700);
    // The next hand's compose disclosures close the hand (DT-04).
    assert_eq!(
        kinds[kinds.len() - 4..],
        ["settled", "credited", "shoe", "game_state"]
    );
    assert_eq!(events_of(committed, "shoe").len(), 1);
    assert_shoe(&events_of(committed, "shoe")[0]["view"], 2);
    assert_shoe(&committed["state"]["shoe"], 2);
    gross
}

#[test]
fn an_agent_opens_quotes_and_deals_dragon_tie_and_suited_tie() {
    let dir = state_dir("dragon-tiger-mcp-hand");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["game"] == GAME))
        .unwrap_or_else(|| unreachable!("listed: {tables}"));
    assert_eq!(listing["available"], true, "{listing}");
    assert_eq!(listing["name"], "Meridian Dragon Tiger");
    assert_eq!(listing["runs"]["available"], false);

    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    accepted(&opened);
    assert_eq!(opened["state"]["table"]["unit"]["atomic_per_unit"], 100);
    assert_eq!(opened["state"]["table"]["backend"], "local");
    assert_eq!(opened["state"]["table"]["roster"]["targets"], 4);
    // The opening serves the compose disclosures once (DT-04).
    assert_eq!(events_of(&opened, "game_state").len(), 1);
    assert_shoe(&opened["state"]["shoe"], 0);
    let start = journal_available(&dir);
    assert_eq!(opened["state"]["balance"], start);
    let before = journal(&dir).0.len();
    accepted(&step(&mut client, "select_chip", &json!({"value": 100})));
    place(&mut client, "dragon", 5);
    place(&mut client, "tie", 1);
    place(&mut client, "suited_tie", 1);
    let quoted = step(&mut client, "quote", &json!({}));
    accepted(&quoted);
    assert_eq!(
        quoted["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{quoted}"
    );
    assert_eq!(quoted["state"]["balance"], start - 700);
    assert_eq!(
        journal(&dir).0.len(),
        before,
        "edits and quotes journal nothing"
    );
    let quote_id = quoted["ok"]["quote"]["quote_id"].clone();
    let committed = step(&mut client, "commit", &json!({"quote_id": quote_id}));
    accepted(&committed);
    assert_declared_offsets(&committed, &opened["state"]["table"]["cadence"]);
    let gross = assert_committed_hand(&committed, &quote_id);
    let balance = journal_available(&dir);
    assert_eq!(balance, start - 700 + gross);
    assert_eq!(events_of(&committed, "credited")[0]["balance"], balance);
    assert_eq!(committed["state"]["balance"], balance);
}

/// DT-02 seam request R4, met by the S4 follow-up for CR-BJ6 §1 (`c0245728`): `project` at a
/// table without a projection is refused with the listing's reason, here the economy's
/// `SharedShoe` Runs reason, under the seam's rule for every such table.
#[test]
fn project_serves_the_shared_shoe_reason_without_journaling() {
    use craps_terminal::economy::run_pricing::UnavailableReason;
    let dir = state_dir("dragon-tiger-mcp-runs");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    accepted(&step(&mut client, "open_table", &json!({"game": GAME})));
    place(&mut client, "dragon", 1);
    let before = journal(&dir).0;
    let projected = step(&mut client, "project", &json!({"runs": 100}));
    assert_eq!(
        projected["refused"]["rule"], "projection_unavailable",
        "{projected}"
    );
    assert_eq!(
        projected["refused"]["reason"],
        UnavailableReason::SharedShoe.message(),
        "{projected}"
    );
    assert_eq!(journal(&dir).0, before, "refusals write no economic events");
}

#[test]
fn ultra_serves_the_shared_shoe_reason_without_journaling() {
    use craps_terminal::economy::run_pricing::UnavailableReason;
    let dir = state_dir("dragon-tiger-mcp-ultra");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    accepted(&step(&mut client, "open_table", &json!({"game": GAME})));
    place(&mut client, "dragon", 1);
    let before = journal(&dir).0;
    let ultra = step(&mut client, "set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable", "{ultra}");
    // The listing's Runs reason, served whole (spec "Projection, Runs and Ultra"; S3 R4,
    // shared-server reconcile ca9c784).
    let why = UnavailableReason::SharedShoe.message();
    assert_eq!(ultra["refused"]["reason"], why, "{ultra}");
    assert_eq!(journal(&dir).0, before, "refusals write no economic events");
}

fn seeded(dir: &Path, byte: u8) -> (PathBuf, [u8; 32]) {
    use std::fmt::Write as _;
    let seed = [byte; 32];
    let encoded = seed.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    });
    let path = dir.with_extension("seed");
    std::fs::write(&path, encoded).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    (path, seed)
}

/// Every open goes through the public seam, so REBET and the next hand must restore
/// the continuing identity shoe rather than drawing a new seed.
fn continuing_script(client: &mut Client) -> Value {
    accepted(&step(client, "open_table", &json!({"game": GAME})));
    accepted(&step(client, "select_chip", &json!({"value": 100})));
    place(client, "dragon", 1);
    accepted(&step(client, "commit", &json!({})));
    let reopened = step(client, "open_table", &json!({"game": GAME}));
    accepted(&reopened);
    assert_shoe(&reopened["state"]["shoe"], 2);
    let repeated = step(client, "rebet", &json!({}));
    accepted(&repeated);
    assert_eq!(repeated["state"]["book"], json!({"dragon": 100}));
    accepted(&step(client, "commit", &json!({})));
    let reopened = step(client, "open_table", &json!({"game": GAME}));
    accepted(&reopened);
    assert_shoe(&reopened["state"]["shoe"], 4);
    place(client, "tiger", 2);
    place(client, "tie", 1);
    let last = step(client, "commit", &json!({}));
    accepted(&last);
    assert_shoe(&last["state"]["shoe"], 6);
    last
}

#[test]
fn transcript_replays_the_continued_shoe_to_the_same_snapshot_and_economy_journal() {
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
    let (seed_path, seed) = seeded(&dir, 0x3b);
    let server = serve_with(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    let served = continuing_script(&mut client)["state"].clone();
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
    assert_eq!(journal_handle.envelopes(), journal(&dir).0);
    assert_eq!(
        serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
        served
    );
}

#[test]
fn twin_servers_on_one_seed_deal_the_same_continued_shoe_and_canonical_journal() {
    use edge_table_server::transcript::{canonical_journal, parse};
    let mut runs = Vec::new();
    for name in ["dragon-tiger-mcp-twin-a", "dragon-tiger-mcp-twin-b"] {
        let dir = state_dir(name);
        let (seed_path, _) = seeded(&dir, 0x6e);
        let server = serve_with(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let last = continuing_script(&mut client);
        let stream = client.call("events", &json!({"since": 0}));
        let cards: Vec<Value> = stream["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|event| event["kind"] == "turned" || event["kind"] == "shoe")
            .map(|event| {
                let mut event = event.clone();
                if let Some(map) = event.as_object_mut() {
                    map.remove("reveal_at");
                }
                event
            })
            .collect();
        assert_eq!(
            cards
                .iter()
                .filter(|event| event["kind"] == "turned")
                .count(),
            6
        );
        drop(client);
        drop(server);
        let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
        let (_, records) = parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
        runs.push((
            cards,
            canonical_journal(&records),
            last["state"]["shoe"].clone(),
        ));
    }
    assert_eq!(
        runs[0], runs[1],
        "same shoe, cards and canonical journal across reopen"
    );
}
