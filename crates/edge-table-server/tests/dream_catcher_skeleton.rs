//! DC-01, the Lantern Wheel's walking skeleton (spec "Testing Decisions", Server): an MCP
//! client drives the real binary through the stdio proxy on the local ledger. It opens the
//! Lantern Wheel, selects a chip, places on two numbers and ALL SIX, quotes, commits and reads
//! the round's whole lifecycle. After every step the snapshot folded from the public stream
//! equals the served one; after every round the balance is the economy journal's; and the
//! exported transcript replays to the same journal. The assertions are on the public stream,
//! never on the module's fields.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::path::Path;
use support::{journal_available, serve_with, state_dir, Client, Server};

const GAME: &str = "dream-catcher";

/// The development seed every fixed-seed journey uses (`browser_socket.rs`).
const DEVELOPMENT_SEED: &str = "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a";

/// The round, counted from 1, at which the development seed first draws a ×2 or ×7 stop for
/// a fresh session that commits one 0.10 book on `one` per round (F7: found once by
/// [`the_first_chain_on_the_development_seed_is_a_fixed_round`] and recorded here).
const FIRST_CHAIN_ROUND: usize = 9;

fn seeded(name: &str) -> (Server, Client) {
    let dir = state_dir(name);
    let seed = dir.with_extension("seed");
    std::fs::write(&seed, format!("{DEVELOPMENT_SEED}\n"))
        .unwrap_or_else(|e| unreachable!("seed: {e}"));
    let server = serve_with(&dir, &["--seed-file", &seed.to_string_lossy()]);
    let client = Client::connect(&server);
    (server, client)
}

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events is an array: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn all_events(client: &mut Client) -> Vec<PublicEvent> {
    let reply = client.call("events", &json!({"since": 0}));
    serde_json::from_value(reply["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"))
}

/// The snapshot folded from the whole stream equals the one the server served.
fn assert_folds(client: &mut Client, served: &Value) {
    let events = all_events(client);
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        *served,
        "the fold of {} events differs from the served snapshot",
        events.len()
    );
}

fn step(client: &mut Client, tool: &str, arguments: &Value) -> Value {
    let reply = client.call(tool, arguments);
    assert_folds(client, &reply["state"]);
    reply
}

/// The words an event may not carry before `outcome_determined` (Q131): any sector label,
/// and the outcome's own field names.
const HIDDEN: [&str; 7] = ["sector", "pane", "direction", "rest", "boost", "x2", "x7"];

fn assert_hides_the_draw(events: &[Value]) {
    for event in events {
        if event["kind"] == "outcome_determined" {
            return;
        }
        let text = event.to_string();
        for word in HIDDEN {
            assert!(
                !text.contains(&format!("\"{word}\"")),
                "{word} before the outcome: {text}"
            );
        }
    }
}

fn write_transcript(dir: &Path, name: &str, client: &mut Client) {
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../research/evidence/dream-catcher-dc-01")
        .join(name);
    if std::env::var_os("DC01_EVIDENCE").is_some() {
        let _ = std::fs::create_dir_all(out.parent().unwrap_or(dir));
        let events = client.call("events", &json!({"since": 0}));
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(&events["events"]).unwrap_or_default()
        );
        std::fs::write(&out, text).unwrap_or_else(|e| unreachable!("evidence: {e}"));
        let _ = std::fs::copy(
            dir.join("transcript.jsonl"),
            out.with_extension("transcript.jsonl"),
        );
    }
}

#[test]
fn an_agent_plays_one_lantern_wheel_round_with_all_six_over_mcp() {
    let (server, mut client) = seeded("dc-skeleton");
    let dir = server.dir.clone();

    assert_listed(&mut client);

    let opened = step(&mut client, "open_table", &json!({"game": GAME}));
    assert_eq!(kinds(&opened["events"]), ["table_opened"]);
    let table = &opened["state"]["table"];
    assert_eq!(table["name"], "Lantern Wheel");
    assert_eq!(
        table["chips"],
        json!([10, 50, 100, 500, 2500, 10000, 50000])
    );
    assert_eq!(table["roster"]["artifact"], "dream-catcher-roster.json");
    assert_eq!(table["roster"]["targets"], 6);
    let start = opened["state"]["balance"].as_i64().unwrap_or_default();
    assert_eq!(start, journal_available(&dir));

    let chip = step(&mut client, "select_chip", &json!({"value": 10}));
    assert_eq!(chip["state"]["chip"], 10);
    step(&mut client, "place", &json!({"target": "one"}));
    step(&mut client, "place", &json!({"target": "forty"}));
    let all = step(&mut client, "place", &json!({"target": "all"}));
    let book = json!({"one": 20, "two": 10, "five": 10, "ten": 10, "twenty": 10, "forty": 20});
    assert_eq!(
        all["state"]["book"], book,
        "ALL SIX adds the chip to every number"
    );
    assert_eq!(all["state"]["total_bet"], 80);
    assert_eq!(all["state"]["balance"], start - 80);
    assert_eq!(start, journal_available(&dir), "placing writes nothing");

    let undone = step(&mut client, "undo", &json!({}));
    assert_eq!(
        undone["state"]["book"],
        json!({"one": 10, "forty": 10}),
        "ALL SIX is one undo step"
    );
    let all = step(&mut client, "place", &json!({"target": "all"}));
    assert_eq!(all["state"]["book"], book);

    the_genesis_house_refuses_the_composed_book(&mut client, &dir, start, &book);

    let quoted = client.call("quote", &json!({}));
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["stake"], 10, "{quoted}");
    assert_eq!(quote["admissibility"], json!({"ok": true}), "{quoted}");
    let quote_id = quote["quote_id"].as_str().unwrap_or_default().to_owned();

    let committed = step(&mut client, "commit", &json!({"quote_id": quote_id}));
    assert!(committed["ok"].is_object(), "{committed}");
    assert_eq!(
        kinds(&committed["events"]),
        [
            "committed",
            "accepted",
            "outcome_determined",
            "settled",
            "credited"
        ]
    );
    let events = committed["events"].as_array().cloned().unwrap_or_default();
    assert_hides_the_draw(&events);
    let outcome = &events[2]["outcome"];
    let returns = &events[2]["returns"];
    let spins = outcome["spins"].as_array().cloned().unwrap_or_default();
    assert!(!spins.is_empty(), "{outcome}");
    let winner = outcome["winner"].as_str().unwrap_or_default();
    assert_eq!(
        spins.last().map(|s| s["sector"].clone()),
        Some(json!(winner))
    );
    let gross: i64 = returns
        .as_object()
        .map(|r| r.values().filter_map(Value::as_i64).sum())
        .unwrap_or_default();
    assert_eq!(events[3]["gross"], gross);
    assert_eq!(events[3]["net"], gross - 10);
    let journal = journal_available(&dir);
    assert_eq!(events[4]["balance"], journal, "credited is the journal's");
    assert_eq!(committed["state"]["balance"], journal);
    assert_eq!(journal, start - 10 + gross);
    assert_eq!(committed["state"]["history"][0], *outcome);

    write_transcript(&dir, "plain-round.events.json", &mut client);
    let served = committed["state"].clone();
    drop(client);
    drop(server);
    assert_replays(&dir, &served);
}

/// The lobby lists the Lantern Wheel open, in its own words.
fn assert_listed(client: &mut Client) {
    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|t| t.iter().find(|t| t["game"] == GAME))
        .cloned()
        .unwrap_or_else(|| unreachable!("{tables}"));
    assert_eq!(listing["name"], "Lantern Wheel");
    assert_eq!(
        listing["round"],
        "One wheel, six numbers; ×2 and ×7 spin again"
    );
    assert_eq!(listing["available"], true, "{listing}");
    assert_eq!(listing["projection"]["available"], true);
    // CM-50: the economy prices the Lantern Wheel's Runs, so the lobby offers them.
    assert_eq!(listing["runs"]["available"], true, "{listing}");
}

/// At the local ledger's genesis house capacity the economy admits only a single 0.10
/// number: a Lantern Wheel book's maximum profit is 20,000 × its stake, so A1 refuses ALL SIX
/// (0.60 at the smallest chip) and A5/A6 refuse any two numbers. The composed book is quoted
/// refused and its commit is refused at admission; S2's opt-in development house donation is
/// what lets a journey commit it (recorded pending in DC-01). The refusal is a value: the book
/// stays, bets reopen and no money moves (F18). Leaves `{forty: 10}` on the table.
fn the_genesis_house_refuses_the_composed_book(
    client: &mut Client,
    dir: &Path,
    start: i64,
    book: &Value,
) {
    let quoted = client.call("quote", &json!({}));
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["stake"], 80, "{quoted}");
    assert_eq!(quote["admissibility"]["refused"]["rule"], "A1", "{quoted}");
    let refused = step(client, "commit", &json!({}));
    assert_eq!(refused["refused"]["rule"], "A1", "{refused}");
    assert_eq!(kinds(&refused["events"]), ["committed", "refused"]);
    assert_eq!(refused["state"]["phase"], "open");
    assert_eq!(refused["state"]["book"], *book, "the refused book stays");
    assert_eq!(
        journal_available(dir),
        start,
        "a refused admission moves no money (the economy journals the refusal itself)"
    );
    // The rule table's commit empties its undo history (`rules::Table::commit`), so the
    // released book is cleared and placed again rather than undone.
    let cleared = step(client, "clear", &json!({}));
    assert_eq!(
        cleared["state"]["book"],
        json!({}),
        "the released table takes edits again"
    );
    assert_eq!(cleared["state"]["balance"], start);
    let two = step(client, "place", &json!({"target": "forty"}));
    let quoted = client.call("quote", &json!({}));
    assert_eq!(two["state"]["book"], json!({"forty": 10}));
    assert_eq!(
        quoted["ok"]["quote"]["admissibility"],
        json!({"ok": true}),
        "{quoted}"
    );
    step(client, "place", &json!({"target": "one"}));
    let quoted = client.call("quote", &json!({}));
    assert_eq!(
        quoted["ok"]["quote"]["admissibility"]["refused"]["rule"], "A6",
        "two numbers exceed the genesis house capacity: {quoted}"
    );
    step(client, "undo", &json!({}));
}

/// The exported transcript, replayed on a fresh ledger with the same seed, rebuilds the
/// served snapshot and the exported journal.
fn assert_replays(dir: &Path, served: &Value) {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{seed_digest, LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let seed = [0x2a_u8; 32];
    assert_eq!(
        header.seed_digest,
        seed_digest(&seed),
        "the development seed"
    );
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let mut replayed = TableServer::new(
        Box::new(ledger),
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
        serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
        *served
    );
    assert_eq!(journal.envelopes(), support::journal(dir).0);
}

/// Commits one 0.10 book on `one` and returns the round's events.
fn one_round(client: &mut Client) -> Vec<Value> {
    client.call("place", &json!({"target": "one"}));
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    assert_folds(client, &committed["state"]);
    committed["events"].as_array().cloned().unwrap_or_default()
}

/// `reveal_at − at` lies in the desktop Normal stop window plus one chain term per bonus
/// stop (ADR DC-0003). The server stamps it from the round's own outcome, so a round after a
/// chain falling back to the plain window pins the core's call order (F15).
fn assert_reveal(events: &[Value], bonus_stops: u64) {
    let at = events[0]["at"].as_u64().unwrap_or_default();
    let reveal_at = events[2]["reveal_at"].as_u64().unwrap_or_default();
    let offset = reveal_at - at;
    let chain = bonus_stops * (6_327 + 6_134);
    assert!(
        (5_900 + chain..=8_100 + chain).contains(&offset),
        "reveal after {offset} ms for {bonus_stops} bonus stops"
    );
}

#[test]
fn the_first_chain_on_the_development_seed_is_a_fixed_round_and_two_servers_agree() {
    let (server_a, mut a) = seeded("dc-chain-a");
    let (_server_b, mut b) = seeded("dc-chain-b");
    for client in [&mut a, &mut b] {
        client.call("open_table", &json!({"game": GAME}));
        client.call("select_chip", &json!({"value": 10}));
    }
    let mut found = None;
    for round in 1..=200 {
        let events = one_round(&mut a);
        let twin = one_round(&mut b);
        assert_eq!(
            events[2]["outcome"], twin[2]["outcome"],
            "two servers on one seed agree at round {round}"
        );
        assert_hides_the_draw(&events);
        let outcome = &events[2]["outcome"];
        let spins = outcome["spins"].as_array().cloned().unwrap_or_default();
        let bonus = u64::try_from(spins.len() - 1).unwrap_or_default();
        assert_reveal(&events, bonus);
        assert_eq!(
            events[4]["balance"],
            journal_available(&server_a.dir),
            "round {round}: the balance is the journal's"
        );
        if let Some(first) = found {
            // The round after the chain: back to the plain window.
            assert_eq!(round, first + 1);
            write_transcript(&server_a.dir, "chain-round.events.json", &mut a);
            break;
        }
        if bonus > 0 {
            let directions: Vec<&str> = spins
                .iter()
                .map(|s| s["direction"].as_str().unwrap_or_default())
                .collect();
            assert!(
                directions.windows(2).all(|w| w[0] != w[1]),
                "directions alternate: {directions:?}"
            );
            assert_eq!(outcome["direction"], directions[0]);
            assert_eq!(
                outcome["boosts"].as_array().map(Vec::len),
                Some(spins.len() - 1)
            );
            found = Some(round);
        }
    }
    assert_eq!(
        found,
        Some(FIRST_CHAIN_ROUND),
        "the development seed's first chain round"
    );
    let served = a.call("state", &json!({}))["state"].clone();
    let dir = server_a.dir.clone();
    drop(a);
    drop(server_a);
    assert_replays(&dir, &served);
}
