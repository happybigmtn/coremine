//! DT-02's walking skeleton through the real binary and its MCP stdio proxy.
//! The public stream must account for the same hand and balance as the Rust economy.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::path::Path;
use support::{journal, journal_available, serve, serve_with, state_dir, Client};

const GAME: &str = "dragon-tiger";

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events are an array: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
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
    let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
        .unwrap_or_else(|error| unreachable!("public events: {error}: {stream}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        reply["state"],
        "the served state must fold from the public stream after {tool}"
    );
    reply
}

#[test]
fn an_agent_opens_places_quotes_and_reads_one_accounted_hand() {
    let dir = state_dir("dragon-tiger-mcp-hand");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let listing = client.call("list_tables", &json!({}));
    let table = listing["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|table| table["game"] == GAME))
        .unwrap_or_else(|| unreachable!("Dragon Tiger is listed: {listing}"));
    assert_eq!(table["available"], true, "{table}");
    assert_eq!(table["name"], "Meridian Dragon Tiger");
    assert_eq!(table["projection"]["available"], false);
    assert_eq!(table["runs"]["available"], false);

    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert_eq!(
        kinds(&opened["events"]),
        ["table_opened", "shoe", "game_state"]
    );
    assert_eq!(opened["events"][0]["table"]["unit"]["atomic_per_unit"], 100);
    assert_eq!(opened["state"]["shoe"]["shoe"], 1);
    assert_eq!(opened["state"]["shoe"]["decks"], 8);
    assert_eq!(opened["state"]["shoe"]["burned"], 0);
    assert_eq!(opened["state"]["shoe"]["dealt"], 0);
    assert_eq!(opened["state"]["shoe"]["remaining"], 416);
    let start = journal_available(&dir);
    assert_eq!(opened["state"]["balance"], start);

    step(&mut client, "select_chip", &json!({"value": 100}));
    let before = journal(&dir).0.len();
    for target in ["dragon", "tie", "suited_tie"] {
        let placed = step(&mut client, "place", &json!({"target": target, "chips": 1}));
        assert!(placed["ok"].is_object(), "{placed}");
    }
    assert_eq!(journal(&dir).0.len(), before, "edits do not journal money");
    let quoted = step(&mut client, "quote", &json!({}));
    assert_eq!(quoted["ok"]["quote"]["admissibility"], json!({"ok": true}));
    let quote_id = quoted["ok"]["quote"]["quote_id"].clone();
    let committed = step(&mut client, "commit", &json!({"quote_id": quote_id}));
    assert!(committed["ok"].is_object(), "{committed}");
    let gross = assert_accounted_hand(&committed);
    assert_eq!(committed["state"]["balance"], journal_available(&dir));
    assert_eq!(journal_available(&dir), start - 300 + gross);
}

fn assert_accounted_hand(committed: &Value) -> i64 {
    let order = kinds(&committed["events"]);
    assert_eq!(order[..2], ["committed", "accepted"]);
    // The hand closes with the next hand's compose disclosures (DT-04), after its shoe.
    assert_eq!(
        order.last().map(String::as_str),
        Some("game_state"),
        "{order:?}"
    );
    let dealt = events_of(committed, "dealt");
    assert_eq!(dealt.len(), 2);
    assert_eq!(dealt[0]["spot"], "dragon");
    assert_eq!(dealt[1]["spot"], "tiger");
    assert!(dealt.iter().all(|event| event["card"].is_null()));
    let turned = events_of(committed, "turned");
    assert_eq!(turned.len(), 2);
    assert_eq!(turned[0]["spot"], "dragon");
    assert_eq!(turned[1]["spot"], "tiger");
    assert!(turned.iter().all(|event| event["index"] == 0));
    let stamps: Vec<u64> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["reveal_at"].as_u64())
        .collect();
    assert_eq!(
        stamps.len(),
        7,
        "two deals, two turns, outcome, shoe and the next hand's disclosures: {committed}"
    );
    assert!(
        stamps.windows(2).all(|pair| pair[0] <= pair[1]),
        "{stamps:?}"
    );

    let outcomes = events_of(committed, "outcome_determined");
    assert_eq!(outcomes.len(), 1);
    let outcome = outcomes[0];
    assert_eq!(outcome["outcome"]["shoe"], 1);
    assert_eq!(outcome["outcome"]["hand"], 1);
    assert_eq!(outcome["outcome"]["dragon"], turned[0]["card"]);
    assert_eq!(outcome["outcome"]["tiger"], turned[1]["card"]);
    assert_eq!(
        committed["state"]["cards"]["dragon"],
        json!([turned[0]["card"]])
    );
    assert_eq!(
        committed["state"]["cards"]["tiger"],
        json!([turned[1]["card"]])
    );
    let rows = outcome["outcome"]["settlement"]
        .as_array()
        .unwrap_or_else(|| unreachable!("settlement rows: {outcome}"));
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert!(
            ["dragon", "tie", "suited_tie"].contains(&row["target"].as_str().unwrap_or_default())
        );
        assert!(["win", "half_back", "lost"].contains(&row["kind"].as_str().unwrap_or_default()));
        assert_eq!(row["stake"], 100);
        assert_eq!(
            outcome["returns"][row["target"].as_str().unwrap_or_default()],
            row["gross"]
        );
    }
    let gross: i64 = rows.iter().filter_map(|row| row["gross"].as_i64()).sum();
    assert_eq!(
        outcome["outcome"]["total"],
        json!({"stake": 300, "gross": gross, "net": gross - 300})
    );
    let settled = events_of(committed, "settled");
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0]["gross"], gross);
    assert_eq!(settled[0]["net"], gross - 300);
    assert_eq!(events_of(committed, "credited").len(), 1);
    assert_eq!(events_of(committed, "shoe").len(), 1);
    assert_eq!(
        order[order.len() - 5..],
        [
            "outcome_determined",
            "settled",
            "credited",
            "shoe",
            "game_state"
        ]
    );
    assert_eq!(committed["state"]["shoe"]["remaining"], 414);
    gross
}

/// The same identity leaves and reopens twice; REBET must restore the receipt's book.
fn continuing_script(client: &mut Client) -> Value {
    step(client, "open_table", &json!({"game": GAME}));
    step(client, "select_chip", &json!({"value": 100}));
    step(client, "place", &json!({"target": "dragon", "chips": 5}));
    step(client, "place", &json!({"target": "tie", "chips": 1}));
    let mut played = step(client, "commit", &json!({}));
    assert!(played["ok"].is_object(), "{played}");
    for hand in 2..=3 {
        let shoe = played["state"]["shoe"].clone();
        let reopened = step(client, "open_table", &json!({"game": GAME}));
        assert_eq!(
            kinds(&reopened["events"]),
            ["table_opened", "shoe", "game_state"]
        );
        assert_eq!(reopened["state"]["shoe"], shoe, "reopen must keep the shoe");
        let rebet = step(client, "rebet", &json!({}));
        assert_eq!(rebet["state"]["book"], json!({"dragon": 500, "tie": 100}));
        played = step(client, "commit", &json!({}));
        assert!(played["ok"].is_object(), "{played}");
        assert_eq!(
            events_of(&played, "outcome_determined")[0]["outcome"]["hand"],
            hand
        );
        assert_eq!(played["state"]["shoe"]["remaining"], 416 - 2 * hand);
    }
    played
}

fn seed_file(dir: &Path, byte: u8) -> (std::path::PathBuf, [u8; 32]) {
    use std::fmt::Write as _;
    let seed = [byte; 32];
    let hex = seed.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    });
    let path = dir.with_extension("seed");
    std::fs::write(&path, hex).unwrap_or_else(|error| unreachable!("seed file: {error}"));
    (path, seed)
}

#[test]
fn a_transcript_with_two_reopens_replays_the_same_snapshot_and_economy_journal() {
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
    let served = continuing_script(&mut client)["state"].clone();
    drop(client);
    drop(server);

    let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
        .unwrap_or_else(|error| unreachable!("transcript: {error}"));
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|error| unreachable!("transcript parse: {error}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let mut ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|error| unreachable!("ledger: {error}"));
    if let Some(amount) = header.house_donation {
        ledger = ledger
            .with_house_donation(Cents(amount))
            .unwrap_or_else(|error| unreachable!("donation: {error}"));
    }
    let journal_handle = ledger.journal_handle();
    let seated = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|error| unreachable!("seat: {error}"));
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
        .unwrap_or_else(|error| unreachable!("replay: {error}"));
    assert_eq!(
        journal_handle.envelopes(),
        journal(&dir).0,
        "the same economy journal"
    );
    assert_eq!(
        serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
        served
    );
    assert_eq!(served["shoe"]["dealt"], 6);
}

#[test]
fn two_servers_on_one_seed_deal_the_same_cards_and_shoes_across_reopens() {
    use edge_table_server::transcript;
    let mut runs = Vec::new();
    for name in ["dragon-tiger-mcp-seed-a", "dragon-tiger-mcp-seed-b"] {
        let dir = state_dir(name);
        let (seed_path, _) = seed_file(&dir, 0x6e);
        let server = serve_with(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let played = continuing_script(&mut client);
        let stream = client.call("events", &json!({"since": 0}));
        let cards_and_shoes: Vec<Value> = stream["events"]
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
        assert!(!cards_and_shoes.is_empty());
        drop(client);
        drop(server);
        let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
            .unwrap_or_else(|error| unreachable!("transcript: {error}"));
        let (_, records) = transcript::parse(&text)
            .unwrap_or_else(|error| unreachable!("transcript parse: {error}"));
        runs.push((
            played["state"]["shoe"].clone(),
            cards_and_shoes,
            transcript::canonical_journal(&records),
        ));
    }
    assert_eq!(
        runs[0], runs[1],
        "the same shoe, public cards and canonical journal"
    );
}

#[test]
fn listing_explains_the_shared_shoe_and_current_core_refusals_write_no_money() {
    use craps_terminal::economy::run_pricing::UnavailableReason;
    let dir = state_dir("dragon-tiger-mcp-refused");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let listing = client.call("list_tables", &json!({}));
    let table = listing["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|table| table["game"] == GAME))
        .unwrap_or_else(|| unreachable!("listed: {listing}"));
    for capability in ["projection", "runs"] {
        assert_eq!(table[capability]["available"], false);
        assert_eq!(
            table[capability]["reason"],
            UnavailableReason::SharedShoe.message()
        );
    }
    step(&mut client, "open_table", &json!({"game": GAME}));
    step(&mut client, "select_chip", &json!({"value": 100}));
    let placed = step(
        &mut client,
        "place",
        &json!({"target": "dragon", "chips": 1}),
    );
    let before = journal(&dir).0;
    let shoe = placed["state"]["shoe"].clone();
    let book = placed["state"]["book"].clone();

    let projected = step(&mut client, "project", &json!({"runs": 100}));
    assert!(projected["refused"].is_object(), "{projected}");
    let ultra = step(&mut client, "set_rate", &json!({"rate": "ultra"}));
    assert_eq!(ultra["refused"]["rule"], "rate_unavailable");
    // The listing's Runs reason, served whole (spec "Projection, Runs and Ultra"; S3 R4,
    // shared-server reconcile ca9c784).
    assert_eq!(
        ultra["refused"]["reason"],
        "Runs unavailable · rounds share a shoe"
    );
    let unknown = step(
        &mut client,
        "place",
        &json!({"target": "banker", "chips": 1}),
    );
    assert_eq!(unknown["refused"]["rule"], "unknown_target");
    assert_eq!(kinds(&projected["events"]), Vec::<String>::new());
    for reply in [&ultra, &unknown] {
        assert_eq!(kinds(&reply["events"]), ["refused"]);
    }
    for reply in [&projected, &ultra, &unknown] {
        assert_eq!(reply["state"]["book"], book);
        assert_eq!(reply["state"]["shoe"], shoe);
    }
    assert_eq!(
        journal(&dir).0,
        before,
        "refusals never write economy events"
    );
}

/// Public objects may name committed cards, never a private shoe continuation or seed.
fn assert_redacted(value: &Value, known: &std::collections::BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for field in [
                "origin_seed",
                "generation",
                "dragon_continuation",
                "continuation",
                "quote_shoe",
                "before",
                "after",
                "seed",
            ] {
                assert!(!map.contains_key(field), "private field {field}: {value}");
            }
            if map.contains_key("rank") && map.contains_key("suit") {
                assert!(
                    known.contains(&value.to_string()),
                    "uncommitted card: {value}"
                );
            }
            for child in map.values() {
                assert_redacted(child, known);
            }
        }
        Value::Array(values) => {
            for value in values {
                assert_redacted(value, known);
            }
        }
        _ => {}
    }
}

fn get(server: &support::Server, path: &str) -> edge_table_server::http::Message {
    use edge_table_server::http;
    use std::{io::BufReader, net::TcpStream, time::Duration};
    let authority = support::socket::authority(&server.url);
    let mut stream = TcpStream::connect(&authority)
        .unwrap_or_else(|error| unreachable!("HTTP connect: {error}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap_or_else(|error| unreachable!("HTTP timeout: {error}"));
    http::request(&mut stream, "GET", path, &[("Host", &authority)], b"")
        .unwrap_or_else(|error| unreachable!("HTTP request: {error}"));
    http::read(&mut BufReader::new(stream))
        .unwrap_or_else(|error| unreachable!("HTTP read: {error}"))
        .unwrap_or_else(|| unreachable!("HTTP response"))
}

fn assert_private_http_routes(server: &support::Server) {
    // Exercise the actual HTTP boundary: ledger exports and seed files are not assets.
    for path in ["/", "/assets/probe.js"] {
        let response = get(server, path);
        assert_eq!(response.first, "200", "{path}");
        let text = String::from_utf8(response.body)
            .unwrap_or_else(|error| unreachable!("served text: {error}"));
        assert!(!text.contains("continuation"));
        assert!(!text.contains("origin_seed"));
        assert!(!text.contains(&"67".repeat(32)));
    }
    for path in [
        "/journal.jsonl",
        "/transcript.jsonl",
        "/wallet.jsonl",
        "/token",
        "/seed",
        "/../journal.jsonl",
        "/%2e%2e/journal.jsonl",
    ] {
        let response = get(server, path);
        assert_ne!(response.first, "200", "private route {path}");
        assert!(!String::from_utf8_lossy(&response.body).contains("dragon_continuation"));
    }
}

/// Rate refusals are unrecorded and do not execute the command. Retry only that value,
/// waiting the server's advertised interval, with a bound on malformed or stuck servers.
fn call_respecting_rate_limit(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    for _ in 0..20 {
        let reply = client.call(tool, arguments);
        if reply["refused"]["rule"] != "rate_limit" {
            return reply;
        }
        assert_eq!(
            reply["events"],
            json!([]),
            "a rate refusal cannot execute {tool}"
        );
        let wait_ms = reply["refused"]["reason"]
            .as_str()
            .and_then(|reason| reason.rsplit_once("retry in "))
            .and_then(|(_, wait)| wait.strip_suffix(" ms"))
            .and_then(|wait| wait.parse::<u64>().ok())
            .unwrap_or_else(|| unreachable!("rate refusal has its retry delay: {reply}"));
        assert!(
            (1..=1000).contains(&wait_ms),
            "bounded advertised wait: {reply}"
        );
        std::thread::sleep(std::time::Duration::from_millis(wait_ms + 1));
    }
    unreachable!("{tool} remained rate limited after twenty advertised waits")
}

// Red on the `Exact::decimal` overflow (hooks.rs, shared), held by S27 item 5: see seam/issues/27-s21-follow-ups-prices-and-fees.md; not this slot's.
#[test]
fn five_hundred_real_binary_hands_keep_transcript_audit_and_served_files_private() {
    use craps_terminal::dragon_tiger::rules::Table;
    use edge_table_server::{backend::local::DEVELOPMENT, cards::CardFamily, seat::table_seed};
    use std::collections::BTreeSet;

    let dir = state_dir("dragon-tiger-mcp-public-exports");
    let (seed_path, seed) = seed_file(&dir, 0x67);
    let web_dir = dir.join("web");
    std::fs::create_dir_all(web_dir.join("assets"))
        .unwrap_or_else(|error| unreachable!("web fixture: {error}"));
    for (path, body) in [
        (
            "index.html",
            "<!doctype html><script src='/assets/probe.js'></script>",
        ),
        ("assets/probe.js", "export const probe = true;"),
    ] {
        std::fs::write(web_dir.join(path), body)
            .unwrap_or_else(|error| unreachable!("web fixture: {error}"));
    }
    let server = serve_with(
        &dir,
        &[
            "--seed-file",
            seed_path.to_str().unwrap_or_default(),
            "--web-dir",
            web_dir.to_str().unwrap_or_default(),
        ],
    );
    let mut client = Client::connect(&server);
    let mut known = BTreeSet::new();
    let mut twin = Table::new(table_seed(&seed, DEVELOPMENT, GAME, 0));
    let opened = call_respecting_rate_limit(&mut client, "open_table", &json!({"game": GAME}));
    assert_redacted(&opened, &known);
    call_respecting_rate_limit(&mut client, "select_chip", &json!({"value": 100}));
    for hand in 0..500 {
        if hand == 250 {
            let reopened =
                call_respecting_rate_limit(&mut client, "open_table", &json!({"game": GAME}));
            assert_redacted(&reopened, &known);
            assert_eq!(reopened["state"]["shoe"]["shoe"], 2);
            call_respecting_rate_limit(&mut client, "select_chip", &json!({"value": 100}));
        }
        for target in ["dragon", "tiger"] {
            let placed = call_respecting_rate_limit(
                &mut client,
                "place",
                &json!({"target": target, "chips": 1}),
            );
            assert!(placed["ok"].is_object(), "{placed}");
            assert_redacted(&placed, &known);
        }
        let prepared = twin
            .prepare_continuation()
            .unwrap_or_else(|error| unreachable!("Rust shoe: {error}"));
        let round = prepared.round();
        let played = call_respecting_rate_limit(&mut client, "commit", &json!({}));
        assert!(played["ok"].is_object(), "{played}");
        for event in played["events"].as_array().into_iter().flatten() {
            if event["kind"] == "committed" {
                for card in [round.dragon, round.tiger] {
                    known.insert(
                        json!(CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS.card(card.rank, card.suit))
                            .to_string(),
                    );
                }
            }
            assert_redacted(event, &known);
        }
        assert_redacted(&played, &known);
        twin.install_continuation(&prepared)
            .unwrap_or_else(|error| unreachable!("Rust shoe install: {error}"));
        if hand == 207 {
            assert_eq!(played["state"]["shoe"]["shoe"], 2);
            assert_eq!(played["state"]["shoe"]["remaining"], 416);
        }
    }

    assert_private_http_routes(&server);
    drop(client);
    drop(server);

    assert_private_transcript_and_audit(&dir, &seed);
}

fn assert_private_transcript_and_audit(dir: &Path, seed: &[u8; 32]) {
    use craps_terminal::dragon_tiger::rules::Table;
    use edge_table_server::{
        backend::local::DEVELOPMENT, cards::CardFamily, seat::table_seed, transcript,
    };
    use std::collections::BTreeSet;
    let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
        .unwrap_or_else(|error| unreachable!("transcript: {error}"));
    assert!(!text.contains(&"67".repeat(32)), "master seed is private");
    let (_, records) =
        transcript::parse(&text).unwrap_or_else(|error| unreachable!("transcript: {error}"));
    let mut recorded = BTreeSet::new();
    let mut replay = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    let mut committed = 0;
    for record in &records {
        assert_redacted(&json!(record.command), &recorded);
        for event in &record.events {
            let value = json!(event);
            if value["kind"] == "committed" {
                committed += 1;
                let prepared = replay
                    .prepare_continuation()
                    .unwrap_or_else(|error| unreachable!("transcript shoe: {error}"));
                let round = prepared.round();
                for card in [round.dragon, round.tiger] {
                    recorded.insert(
                        json!(CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS.card(card.rank, card.suit))
                            .to_string(),
                    );
                }
                replay
                    .install_continuation(&prepared)
                    .unwrap_or_else(|error| unreachable!("transcript install: {error}"));
            }
            assert_redacted(&value, &recorded);
        }
        assert_redacted(&json!(record.outcome), &recorded);
    }
    assert_eq!(committed, 500);

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["audit", "--state-dir"])
        .arg(dir)
        .output()
        .unwrap_or_else(|error| unreachable!("audit command: {error}"));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let audit: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| unreachable!("audit JSON: {error}"));
    assert_redacted(&audit, &recorded);
    assert_eq!(audit["available"], journal_available(dir));
    assert_eq!(audit["settlements"].as_array().map(Vec::len), Some(500));
    assert_eq!(
        audit["canonical_journal"],
        json!(transcript::canonical_journal(&records))
    );
}
