//! The browser's transport (ADR 0007: "The browser uses a WebSocket carrying the same
//! commands and replies"): the real binary's `/ws` upgrade, the first-message
//! authentication, the same tool calls and `{seq, ok | refused, state, events}` replies as
//! MCP, and the canonical-journal parity of one script sent over both transports to two
//! servers on the same development seed.
mod support;

use edge_table_server::{
    protocol::{PublicEvent, Snapshot},
    transcript::{self, canonical_journal},
    websocket::{close, Message},
};
use serde_json::{json, Value};
use std::{path::Path, time::Instant};
use support::{
    journal_available, serve_with,
    socket::{authority, upgrade, Socket},
    state_dir, Client,
};

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events is an array: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// A fixed development seed, written where `--seed-file` reads it.
fn seed_file(dir: &Path) -> String {
    let path = dir.with_extension("seed");
    std::fs::write(&path, format!("{}\n", "2a".repeat(32)))
        .unwrap_or_else(|e| unreachable!("seed: {e}"));
    path.to_string_lossy().into_owned()
}

#[test]
fn a_browser_session_places_on_17_commits_and_reads_its_settlement_over_the_socket() {
    let dir = state_dir("ws-journey");
    let server = serve_with(&dir, &[]);
    let mut socket = Socket::connect(&server.url, &dir);
    assert!(
        socket.welcome["authenticated"]["caller"]
            .as_str()
            .is_some_and(|caller| caller.starts_with("ws-")),
        "{}",
        socket.welcome
    );

    let opened = socket.call("open_table", &json!({"game": "american-roulette"}));
    assert_eq!(kinds(&opened["events"]), ["table_opened"]);
    assert_eq!(opened["state"]["balance"], journal_available(&dir));
    socket.call("select_chip", &json!({"value": 100}));
    let placed = socket.call("place", &json!({"target": "straight-17"}));
    assert_eq!(placed["state"]["book"]["straight-17"], 100);
    let quoted = socket.call("quote", &json!({}));
    assert!(quoted["ok"]["quote"]["quote_id"].is_string(), "{quoted}");

    let committed = socket.call("commit", &json!({}));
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
    assert_eq!(committed["state"]["balance"], journal_available(&dir));

    let all = socket.call("events", &json!({"since": 0}));
    let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        committed["state"],
        "the socket serves the snapshot folded from the stream"
    );
}

#[test]
fn a_refusal_over_the_socket_is_a_value_and_a_malformed_call_is_an_error() {
    let dir = state_dir("ws-refusal");
    let server = serve_with(&dir, &[]);
    let mut socket = Socket::connect(&server.url, &dir);
    socket.call("open_table", &json!({"game": "american-roulette"}));
    let refused = socket.call("place", &json!({"target": "no-such-target"}));
    assert_eq!(refused["refused"]["rule"], "unknown_target", "{refused}");
    let unknown = socket.request("transfer", &json!({"to": "anyone"}));
    assert!(unknown["error"]
        .as_str()
        .is_some_and(|e| e.contains("Unknown tool")));
    let bad = socket.request("place", &json!({"target": 17}));
    assert!(bad["error"].is_string(), "{bad}");
}

#[test]
fn a_foreign_host_or_origin_is_refused_before_the_upgrade() {
    let dir = state_dir("ws-reach");
    let server = serve_with(&dir, &[]);
    let authority = authority(&server.url);
    let (status, _) = upgrade(
        &authority,
        &[("Host", &authority), ("Origin", "http://attacker.example")],
    );
    assert_eq!(status, "403");
    let (status, _) = upgrade(&authority, &[("Host", "attacker.example:8740")]);
    assert_eq!(status, "403");
    let (status, _) = upgrade(&authority, &[("Host", &authority)]);
    assert_eq!(
        status, "101",
        "no Origin (a non-browser client) may upgrade"
    );
}

#[test]
fn a_socket_must_authenticate_first_and_within_five_seconds() {
    let dir = state_dir("ws-auth");
    let server = serve_with(&dir, &[]);
    assert_eq!(
        Socket::open(&server.url, &"0".repeat(64)).err(),
        Some(Some(close::UNAUTHORIZED)),
        "a wrong token closes the socket"
    );

    let authority = authority(&server.url);
    let (_, stream) = upgrade(&authority, &[("Host", &authority)]);
    let mut early = Socket::from_stream(stream.unwrap_or_else(|| unreachable!("upgrade")));
    early.send(&json!({"id": 1, "tool": "open_table", "arguments": {"game": "american-roulette"}}));
    assert_eq!(early.receive(), Message::Close(Some(close::UNAUTHORIZED)));

    let (_, stream) = upgrade(&authority, &[("Host", &authority)]);
    let mut silent = Socket::from_stream(stream.unwrap_or_else(|| unreachable!("upgrade")));
    let started = Instant::now();
    assert_eq!(silent.receive(), Message::Close(Some(close::UNAUTHORIZED)));
    let waited = started.elapsed().as_secs_f64();
    assert!((4.5..8.0).contains(&waited), "closed after {waited:.1} s");

    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(transcript.lines().count(), 1, "nothing reached the core");
}

#[test]
fn a_ping_message_keeps_the_socket_alive_without_reaching_the_core() {
    let dir = state_dir("ws-ping");
    let server = serve_with(&dir, &[]);
    let mut socket = Socket::connect(&server.url, &dir);
    socket.send(&json!({"ping": 7}));
    assert_eq!(
        socket.receive(),
        Message::Text(json!({"pong": 7}).to_string())
    );
    socket.send_frame(&Message::Ping(b"hi".to_vec()));
    assert_eq!(socket.receive(), Message::Pong(b"hi".to_vec()));
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(transcript.lines().count(), 1, "only the header");
}

/// The parity script of this slice: open, a chip, a straight, a split, a corner, a refused
/// target, a quote, a commit; then Turbo (`>`) and a second book on red at it.
fn parity_script() -> Vec<(&'static str, Value)> {
    vec![
        ("open_table", json!({"game": "american-roulette"})),
        ("select_chip", json!({"value": 100})),
        ("place", json!({"target": "straight-17"})),
        ("place", json!({"target": "split-17-20"})),
        ("place", json!({"target": "corner-17"})),
        ("quote", json!({})),
        ("place", json!({"target": "no-such-target"})),
        ("commit", json!({})),
        ("set_rate", json!({"rate": "turbo"})),
        ("select_chip", json!({"value": 500})),
        ("place", json!({"target": "red", "chips": 2})),
        ("commit", json!({})),
    ]
}

fn canonical(dir: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (_, records) = transcript::parse(&text).unwrap_or_else(|e| unreachable!("parse: {e}"));
    canonical_journal(&records)
}

#[test]
fn one_script_over_the_socket_and_over_mcp_gives_equal_canonical_journals() {
    let browser_dir = state_dir("parity-ws");
    let agent_dir = state_dir("parity-mcp");
    let seed = seed_file(&browser_dir);
    {
        let server = serve_with(&browser_dir, &["--seed-file", &seed]);
        let mut socket = Socket::connect(&server.url, &browser_dir);
        socket.call("state", &json!({}));
        for (tool, arguments) in parity_script() {
            socket.call(tool, &arguments);
            socket.call("state", &json!({}));
        }
    }
    {
        let server = serve_with(&agent_dir, &["--seed-file", &seed]);
        let mut client = Client::connect(&server);
        for (tool, arguments) in parity_script() {
            client.call(tool, &arguments);
        }
    }
    let browser = canonical(&browser_dir);
    let agent = canonical(&agent_dir);
    assert_eq!(browser.len(), 11, "every edit, rate and commit, no reads");
    assert_eq!(browser, agent);
    let text = Value::Array(browser).to_string();
    assert!(text.contains("\"pocket\""), "the pockets are compared");
    assert!(text.contains("\"rate_changed\""), "the rate is compared");
    assert!(
        text.contains("\"rate\":\"turbo\""),
        "the second round is committed at Turbo"
    );
    assert!(
        !std::fs::read_to_string(browser_dir.join("transcript.jsonl"))
            .unwrap_or_default()
            .contains(&"2a".repeat(32)),
        "the seed itself is never written"
    );
}

#[test]
fn a_seed_file_that_is_not_32_bytes_of_hex_is_refused() {
    let dir = state_dir("bad-seed");
    let path = dir.with_extension("seed");
    std::fs::write(&path, "not hex").unwrap_or_else(|e| unreachable!("seed: {e}"));
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["serve", "--port", "0", "--state-dir"])
        .arg(&dir)
        .arg("--seed-file")
        .arg(&path)
        .output()
        .unwrap_or_else(|e| unreachable!("spawn: {e}"));
    assert!(!output.status.success());
}
