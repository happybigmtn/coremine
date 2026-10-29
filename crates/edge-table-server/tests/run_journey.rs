//! A committed Run over MCP against the real binary (CM-50): an agent projects a ×10 book,
//! commits it with `run(runs, projection_id)`, watches the rounds the server plays on its own
//! clock through `events`, finishes it with `finish_run`, and the summary, the served snapshot
//! and the economy's own journal agree.
mod support;

use craps_terminal::economy::journal::events::EconomicEvent;
use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use support::{journal_available, serve, state_dir, Client};

fn events_of<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
    events.iter().filter(|e| e["kind"] == kind).collect()
}

#[test]
fn an_agent_commits_a_x10_run_watches_it_play_and_finishes_it() {
    let dir = state_dir("run-journey");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": "american-roulette"}));
    let table = client.call("state", &json!({}));
    assert_eq!(
        table["state"]["table"]["runs"]["committable"], 10_000,
        "D130's local ceiling: {table}"
    );
    client.call("set_rate", &json!({"rate": "turbo"}));
    client.call("select_chip", &json!({"value": 100}));
    client.call("place", &json!({"target": "red"}));
    let projected = client.call("project", &json!({"runs": 10}));
    let projection_id = projected["ok"]["projection_id"].clone();

    let stale = client.call("run", &json!({"runs": 10, "projection_id": "0".repeat(64)}));
    assert_eq!(stale["refused"]["rule"], "quote_changed", "{stale}");

    let started = client.call("run", &json!({"runs": 10, "projection_id": projection_id}));
    assert_eq!(started["ok"]["runs"], 10, "{started}");
    assert_eq!(
        started["ok"]["projection"]["projection_id"], projected["ok"]["projection_id"],
        "run returns the projection it is bound to"
    );

    // The server plays round 1 on its own, then round 2 after round 1's Turbo slot.
    let mut seen: Vec<Value> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    while events_of(&seen, "run_round").len() < 2 {
        assert!(Instant::now() < deadline, "rounds never arrived: {seen:?}");
        std::thread::sleep(Duration::from_millis(250));
        let reply = client.call("events", &json!({}));
        seen.extend(reply["events"].as_array().cloned().unwrap_or_default());
    }
    let finishing = client.call("finish_run", &json!({}));
    seen.extend(finishing["events"].as_array().cloned().unwrap_or_default());
    while events_of(&seen, "run_finished").is_empty() {
        assert!(
            Instant::now() < deadline,
            "the Run never finished: {seen:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
        let reply = client.call("events", &json!({}));
        seen.extend(reply["events"].as_array().cloned().unwrap_or_default());
    }
    let rounds: Vec<u64> = events_of(&seen, "run_round")
        .iter()
        .filter_map(|e| e["index"].as_u64())
        .collect();
    assert_eq!(rounds, (1..=10).collect::<Vec<_>>());
    assert_eq!(
        events_of(&seen, "accepted").len(),
        10,
        "every round is a book"
    );
    let summary = events_of(&seen, "run_finished")[0]["summary"].clone();
    assert_eq!(summary["played"], 10);
    assert_eq!(summary["ended"], "finished");
    let nets: i64 = events_of(&seen, "settled")
        .iter()
        .filter_map(|e| e["net"].as_i64())
        .sum();
    assert_eq!(summary["net"], nets);

    let state = client.call("state", &json!({}));
    assert!(state["state"]["run"].is_null());
    assert_eq!(state["state"]["last_run"], summary);
    assert_eq!(
        journal_available(&dir),
        summary["available"].as_i64().unwrap_or_default(),
        "the journal agrees with the summary: the reservation is released"
    );

    let all = client.call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        all["state"],
        "the snapshot is the fold of the stream"
    );
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(
        transcript.matches("\"run_step\"").count(),
        10,
        "each round the server played is its own transcript record"
    );
}

/// Every public event from the start, read a page at a time, and the last page's reply.
fn every_event(client: &mut Client) -> (Vec<Value>, Value) {
    let mut events: Vec<Value> = Vec::new();
    let mut since = 0;
    loop {
        let reply = client.call("events", &json!({"since": since}));
        let page = reply["events"].as_array().cloned().unwrap_or_default();
        let last = page.last().and_then(|e| e["seq"].as_u64());
        events.extend(page);
        match last {
            Some(seq) if Some(seq) != reply["seq"].as_u64() => since = seq,
            _ => return (events, reply),
        }
    }
}

/// Calls `events` until `done` holds of everything seen, or the deadline passes.
fn events_until(
    client: &mut Client,
    seen: &mut Vec<Value>,
    deadline: Instant,
    what: &str,
    done: impl Fn(&[Value]) -> bool,
) {
    let mut behind = false;
    while !done(seen) {
        assert!(Instant::now() < deadline, "{what} never arrived");
        // A reply short of the head (a round a reply, MB-41) is read on at once.
        if !behind {
            std::thread::sleep(Duration::from_millis(200));
        }
        let reply = client.call("events", &json!({}));
        let page = reply["events"].as_array().cloned().unwrap_or_default();
        behind = page.last().and_then(|e| e["seq"].as_u64()) < reply["seq"].as_u64();
        seen.extend(page);
    }
}

/// Reads on until the caller's cursor is at the head: its events arrive a round a reply (MB-41;
/// every reply's `state` is the head's regardless).
fn drain(client: &mut Client, seen: &mut Vec<Value>) {
    for _ in 0..10_000 {
        let reply = client.call("events", &json!({}));
        let page = reply["events"].as_array().cloned().unwrap_or_default();
        let last = page.last().and_then(|e| e["seq"].as_u64());
        seen.extend(page);
        if last.is_none_or(|seq| Some(seq) == reply["seq"].as_u64()) {
            return;
        }
    }
    unreachable!("the pages never reached the head")
}

/// Opens American Roulette at Turbo with 0.10 on red; the journal's available balance then.
fn red_at_turbo(client: &mut Client, dir: &std::path::Path) -> i64 {
    client.call("open_table", &json!({"game": "american-roulette"}));
    client.call("set_rate", &json!({"rate": "turbo"}));
    client.call("select_chip", &json!({"value": 10}));
    client.call("place", &json!({"target": "red"}));
    journal_available(dir)
}

/// D130's public boundary over the agent protocol (CM-50 box 8): ×10,001 is refused naming
/// the local ledger's 10,000; ×10,000 is accepted, and stopped at once it returns its
/// reservation, every round it played a book in the journal.
#[test]
fn an_agent_meets_d130s_boundary_at_10000_rounds() {
    let dir = state_dir("run-boundary");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let start = red_at_turbo(&mut client, &dir);
    let above = client.call(
        "run",
        &json!({"runs": 10_001, "projection_id": "0".repeat(64)}),
    );
    assert_eq!(above["refused"]["rule"], "run_length", "{above}");
    assert_eq!(above["refused"]["live_limit"], 10_000);
    let projected = client.call("project", &json!({"runs": 10_000}));
    let at = client.call(
        "run",
        &json!({"runs": 10_000, "projection_id": projected["ok"]["projection_id"]}),
    );
    assert_eq!(at["ok"]["runs"], 10_000, "{at}");
    let stopped = client.call("stop_run", &json!({}));
    let summary = stopped["ok"]["summary"].clone();
    assert_eq!(summary["ended"], "stopped", "{stopped}");
    assert_eq!(summary["runs"], 10_000);
    let available = journal_available(&dir);
    assert_eq!(available, summary["available"].as_i64().unwrap_or_default());
    assert_eq!(
        available - start,
        summary["net"].as_i64().unwrap_or_default()
    );
    let (envelopes, _) = support::journal(&dir);
    let run_books = envelopes
        .iter()
        .filter(|e| matches!(&e.event, EconomicEvent::Accepted(book) if book.run.is_some()))
        .count() as u64;
    assert_eq!(Some(run_books), summary["played"].as_u64());
}

/// D130's stopped and resumed Runs over the agent protocol (CM-50 box 8): a ×1000 Run is
/// paused (no round plays), resumed, finished and stopped partway; the summary, the journal
/// and the transcript agree, and the unspent reservation is returned.
#[test]
fn an_agent_pauses_resumes_finishes_and_stops_a_x1000_run() {
    let dir = state_dir("run-x1000-stop");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let start = red_at_turbo(&mut client, &dir);
    let projected = client.call("project", &json!({"runs": 1_000}));
    let started = client.call(
        "run",
        &json!({"runs": 1_000, "projection_id": projected["ok"]["projection_id"]}),
    );
    assert_eq!(started["ok"]["runs"], 1_000, "{started}");
    let mut seen: Vec<Value> = started["events"].as_array().cloned().unwrap_or_default();
    let deadline = Instant::now() + Duration::from_secs(180);
    events_until(&mut client, &mut seen, deadline, "round 2", |seen| {
        events_of(seen, "run_round").len() >= 2
    });
    let paused = client.call("pause_run", &json!({}));
    assert_eq!(paused["ok"]["paused"], true, "{paused}");
    seen.extend(paused["events"].as_array().cloned().unwrap_or_default());
    drain(&mut client, &mut seen);
    let at_pause = events_of(&seen, "run_round").len();
    std::thread::sleep(Duration::from_secs(4));
    let reply = client.call("events", &json!({}));
    seen.extend(reply["events"].as_array().cloned().unwrap_or_default());
    assert_eq!(
        events_of(&seen, "run_round").len(),
        at_pause,
        "a paused Run plays no round"
    );
    for tool in ["resume_run", "finish_run"] {
        let reply = client.call(tool, &json!({}));
        seen.extend(reply["events"].as_array().cloned().unwrap_or_default());
    }
    events_until(&mut client, &mut seen, deadline, "40 more rounds", |seen| {
        events_of(seen, "run_round").len() >= at_pause + 40
    });
    let stopped = client.call("stop_run", &json!({}));
    seen.extend(stopped["events"].as_array().cloned().unwrap_or_default());
    drain(&mut client, &mut seen);
    let summary = stopped["ok"]["summary"].clone();
    assert_eq!(summary["ended"], "stopped", "{stopped}");
    let rounds: Vec<u64> = events_of(&seen, "run_round")
        .iter()
        .filter_map(|e| e["index"].as_u64())
        .collect();
    let played = rounds.len() as u64;
    assert_eq!(rounds, (1..=played).collect::<Vec<_>>(), "in order");
    assert!(played < 1_000, "stopped partway: {played}");
    assert_eq!(summary["played"], played);
    assert_eq!(summary["before_round"], played + 1);
    let nets: i64 = events_of(&seen, "settled")
        .iter()
        .filter_map(|e| e["net"].as_i64())
        .sum();
    assert_eq!(summary["net"], nets);
    assert_eq!(
        journal_available(&dir) - start,
        nets,
        "the balance moved by the rounds' nets: the unspent reservation is returned"
    );
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(
        transcript.matches("\"run_step\"").count() as u64,
        played,
        "each round played is its own transcript record, and none after the stop"
    );
}

/// D130's history journey (CM-50 box 8, with CM-23's spin history): an agent finishes a
/// ×1000 flat Run; every round is a book in order, the summary, the served state and the
/// economy's journal agree, the statistics drawer holds the last 500 spins, and the
/// snapshot is the fold of the stream.
#[test]
fn an_agent_finishes_a_x1000_run_and_its_journal_summary_and_history_agree() {
    let dir = state_dir("run-x1000");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": "american-roulette"}));
    let table = client.call("state", &json!({}));
    assert_eq!(table["state"]["table"]["runs"]["committable"], 10_000);
    client.call("select_chip", &json!({"value": 10}));
    client.call("place", &json!({"target": "red"}));
    let projected = client.call("project", &json!({"runs": 1_000}));
    let started = client.call(
        "run",
        &json!({"runs": 1_000, "projection_id": projected["ok"]["projection_id"]}),
    );
    assert_eq!(started["ok"]["runs"], 1_000, "{started}");
    let finishing = client.call("finish_run", &json!({}));
    assert_eq!(finishing["ok"]["finishing"], true, "{finishing}");
    // Each reply carries the events since the caller's last call: round 1 may already be in
    // the replies to `run` and `finish_run`.
    let mut seen: Vec<Value> = [&started, &finishing]
        .iter()
        .flat_map(|reply| reply["events"].as_array().cloned().unwrap_or_default())
        .collect();
    let deadline = Instant::now() + Duration::from_secs(420);
    events_until(&mut client, &mut seen, deadline, "the summary", |seen| {
        !events_of(seen, "run_finished").is_empty()
    });
    let rounds: Vec<u64> = events_of(&seen, "run_round")
        .iter()
        .filter_map(|e| e["index"].as_u64())
        .collect();
    assert_eq!(rounds, (1..=1_000).collect::<Vec<_>>());
    assert_eq!(events_of(&seen, "accepted").len(), 1_000);
    let summary = events_of(&seen, "run_finished")[0]["summary"].clone();
    assert_eq!(summary["played"], 1_000);
    assert_eq!(summary["ended"], "finished");
    let nets: i64 = events_of(&seen, "settled")
        .iter()
        .filter_map(|e| e["net"].as_i64())
        .sum();
    assert_eq!(summary["net"], nets);
    assert_eq!(
        journal_available(&dir),
        summary["available"].as_i64().unwrap_or_default(),
        "the journal agrees with the summary"
    );
    let statistics = client.call("statistics", &json!({"window": 500}));
    assert_eq!(
        statistics["ok"]["statistics"]["history"]
            .as_array()
            .map(Vec::len),
        Some(500),
        "the drawer counts the Run's last 500 spins: {}",
        statistics["ok"]["statistics"]["window"]
    );
    let (all, last) = every_event(&mut client);
    let events: Vec<PublicEvent> =
        serde_json::from_value(Value::Array(all)).unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        last["state"],
        "the snapshot is the fold of the stream, read in pages"
    );
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(transcript.matches("\"run_step\"").count(), 1_000);
}
