//! Baccarat's walking skeleton (seam S3; Baccarat ticket 1) over MCP through the stdio proxy
//! on the local ledger: a coup dealt from a shoe of table chance through the table seat. The
//! assertions are on the public stream, the served snapshot and the economy's own journal.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};
use support::{journal, journal_available, serve, serve_with, state_dir, Client};

const GAME: &str = "baccarat";

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events is an array: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The snapshot rebuilt by folding the whole stream equals the one the server served.
fn assert_folds_to_served(client: &mut Client, served: &Value) {
    let reply = client.call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        *served,
        "fold of {} events differs from the served snapshot",
        events.len()
    );
}

/// Calls `tool` and checks the fold of the stream against the served snapshot.
fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    assert_folds_to_served(client, &reply["state"]);
    reply
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

/// The `(spot, index)` of each `dealt` event, in order.
fn deal_order(reply: &Value) -> Vec<(String, u64)> {
    events_of(reply, "dealt")
        .into_iter()
        .map(|event| {
            (
                event["spot"].as_str().unwrap_or_default().to_owned(),
                event["index"].as_u64().unwrap_or(99),
            )
        })
        .collect()
}

/// The order a coup's cards are dealt in: Player, Banker, Player, Banker, then the third cards.
fn assert_deal_order(order: &[(String, u64)]) {
    let first: Vec<(String, u64)> = [("player", 0), ("banker", 0), ("player", 1), ("banker", 1)]
        .iter()
        .map(|(spot, index)| ((*spot).to_owned(), *index))
        .collect();
    assert!(order.len() >= 4 && order.len() <= 6, "{order:?}");
    assert_eq!(order[..4], first[..], "the first four cards alternate");
    for third in &order[4..] {
        assert_eq!(third.1, 2, "a third card: {order:?}");
    }
    if order.len() == 6 {
        assert_eq!(order[4].0, "player", "Player draws first");
        assert_eq!(order[5].0, "banker");
    }
}

/// Every stamp of the reveal, in event order, never goes back.
fn assert_stamps_never_go_back(reply: &Value) {
    let stamps: Vec<u64> = reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["reveal_at"].as_u64())
        .collect();
    assert!(stamps.len() >= 10, "{reply}");
    assert!(stamps.windows(2).all(|w| w[0] <= w[1]), "{stamps:?}");
}

/// The opening shoe: shoe 1, nothing dealt, its face-down burn counted and never shown.
/// Returns the burn count.
fn assert_a_fresh_shoe(shoe: &Value) -> u64 {
    assert_eq!(shoe["shoe"], 1);
    assert_eq!(shoe["decks"], 8);
    assert_eq!(shoe["dealt"], 0);
    assert_eq!(
        shoe["burn_card"],
        Value::Null,
        "classic keeps the indicator unseen"
    );
    assert_eq!(shoe["cut_reached"], false);
    let remaining = shoe["remaining"].as_u64().unwrap_or_default();
    let burned = shoe["burned"].as_u64().unwrap_or_default();
    assert_eq!(remaining + burned, 416, "{shoe}");
    assert!(
        (2..=11).contains(&burned),
        "the indicator and up to ten: {shoe}"
    );
    assert_eq!(shoe["unseen"]["A"]["S"], 8, "the burns stay unseen");

    burned
}

/// The outcome holds the turned cards per spot, as the snapshot's cards do.
fn assert_the_outcome_is_the_turned_cards(committed: &Value, outcome: &Value) {
    let turned = events_of(committed, "turned");
    let mut by_spot: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut ordered: Vec<&&Value> = turned.iter().collect();
    ordered.sort_by_key(|event| event["index"].as_u64());
    for event in ordered {
        by_spot
            .entry(event["spot"].as_str().unwrap_or_default().to_owned())
            .or_default()
            .push(event["card"].clone());
    }
    assert_eq!(outcome["outcome"]["player"], json!(by_spot["player"]));
    assert_eq!(outcome["outcome"]["banker"], json!(by_spot["banker"]));
    assert_eq!(
        committed["state"]["cards"]["player"],
        json!(by_spot["player"])
    );
    let winner = outcome["outcome"]["winner"].as_str().unwrap_or_default();
    assert!(["player", "banker", "tie"].contains(&winner), "{outcome}");
    assert_eq!(outcome["outcome"]["mode"], "commission");
    assert_eq!(outcome["outcome"]["shoe"], 1);
    assert_eq!(outcome["outcome"]["coup"], 1);
}

#[test]
fn an_agent_places_player_and_tie_quotes_deals_and_reads_the_coup() {
    let dir = state_dir("baccarat-journey");
    let server = serve(&dir);
    let mut client = Client::connect(&server);

    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|tables| tables.iter().find(|t| t["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("listed: {tables}"));
    assert_eq!(listing["available"], true, "{listing}");
    assert_eq!(listing["runs"]["available"], false, "{listing}");

    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert_eq!(
        kinds(&opened["events"]),
        ["table_opened", "shoe", "game_state"]
    );
    let start = journal_available(&dir);
    assert_eq!(opened["state"]["balance"], start);
    assert_eq!(opened["state"]["game"], json!({"mode": "commission"}));
    let burned = assert_a_fresh_shoe(&opened["state"]["shoe"]);

    step(&mut client, "select_chip", &json!({"value": 100}));
    let before = journal(&dir).0.len();
    step(
        &mut client,
        "place",
        &json!({"target": "player", "chips": 1}),
    );
    let placed = step(&mut client, "place", &json!({"target": "tie", "chips": 1}));
    assert_eq!(placed["state"]["book"], json!({"player": 100, "tie": 100}));
    assert_eq!(placed["state"]["balance"], start - 200);
    assert_eq!(journal(&dir).0.len(), before, "edits journal nothing");

    let quoted = step(&mut client, "quote", &json!({}));
    assert_eq!(
        quoted["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{quoted}"
    );
    let quote_id = quoted["ok"]["quote"]["quote_id"].clone();

    let committed = step(&mut client, "commit", &json!({"quote_id": quote_id}));
    assert!(committed["ok"].is_object(), "{committed}");
    let all = kinds(&committed["events"]);
    assert_eq!(all[..2], ["committed", "accepted"], "{all:?}");
    assert_eq!(
        all[all.len() - 4..],
        ["shoe", "outcome_determined", "settled", "credited"],
        "{all:?}"
    );
    let accepted = events_of(&committed, "accepted")[0];
    assert_eq!(accepted["quote_id"], quote_id);
    assert_eq!(accepted["stake"], 200);

    // Every card lands face down in deal order, then is turned.
    let order = deal_order(&committed);
    assert_deal_order(&order);
    assert!(events_of(&committed, "dealt")
        .iter()
        .all(|event| event["card"].is_null()));
    let turned = events_of(&committed, "turned");
    assert_eq!(turned.len(), order.len(), "every card is turned once");
    assert_stamps_never_go_back(&committed);
    let committed_at = events_of(&committed, "committed")[0]["at"]
        .as_u64()
        .unwrap_or_default();
    assert!(events_of(&committed, "dealt")[0]["reveal_at"]
        .as_u64()
        .is_some_and(|at| at >= committed_at));

    let outcome = &events_of(&committed, "outcome_determined")[0];
    assert_the_outcome_is_the_turned_cards(&committed, outcome);
    let returns = outcome["returns"]
        .as_object()
        .unwrap_or_else(|| unreachable!("returns: {outcome}"));
    assert!(
        returns.keys().all(|k| k == "player" || k == "tie"),
        "{outcome}"
    );
    let gross: i64 = returns.values().filter_map(Value::as_i64).sum();
    let settled = events_of(&committed, "settled")[0];
    assert_eq!(settled["gross"], gross);
    assert_eq!(settled["net"], gross - 200);

    // The shoe after the coup: the face-up cards left the unseen composition.
    let after = &events_of(&committed, "shoe")[0]["view"];
    assert_eq!(after["dealt"], order.len());
    assert_eq!(
        after["burned"], burned,
        "the burn is the shoe's, not the coup's"
    );
    assert_eq!(committed["state"]["shoe"], *after);

    let journal_now = journal_available(&dir);
    assert_eq!(events_of(&committed, "credited")[0]["balance"], journal_now);
    assert_eq!(committed["state"]["balance"], journal_now);
    assert_eq!(
        journal_now,
        start - 200 + gross,
        "the balance is the journal's"
    );
}

/// Places `book` (target, chips) after selecting `chip`, then commits.
fn coup(client: &mut Client, chip: i64, book: &[(&str, u32)]) -> Value {
    client.call("select_chip", &json!({"value": chip}));
    for (target, chips) in book {
        let placed = client.call("place", &json!({"target": target, "chips": chips}));
        assert!(placed["ok"].is_object(), "{placed}");
    }
    client.call("commit", &json!({}))
}

fn transcript_header(dir: &Path) -> edge_table_server::transcript::Header {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    edge_table_server::transcript::parse(&text)
        .unwrap_or_else(|e| unreachable!("transcript: {e}"))
        .0
}

#[test]
fn a_preview_below_the_minimum_is_released_at_commit_and_the_submitted_book_is_played() {
    let dir = state_dir("baccarat-submission");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    step(&mut client, "open_table", &json!({"game": GAME}));
    let start = journal_available(&dir);
    step(&mut client, "select_chip", &json!({"value": 50}));
    let preview = step(
        &mut client,
        "place",
        &json!({"target": "player", "chips": 1}),
    );
    assert_eq!(preview["state"]["book"], json!({"player": 50}));
    assert_eq!(
        preview["ok"]["warnings"],
        json!(["below_minimum"]),
        "{preview}"
    );

    // Player 0.50 alone submits nothing: refused as a value, nothing journaled or dealt.
    let before = journal(&dir).0.len();
    let refused = step(&mut client, "commit", &json!({}));
    assert_eq!(refused["refused"]["rule"], "no_valid_wager", "{refused}");
    assert_eq!(kinds(&refused["events"]), ["refused"]);
    assert_eq!(refused["state"]["book"], json!({"player": 50}));
    assert_eq!(refused["state"]["shoe"]["dealt"], 0);
    assert_eq!(journal(&dir).0.len(), before);

    step(&mut client, "select_chip", &json!({"value": 100}));
    step(
        &mut client,
        "place",
        &json!({"target": "banker", "chips": 1}),
    );
    let committed = step(&mut client, "commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    let all = kinds(&committed["events"]);
    // The submission's change is published at its spot before the coup (Q71).
    assert_eq!(
        all[..4],
        ["book_changed", "committed", "game_state", "accepted"],
        "{all:?}"
    );
    assert_eq!(
        committed["events"][2]["state"]["submission"],
        json!([{"target": "player", "previewed": 50, "submitted": 0}])
    );
    let submit = &committed["events"][0];
    assert_eq!(submit["command"], "submit");
    assert_eq!(submit["book"], json!({"banker": 100}));
    assert_eq!(
        submit["balance"],
        start - 100,
        "the preview's 0.50 is released at once"
    );
    assert_eq!(committed["events"][1]["book"], json!({"banker": 100}));
    assert_eq!(committed["events"][1]["stake"], 100);
    assert_eq!(committed["events"][3]["stake"], 100);
    let settled = events_of(&committed, "settled")[0];
    assert_eq!(
        journal_available(&dir),
        start - 100 + settled["gross"].as_i64().unwrap_or_default()
    );
}

/// Lowercase hex, as the seed file is written.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn seed_file(dir: &Path, byte: u8) -> (std::path::PathBuf, [u8; 32]) {
    let seed = [byte; 32];
    let path = dir.with_extension("seed");
    std::fs::write(&path, hex(&seed)).unwrap_or_else(|e| unreachable!("seed file: {e}"));
    (path, seed)
}

/// Three coups, the second with a side bet.
fn script(client: &mut Client) -> Value {
    client.call("open_table", &json!({"game": GAME}));
    coup(client, 100, &[("player", 1)]);
    coup(client, 100, &[("banker", 2), ("perfect_pair", 1)]);
    let last = coup(client, 100, &[("tie", 1), ("player", 1)]);
    assert!(last["ok"].is_object(), "{last}");
    last
}

#[test]
fn the_transcript_replays_to_the_same_snapshot_and_journal() {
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
    let dir = state_dir("baccarat-replay");
    let (seed_path, seed) = seed_file(&dir, 0x3b);
    let server = serve_with(
        &dir,
        &["--seed-file", seed_path.to_str().unwrap_or_default()],
    );
    let mut client = Client::connect(&server);
    let served = script(&mut client)["state"].clone();
    drop(client);
    drop(server);

    let header = transcript_header(&dir);
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (_, records) = transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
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
    assert!(snapshot["shoe"]["dealt"].as_u64().unwrap_or_default() >= 12);
}

#[test]
fn two_servers_on_one_seed_deal_one_shoe() {
    use edge_table_server::transcript::canonical_journal;
    let mut runs = Vec::new();
    for name in ["baccarat-seed-a", "baccarat-seed-b"] {
        let dir = state_dir(name);
        let (seed_path, _) = seed_file(&dir, 0x6e);
        let server = serve_with(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let mut client = Client::connect(&server);
        let last = script(&mut client);
        let events = client.call("events", &json!({"since": 0}))["events"].clone();
        drop(client);
        drop(server);
        runs.push((dir, last, events));
    }
    let cards = |events: &Value| -> Vec<Value> {
        events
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
            .collect()
    };
    assert_eq!(
        cards(&runs[0].2),
        cards(&runs[1].2),
        "the same shoe and cards"
    );
    assert!(!cards(&runs[0].2).is_empty());
    let journals: Vec<Vec<Value>> = runs
        .iter()
        .map(|(dir, _, _)| {
            let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
            let (_, records) = edge_table_server::transcript::parse(&text)
                .unwrap_or_else(|e| unreachable!("transcript: {e}"));
            canonical_journal(&records)
        })
        .collect();
    assert_eq!(journals[0], journals[1], "the same canonical journal");
}
