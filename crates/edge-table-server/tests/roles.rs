//! Roles (spec "Identities", ADR 0015): a writer bets on its own session; a watcher reads
//! the sessions it is scoped to and never bets; a status reader reads `/status` and nothing
//! else. Refusals of a role are values on a session, and statuses before one.
mod support;

use serde_json::json;
use support::{
    reach::{issue, send, Mcp},
    serve,
    socket::{authority, Socket},
    state_dir,
};

#[test]
fn a_watcher_sees_the_writers_session_and_cannot_bet() {
    let dir = state_dir("roles-watcher");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let watcher = issue(
        &dir,
        &[
            "--name",
            "eve",
            "--label",
            "human",
            "--role",
            "watcher",
            "--sessions",
            "alice",
        ],
    );
    let server = serve(&dir);
    let authority = authority(&server.url);
    let mut writer = Mcp::open(&authority, &alice).unwrap_or_else(|s| unreachable!("{s}"));
    writer.call("open_table", &json!({"game": "american-roulette"}));
    writer.call("place", &json!({"target": "straight-17"}));

    let mut mcp = Mcp::open(&authority, &watcher).unwrap_or_else(|s| unreachable!("{s}"));
    let seen = mcp.call("state", &json!({}));
    assert_eq!(seen["state"]["book"]["straight-17"], 10, "{seen}");
    for (tool, arguments) in [
        ("place", json!({"target": "red"})),
        ("commit", json!({})),
        ("select_chip", json!({"value": 500})),
        ("open_table", json!({"game": "american-roulette"})),
        ("set_rate", json!({"rate": "turbo"})),
        (
            "decide",
            json!({"action": "hit", "target": "hand-1/1", "intent": 1, "revision": 0, "request": "w-1"}),
        ),
    ] {
        let refused = mcp.call(tool, &arguments);
        assert_eq!(refused["refused"]["rule"], "role", "{tool}: {refused}");
        assert_eq!(refused["state"]["book"], json!({"straight-17": 10}));
    }

    let mut socket = Socket::open(&server.url, &watcher).unwrap_or_else(|c| unreachable!("{c:?}"));
    assert_eq!(socket.welcome["authenticated"]["session"], "alice");
    assert_eq!(
        socket.welcome["authenticated"]["identity"]["role"],
        "watcher"
    );
    assert_eq!(
        socket.welcome["authenticated"]["writer"],
        json!({"name": "alice", "label": "human"}),
        "the browser labels the session's actor"
    );
    let refused = socket.call("commit", &json!({}));
    assert_eq!(refused["refused"]["rule"], "role", "{refused}");
    let quoted = socket.call("quote", &json!({}));
    assert!(
        quoted["ok"]["quote"]["quote_id"].is_string(),
        "a watcher reads the quote line"
    );

    let after = writer.call("state", &json!({}));
    assert_eq!(after["state"]["book"], json!({"straight-17": 10}));
    assert_eq!(
        after["state"]["phase"], "open",
        "nothing the watcher sent changed the table"
    );
    assert!(
        after["events"].as_array().is_some_and(Vec::is_empty),
        "a role refusal is no public event: {}",
        after["events"]
    );
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let attempts = transcript
        .lines()
        .filter(|line| line.contains("\"identity\":\"eve\"") && line.contains("\"rule\":\"role\""))
        .count();
    assert_eq!(
        attempts, 7,
        "every refused attempt is attributed to the watcher"
    );
}

#[test]
fn a_watcher_cannot_reach_a_session_it_is_not_scoped_to() {
    let dir = state_dir("roles-scope");
    issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    issue(
        &dir,
        &["--name", "bob", "--label", "agent", "--role", "writer"],
    );
    let watcher = issue(
        &dir,
        &[
            "--name",
            "eve",
            "--label",
            "human",
            "--role",
            "watcher",
            "--sessions",
            "alice",
        ],
    );
    let server = serve(&dir);
    assert!(Socket::open_with(&server.url, &json!({"auth": watcher, "session": "alice"})).is_ok());
    assert_eq!(
        Socket::open_with(&server.url, &json!({"auth": watcher, "session": "bob"})).err(),
        Some(Some(4403))
    );
    assert_eq!(
        Socket::open_with(&server.url, &json!({"auth": watcher, "session": "nobody"})).err(),
        Some(Some(4403))
    );
}

#[test]
fn a_status_reader_reads_status_and_nothing_else() {
    let dir = state_dir("roles-status");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let status = issue(
        &dir,
        &["--name", "indexer", "--label", "agent", "--role", "status"],
    );
    let server = serve(&dir);
    let authority = authority(&server.url);
    let get = |token: Option<&str>| {
        let bearer = token.map(|t| format!("Bearer {t}"));
        let mut headers = vec![("Host", authority.as_str()), ("Connection", "close")];
        if let Some(bearer) = &bearer {
            headers.push(("Authorization", bearer.as_str()));
        }
        send(&authority, "GET", "/status", &headers, "")
    };
    let read = get(Some(&status));
    assert_eq!(read.status, "200", "{}", read.body);
    let body = read.json();
    assert_eq!(body["server"]["backend"], "local");
    let names: Vec<&str> = body["identities"]
        .as_array()
        .map(|all| all.iter().filter_map(|i| i["name"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(names, ["alice", "indexer"]);
    assert_eq!(
        get(Some(&alice)).status,
        "403",
        "a writer is not a status reader"
    );
    assert_eq!(get(None).status, "401");
    assert_eq!(get(Some(&"0".repeat(64))).status, "401");

    assert_eq!(Mcp::open(&authority, &status).err().as_deref(), Some("403"));
    assert_eq!(Socket::open(&server.url, &status).err(), Some(Some(4403)));
}
