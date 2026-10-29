//! Tokens travel (spec "Tokens travel", ADR 0015): only in an `Authorization` header or a
//! socket's first message, never in a URL or a cookie; the browser exchanges its identity
//! token once for a 15-minute session token refreshed over the socket; and no token, of
//! either kind, is ever written to a transcript, a journal, a log or the status output.
mod support;

use edge_table_server::{backend::IdentityId, identity::SessionTokens};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use support::{
    reach::{identity, issue, send, Mcp},
    serve,
    socket::{authority, upgrade, Socket},
    state_dir, Client,
};

fn hex64(value: &Value) -> String {
    let token = value.as_str().unwrap_or_default().to_owned();
    assert!(
        token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "{value}"
    );
    token
}

#[test]
fn the_browser_exchanges_its_identity_token_for_a_session_token_and_refreshes_it() {
    let dir = state_dir("tokens-exchange");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let server = serve(&dir);
    let mut first = Socket::open(&server.url, &alice).unwrap_or_else(|c| unreachable!("{c:?}"));
    let welcome = &first.welcome["authenticated"];
    assert_eq!(
        welcome["identity"],
        json!({"name": "alice", "label": "human", "role": "writer"})
    );
    assert_eq!(welcome["expires_in"], 900, "15 minutes");
    let session = hex64(&welcome["session_token"]);
    assert_ne!(session, alice);

    // A reconnect authenticates with the session token, never the identity token again.
    let mut again = Socket::open(&server.url, &session).unwrap_or_else(|c| unreachable!("{c:?}"));
    assert_eq!(again.welcome["authenticated"]["identity"]["name"], "alice");
    again.call("open_table", &json!({"game": "american-roulette"}));

    first.send(&json!({"refresh": {}}));
    let refreshed: Value = match first.receive() {
        edge_table_server::websocket::Message::Text(text) => {
            serde_json::from_str(&text).unwrap_or_default()
        }
        other => unreachable!("{other:?}"),
    };
    let renewed = hex64(&refreshed["session"]["session_token"]);
    assert_ne!(renewed, session);
    assert_eq!(refreshed["session"]["expires_in"], 900);
    assert!(Socket::open(&server.url, &renewed).is_ok());
    let state = first.call("state", &json!({}));
    assert_eq!(
        state["state"]["table"]["game"], "american-roulette",
        "one session"
    );

    identity(&dir, &["revoke", "--name", "alice"]).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(
        Socket::open(&server.url, &renewed).err(),
        Some(Some(4401)),
        "revoked"
    );
    first.send(&json!({"id": 9, "tool": "state", "arguments": {}}));
    assert_eq!(
        first.receive(),
        edge_table_server::websocket::Message::Close(Some(4401)),
        "an open socket of a revoked identity is closed"
    );
}

#[test]
fn a_session_token_expires_after_15_minutes() {
    let mut tokens = SessionTokens::default();
    let start = Instant::now();
    let (token, expires) = tokens
        .issue(IdentityId(4), start)
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(expires - start, Duration::from_secs(900));
    let just_before = start + Duration::from_secs(899);
    assert_eq!(
        tokens.authenticate(&token, just_before).map(|t| t.0),
        Some(IdentityId(4))
    );
    assert_eq!(tokens.authenticate(&token, expires), None);
    assert_eq!(tokens.authenticate(&"0".repeat(64), start), None);
}

#[test]
fn a_token_in_a_url_or_a_cookie_is_ignored() {
    let dir = state_dir("tokens-url");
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
    let host = [("Host", authority.as_str()), ("Connection", "close")];
    let init = support::reach::INIT;
    for path in [
        format!("/mcp?token={alice}"),
        format!("/mcp?access_token={alice}"),
        format!("/mcp?authorization=Bearer%20{alice}"),
    ] {
        assert_eq!(
            send(&authority, "POST", &path, &host, init).status,
            "401",
            "{path}"
        );
    }
    let cookie = format!("token={alice}; auth={alice}");
    let with_cookie = [
        ("Host", authority.as_str()),
        ("Cookie", cookie.as_str()),
        ("Connection", "close"),
    ];
    assert_eq!(
        send(&authority, "POST", "/mcp", &with_cookie, init).status,
        "401"
    );
    let status_path = format!("/status?token={status}");
    assert_eq!(
        send(&authority, "GET", &status_path, &host, "").status,
        "401"
    );

    // A socket opened at /ws?auth=<token> is still unauthenticated until its first message.
    let (code, stream) = upgrade(&authority, &[("Host", &authority)]);
    assert_eq!(code, "101");
    let mut socket = Socket::from_stream(stream.unwrap_or_else(|| unreachable!("upgrade")));
    socket.send(&json!({"id": 1, "tool": "state", "arguments": {}}));
    assert_eq!(
        socket.receive(),
        edge_table_server::websocket::Message::Close(Some(4401))
    );
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    assert_eq!(transcript.lines().count(), 1, "nothing reached a session");
}

/// Every file in `dir` and below, as text.
fn files(dir: &std::path::Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            let text =
                String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).into_owned();
            out.push((path.display().to_string(), text));
        }
    }
    out
}

/// The journey's identities and the tokens issued for them.
struct Issued {
    agent_file: std::path::PathBuf,
    agent: String,
    alice: String,
    watcher: String,
    status: String,
}

fn issue_journey_identities(dir: &std::path::Path) -> Issued {
    let tokens_dir = dir.with_extension("tokens");
    let _ = std::fs::remove_dir_all(&tokens_dir);
    std::fs::create_dir_all(&tokens_dir).unwrap_or_else(|e| unreachable!("{e}"));
    let agent_file = tokens_dir.join("bot.token");
    let bot = [
        "add", "--name", "bot", "--label", "agent", "--role", "writer",
    ];
    let mut no_value = bot.to_vec();
    no_value.push("--token-file");
    assert!(
        identity(dir, &no_value).is_err(),
        "--token-file needs a value"
    );
    let agent_path = agent_file.to_string_lossy().into_owned();
    let mut with_file = no_value.clone();
    with_file.push(&agent_path);
    let shown = identity(dir, &with_file).unwrap_or_else(|e| unreachable!("{e}"));
    let agent = std::fs::read_to_string(&agent_file)
        .unwrap_or_default()
        .trim()
        .to_owned();
    assert!(
        !shown.contains(&agent),
        "a token written to a file is not also shown"
    );
    let alice = issue(
        dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let watcher = issue(
        dir,
        &[
            "--name",
            "eve",
            "--label",
            "human",
            "--role",
            "watcher",
            "--sessions",
            "bot",
        ],
    );
    let status = issue(
        dir,
        &["--name", "indexer", "--label", "agent", "--role", "status"],
    );
    Issued {
        agent_file,
        agent,
        alice,
        watcher,
        status,
    }
}

/// Plays the journey and returns the session tokens it was given and the status body.
fn play_journey(server: &support::Server, issued: &Issued) -> (Vec<String>, String) {
    let authority = authority(&server.url);
    let mut sessions = Vec::new();
    // The agent plays over the stdio proxy, as a local agent host would.
    let mut client = Client::connect_with(server, &issued.agent_file);
    client.call("open_table", &json!({"game": "american-roulette"}));
    client.call("place", &json!({"target": "red"}));
    client.call("commit", &json!({}));
    // The human plays in a socket, reconnects with its session token and refreshes it.
    let first = Socket::open(&server.url, &issued.alice).unwrap_or_else(|c| unreachable!("{c:?}"));
    let session = hex64(&first.welcome["authenticated"]["session_token"]);
    sessions.push(session.clone());
    let mut human = Socket::open(&server.url, &session).unwrap_or_else(|c| unreachable!("{c:?}"));
    sessions.push(hex64(&human.welcome["authenticated"]["session_token"]));
    human.call("open_table", &json!({"game": "american-roulette"}));
    human.call("place", &json!({"target": "straight-17"}));
    human.call("commit", &json!({}));
    human.send(&json!({"refresh": true}));
    if let edge_table_server::websocket::Message::Text(text) = human.receive() {
        let refreshed: Value = serde_json::from_str(&text).unwrap_or_default();
        sessions.push(hex64(&refreshed["session"]["session_token"]));
    }
    // A watcher, and attempts with tokens in the wrong places.
    let mut eve = Mcp::open(&authority, &issued.watcher).unwrap_or_else(|s| unreachable!("{s}"));
    eve.call("place", &json!({"target": "red"}));
    eve.call("state", &json!({}));
    let host = [("Host", authority.as_str()), ("Connection", "close")];
    let in_url = format!("/mcp?token={}", issued.alice);
    send(&authority, "POST", &in_url, &host, support::reach::INIT);
    let wrong = format!("Bearer {}", "f".repeat(64));
    let headers = [
        ("Host", authority.as_str()),
        ("Authorization", &wrong),
        ("Connection", "close"),
    ];
    send(&authority, "POST", "/mcp", &headers, support::reach::INIT);
    let bearer = format!("Bearer {}", issued.status);
    let headers = [
        ("Host", authority.as_str()),
        ("Authorization", &bearer),
        ("Connection", "close"),
    ];
    let status_body = send(&authority, "GET", "/status", &headers, "").body;
    assert!(status_body.contains("\"alice\""), "{status_body}");
    (sessions, status_body)
}

#[test]
fn no_token_appears_in_a_journeys_transcript_journal_logs_or_status() {
    let dir = state_dir("tokens-grep");
    let issued = issue_journey_identities(&dir);
    let server = serve(&dir);
    let (sessions, status_body) = play_journey(&server, &issued);
    let listed = identity(&dir, &["list"]).unwrap_or_default();
    let log = server.log();
    assert!(log.contains("listening on"), "the log was captured: {log}");

    let mut outputs = files(&dir);
    outputs.retain(|(path, _)| !path.ends_with("/token"));
    outputs.push(("server log".into(), log));
    outputs.push(("GET /status".into(), status_body));
    outputs.push(("identity list".into(), listed));
    let names: Vec<&str> = outputs.iter().map(|(path, _)| path.as_str()).collect();
    for file in ["transcript.jsonl", "journal.jsonl", "identities.json"] {
        assert!(names.iter().any(|p| p.ends_with(file)), "{file}: {names:?}");
    }
    let mut secrets = vec![
        issued.agent.clone(),
        issued.alice.clone(),
        issued.watcher.clone(),
        issued.status.clone(),
    ];
    secrets.extend(sessions);
    assert_eq!(secrets.len(), 7);
    for secret in &secrets {
        for (path, text) in &outputs {
            assert!(!text.contains(secret.as_str()), "a token appears in {path}");
        }
    }
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    for name in ["bot", "alice", "eve"] {
        assert!(
            transcript.contains(&format!("\"identity\":\"{name}\"")),
            "the journey is in the transcript: {name}"
        );
    }
}
