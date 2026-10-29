//! Seam 1 of the spec's Testing Decisions, agent half: an MCP client drives the Table
//! Server's real binary through the stdio proxy on the local ledger, and the assertions are
//! on the public event stream, the served snapshot and the economy's own journal.
mod support;

use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use support::{journal_available, serve, state_dir, Client};

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events is an array: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// Every event the session has emitted, read back through `events(since: 0)`.
fn all_events(client: &mut Client) -> Vec<PublicEvent> {
    let reply = client.call("events", &json!({"since": 0}));
    serde_json::from_value(reply["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"))
}

/// The snapshot rebuilt by folding the event stream equals the one the server served.
fn assert_folds_to_served(client: &mut Client, served: &Value) {
    let events = all_events(client);
    let folded = Snapshot::fold(&events);
    assert_eq!(
        serde_json::to_value(&folded).unwrap_or_default(),
        *served,
        "fold of {} events differs from the served snapshot",
        events.len()
    );
}

#[test]
fn the_server_lists_the_tools_of_this_slice() {
    let dir = state_dir("tools");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let tools = client.request("tools/list", &json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap_or_else(|| unreachable!("tools: {tools}"))
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for tool in [
        "list_tables",
        "open_table",
        "select_chip",
        "place",
        "quote",
        "commit",
        "project",
        "state",
        "events",
    ] {
        assert!(names.contains(&tool), "{tool} missing from {names:?}");
    }
}

#[test]
fn an_agent_places_one_coremine_on_17_quotes_commits_and_reads_its_settlement() {
    let dir = state_dir("journey");
    let server = serve(&dir);
    let mut client = Client::connect(&server);

    let tables = client.call("list_tables", &json!({}));
    assert_eq!(tables["ok"]["tables"][0]["game"], "american-roulette");
    assert_eq!(tables["ok"]["tables"][0]["available"], true);

    let opened = client.call("open_table", &json!({"game": "american-roulette"}));
    assert_eq!(kinds(&opened["events"]), ["table_opened"]);
    let start = opened["state"]["balance"].as_i64().unwrap_or_default();
    assert_eq!(
        start,
        journal_available(&dir),
        "opening shows the journal's balance"
    );
    assert_eq!(opened["state"]["table"]["roster"]["targets"], 159);
    assert_folds_to_served(&mut client, &opened["state"]);

    let chip = client.call("select_chip", &json!({"value": 100}));
    assert!(chip["ok"].is_object(), "{chip}");
    assert_eq!(chip["state"]["chip"], 100);
    assert_folds_to_served(&mut client, &chip["state"]);

    let placed = client.call("place", &json!({"target": "straight-17"}));
    assert_eq!(placed["state"]["book"], json!({"straight-17": 100}));
    assert_eq!(placed["state"]["total_bet"], 100);
    assert_eq!(placed["state"]["balance"], start - 100);
    assert_eq!(
        start,
        journal_available(&dir),
        "placing reserves; it writes nothing"
    );
    assert_folds_to_served(&mut client, &placed["state"]);

    let quoted = client.call("quote", &json!({}));
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["stake"], 100);
    assert_eq!(
        quote["expected_cost"], "100/19",
        "1.00 × 2/38 in hundredths"
    );
    assert_eq!(quote["admissibility"], json!({"ok": true}));
    let quote_id = quote["quote_id"].as_str().unwrap_or_default().to_owned();
    assert_eq!(quote_id.len(), 64, "a SHA-256 quote ID: {quote}");

    let committed = client.call("commit", &json!({"quote_id": quote_id}));
    assert!(committed["ok"].is_object(), "{committed}");
    let events = kinds(&committed["events"]);
    assert_eq!(
        events,
        [
            "committed",
            "accepted",
            "outcome_determined",
            "settled",
            "credited"
        ]
    );
    let outcome = &committed["events"][2];
    let pocket = outcome["outcome"]["pocket"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let won = pocket == "17";
    assert_eq!(
        outcome["returns"]["straight-17"],
        if won { 3_600 } else { 0 },
        "pocket {pocket}"
    );
    let settled = &committed["events"][3];
    assert_eq!(settled["net"], if won { 3_500 } else { -100 });
    let credited = committed["events"][4]["balance"]
        .as_i64()
        .unwrap_or_default();
    let journal = journal_available(&dir);
    assert_eq!(credited, journal, "credited balance is the journal's");
    assert_eq!(committed["state"]["balance"], journal);
    assert_eq!(credited, start + if won { 3_500 } else { -100 });
    assert_eq!(committed["state"]["book"], json!({}));
    assert_eq!(committed["state"]["history"][0]["pocket"], pocket);
    assert_folds_to_served(&mut client, &committed["state"]);

    let state = client.call("state", &json!({}));
    assert_eq!(state["state"], committed["state"]);
    assert_eq!(
        state["events"],
        json!([]),
        "nothing new since the last reply"
    );
    assert_eq!(state["seq"], committed["seq"]);
}

#[test]
fn a_stake_above_the_balance_is_refused_as_a_value_and_writes_nothing() {
    let dir = state_dir("refusal");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": "american-roulette"}));
    let before = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
    let balance = journal_available(&dir);

    client.call("select_chip", &json!({"value": 50_000}));
    let chips = u32::try_from(balance / 50_000 + 1).unwrap_or(u32::MAX);
    let refused = client.call("place", &json!({"target": "red", "chips": chips}));
    assert!(refused.get("ok").is_none(), "{refused}");
    assert_eq!(refused["refused"]["rule"], "insufficient_balance");
    assert_eq!(refused["refused"]["reason"], "Insufficient balance");
    assert_eq!(refused["refused"]["live_limit"], balance);
    assert_eq!(
        kinds(&refused["events"]),
        ["refused"],
        "only the events since the previous reply"
    );
    assert_eq!(refused["state"]["book"], json!({}));
    assert_eq!(refused["state"]["balance"], balance);
    assert_folds_to_served(&mut client, &refused["state"]);

    let committed = client.call("commit", &json!({}));
    assert_eq!(committed["refused"]["rule"], "empty_book");
    assert_eq!(
        std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
        before,
        "a refusal writes nothing to the journal"
    );
}

#[test]
fn a_commit_bound_to_a_stale_quote_is_refused_quote_changed() {
    let dir = state_dir("stale");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": "american-roulette"}));
    client.call("place", &json!({"target": "straight-17"}));
    let quoted = client.call("quote", &json!({}));
    let stale = quoted["ok"]["quote"]["quote_id"].clone();
    client.call("place", &json!({"target": "straight-17"}));
    let before = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
    let refused = client.call("commit", &json!({"quote_id": stale}));
    assert_eq!(refused["refused"]["rule"], "quote_changed");
    assert_eq!(refused["state"]["phase"], "open");
    assert_eq!(
        std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
        before
    );
}

#[test]
fn the_server_listens_on_loopback_only() {
    let dir = state_dir("loopback");
    let server = serve(&dir);
    assert!(
        server.url.starts_with("http://127.0.0.1:"),
        "listening on {}",
        server.url
    );
    let refused = std::process::Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["serve", "--port", "0", "--host", "0.0.0.0", "--state-dir"])
        .arg(&dir)
        .output()
        .unwrap_or_else(|e| unreachable!("spawn: {e}"));
    assert!(!refused.status.success(), "a --host option must not exist");
}

fn seed(dir: &std::path::Path) -> [u8; 32] {
    let text = std::fs::read_to_string(dir.join("seed")).unwrap_or_default();
    let text = text.trim();
    let mut seed = [0_u8; 32];
    for (index, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .unwrap_or_else(|e| unreachable!("seed hex: {e}"));
    }
    seed
}

#[test]
fn the_exported_transcript_replays_to_the_served_snapshot_and_the_exported_journal() {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{seed_digest, LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };

    let dir = state_dir("export");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": "american-roulette"}));
    client.call("select_chip", &json!({"value": 100}));
    let mut last = Value::Null;
    for _ in 0..3 {
        client.call("place", &json!({"target": "straight-17"}));
        client.call("place", &json!({"target": "red", "chips": 2}));
        // A projection between edits: a read the replay re-executes but cannot be
        // expected to cost the same CPU.
        let projected = client.call("project", &json!({"runs": 100}));
        assert!(projected["ok"]["projection_id"].is_string(), "{projected}");
        last = client.call("commit", &json!({}));
    }
    drop(client);
    drop(server);

    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let seed = seed(&dir);
    assert_eq!(header.seed_digest, seed_digest(&seed));
    assert!(
        !text.contains(&std::fs::read_to_string(dir.join("token")).unwrap_or_default()),
        "no token in the transcript"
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
        last["state"]
    );
    assert_eq!(journal.envelopes(), support::journal(&dir).0);
}

/// `project(runs)` over MCP returns the full Run Projection of the open table's book and a
/// `projection_id`; a JSON book needs no table; neither moves money or joins the stream.
#[test]
fn an_agent_projects_the_open_book_and_a_json_book_over_mcp() {
    let dir = state_dir("project");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let json_book = client.call(
        "project",
        &json!({"runs": 1000, "book": {"game": "dream-catcher",
            "legs": [{"family": "Two", "target": null, "stake": 100}],
            "table": {"kind": "stateless"}}}),
    );
    assert_eq!(
        json_book["ok"]["projection"]["game"], "dream-catcher",
        "{json_book}"
    );
    assert_eq!(json_book["ok"]["projection"]["runs"], 1000);
    client.call("open_table", &json!({"game": "american-roulette"}));
    client.call("select_chip", &json!({"value": 100}));
    client.call("place", &json!({"target": "straight-17"}));
    let before = client.call("state", &json!({}));
    let reply = client.call("project", &json!({"runs": 100}));
    let ok = &reply["ok"];
    assert_eq!(ok["projection"]["mean"], "-10000/19", "{reply}");
    assert_eq!(ok["projection"]["std_dev"], 5_763);
    assert_eq!(
        ok["projection"]["points"].as_array().map(Vec::len),
        Some(48)
    );
    assert_eq!(ok["projection_id"].as_str().map(str::len), Some(64));
    assert_eq!(ok["unit"]["atomic_per_unit"], 100);
    assert_eq!(ok["budget"]["rule"], "projection_cpu_ms_per_minute");
    assert_eq!(reply["state"], before["state"]);
    assert_eq!(reply["events"], json!([]));
}

#[test]
fn a_restart_keeps_the_previous_run_and_draws_a_new_seed() {
    let dir = state_dir("restart");
    let first = serve(&dir);
    let mut client = Client::connect(&first);
    client.call("open_table", &json!({"game": "american-roulette"}));
    drop(client);
    drop(first);
    let token = std::fs::read_to_string(dir.join("token")).unwrap_or_default();
    let old_seed = seed(&dir);

    let second = serve(&dir);
    assert_ne!(seed(&dir), old_seed, "a fresh ledger never reuses a seed");
    assert_eq!(
        std::fs::read_to_string(dir.join("token")).unwrap_or_default(),
        token,
        "the identity's token survives"
    );
    let archived: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| unreachable!("read dir: {e}"))
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("transcript-") || name.starts_with("journal-"))
        .collect();
    assert_eq!(archived.len(), 2, "{archived:?}");
    let mut client = Client::connect(&second);
    let state = client.call("state", &json!({}));
    assert_eq!(state["state"]["table"], Value::Null, "a fresh session");
}

/// Codex review of MB-41, finding 1: an agent that comes back behind rounds another session
/// played reads the table as it stands. `state` carries the snapshot at the head (the
/// journal's balance now); its unread events still arrive a round a page, the page's own
/// snapshot beside them in `page_state` while the page ends short of the head.
#[test]
fn an_agent_behind_three_rounds_reads_the_head_balance_from_state() {
    let dir = state_dir("behind-state");
    let server = serve(&dir);
    let mut player = Client::connect(&server);
    let mut agent = Client::connect(&server);
    player.call("open_table", &json!({"game": "american-roulette"}));
    agent.call("state", &json!({}));
    player.call("select_chip", &json!({"value": 100}));
    let mut last = Value::Null;
    for _ in 0..3 {
        player.call("place", &json!({"target": "red"}));
        last = player.call("commit", &json!({}));
        assert!(last["ok"].is_object(), "{last}");
    }
    let state = agent.call("state", &json!({}));
    assert_eq!(
        state["state"]["seq"], state["seq"],
        "the head's snapshot: {state}"
    );
    assert_eq!(state["state"]["balance"], last["state"]["balance"]);
    assert_eq!(
        state["state"]["balance"].as_i64(),
        Some(journal_available(&dir)),
        "the journal's balance now"
    );
    let end = state["events"]
        .as_array()
        .and_then(|page| page.last())
        .and_then(|e| e["seq"].as_u64());
    assert!(end < state["seq"].as_u64(), "a round a page: {state}");
    assert_eq!(state["page_state"]["seq"].as_u64(), end, "{state}");
}
