//! Identities (spec "Identities", ADR 0015): the identity command issues a bearer token once,
//! stored hashed, bound to the identity, its human or agent label, its role and its budgets;
//! every command is attributed to the identity that sent it.
mod support;

use serde_json::json;
use support::{
    reach::{identity, issue, Mcp},
    serve,
    socket::authority,
    state_dir,
};

#[test]
fn the_identity_command_shows_a_token_once_and_stores_only_its_hash() {
    let dir = state_dir("identity-issue");
    let token = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    assert_eq!(token.len(), 64, "{token}");
    let stored = std::fs::read_to_string(dir.join("identities.json")).unwrap_or_default();
    assert!(stored.contains("alice"), "{stored}");
    assert!(!stored.contains(&token), "the token itself is never stored");
    let listed = identity(&dir, &["list"]).unwrap_or_default();
    assert!(
        listed.contains("alice") && listed.contains("human") && listed.contains("writer"),
        "{listed}"
    );
    assert!(!listed.contains(&token));
    assert!(
        identity(
            &dir,
            &["add", "--name", "alice", "--label", "human", "--role", "writer"]
        )
        .is_err(),
        "names are unique"
    );
    assert!(identity(
        &dir,
        &["add", "--name", "bob", "--label", "robot", "--role", "writer"]
    )
    .is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("identities.json"))
            .map(|m| m.permissions().mode() & 0o777)
            .unwrap_or_default();
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn every_command_is_attributed_to_the_identity_whose_token_sent_it() {
    let dir = state_dir("identity-attribution");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let bot = issue(
        &dir,
        &["--name", "bot-1", "--label", "agent", "--role", "writer"],
    );
    let server = serve(&dir);
    let authority = authority(&server.url);
    let mut a = Mcp::open(&authority, &alice).unwrap_or_else(|s| unreachable!("alice: {s}"));
    let mut b = Mcp::open(&authority, &bot).unwrap_or_else(|s| unreachable!("bot: {s}"));
    let opened = a.call("open_table", &json!({"game": "american-roulette"}));
    let balance = opened["state"]["balance"].clone();
    a.call("place", &json!({"target": "red"}));
    let other = b.call("open_table", &json!({"game": "american-roulette"}));
    assert_eq!(
        other["state"]["book"],
        json!({}),
        "each writer has a session of its own"
    );
    assert_eq!(
        other["state"]["balance"], balance,
        "and an account of its own"
    );
    b.call("place", &json!({"target": "black"}));
    let spun = a.call("commit", &json!({}));
    assert!(spun["ok"]["intent"].is_number(), "{spun}");
    assert_eq!(spun["state"]["book"], json!({}));

    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let records: Vec<serde_json::Value> = text
        .lines()
        .skip(1)
        .map(|line| serde_json::from_str(line).unwrap_or_default())
        .collect();
    let who: Vec<(String, String, String)> = records
        .iter()
        .map(|r| {
            (
                r["identity"].as_str().unwrap_or_default().to_owned(),
                r["label"].as_str().unwrap_or_default().to_owned(),
                r["session"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let row = |i: &str, l: &str, s: &str| (i.to_owned(), l.to_owned(), s.to_owned());
    assert_eq!(
        who,
        [
            row("alice", "human", "alice"),
            row("alice", "human", "alice"),
            row("bot-1", "agent", "bot-1"),
            row("bot-1", "agent", "bot-1"),
            row("alice", "human", "alice"),
        ]
    );
    assert!(!text.contains(&alice) && !text.contains(&bot));
}

#[test]
fn a_name_issued_again_after_revocation_is_a_new_identity_with_a_fresh_session() {
    use support::socket::Socket;
    let dir = state_dir("identity-reissue");
    let old = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let server = serve(&dir);
    let socket = Socket::open(&server.url, &old).unwrap_or_else(|c| unreachable!("{c:?}"));
    let session_token = socket.welcome["authenticated"]["session_token"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let mut a = Mcp::open(&authority(&server.url), &old).unwrap_or_else(|s| unreachable!("{s}"));
    a.call("open_table", &json!({"game": "american-roulette"}));
    a.call("place", &json!({"target": "red"}));
    identity(&dir, &["revoke", "--name", "alice"]).unwrap_or_else(|e| unreachable!("{e}"));
    let new = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let ids: Vec<u64> = identity(&dir, &["list"])
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()?["id"].as_u64())
        .collect();
    assert_eq!(ids, [2], "an id is never reused");
    assert_eq!(
        Socket::open(&server.url, &session_token).err(),
        Some(Some(4401)),
        "the old identity's session token does not become the new one's"
    );
    assert_eq!(
        Mcp::open(&authority(&server.url), &old).err().as_deref(),
        Some("401")
    );
    let mut b = Mcp::open(&authority(&server.url), &new).unwrap_or_else(|s| unreachable!("{s}"));
    let fresh = b.call("state", &json!({}));
    assert_eq!(fresh["state"]["table"], serde_json::Value::Null, "{fresh}");
}

#[test]
fn a_revoked_development_identity_stays_revoked_across_a_restart() {
    let dir = state_dir("identity-dev-revoked");
    let token = {
        let _server = serve(&dir);
        std::fs::read_to_string(dir.join("token"))
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    identity(&dir, &["revoke", "--name", "dev"]).unwrap_or_else(|e| unreachable!("{e}"));
    let server = serve(&dir);
    assert_eq!(
        Mcp::open(&authority(&server.url), &token).err().as_deref(),
        Some("401"),
        "no development identity is bootstrapped once the registry exists"
    );
}

#[test]
fn an_identity_holds_a_bounded_number_of_live_session_tokens() {
    use edge_table_server::{backend::IdentityId, identity::SessionTokens};
    let mut tokens = SessionTokens::default();
    let now = std::time::Instant::now();
    let issued: Vec<String> = (0..100)
        .map(|_| {
            tokens
                .issue(IdentityId(1), now)
                .unwrap_or_else(|e| unreachable!("{e}"))
                .0
        })
        .collect();
    let live = issued
        .iter()
        .filter(|token| tokens.authenticate(token, now).is_some())
        .count();
    assert_eq!(
        live,
        edge_table_server::identity::SESSION_TOKENS_PER_IDENTITY
    );
    assert!(
        tokens.authenticate(&issued[99], now).is_some(),
        "the newest live"
    );
    assert!(
        tokens.authenticate(&issued[0], now).is_none(),
        "the oldest retired"
    );
    let other = tokens
        .issue(IdentityId(2), now)
        .unwrap_or_else(|e| unreachable!("{e}"))
        .0;
    assert!(tokens.authenticate(&other, now).is_some());
    assert!(
        tokens.authenticate(&issued[99], now).is_some(),
        "per identity"
    );
}

#[test]
fn every_writer_has_a_wallet_of_its_own_and_their_movements_export_in_order() {
    let dir = state_dir("identity-wallets");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let bot = issue(
        &dir,
        &["--name", "bot-1", "--label", "agent", "--role", "writer"],
    );
    let server = serve(&dir);
    let authority = authority(&server.url);
    let mut a = Mcp::open(&authority, &alice).unwrap_or_else(|s| unreachable!("{s}"));
    let mut b = Mcp::open(&authority, &bot).unwrap_or_else(|s| unreachable!("{s}"));
    let deposited = b.call("deposit", &json!({"amount": 2_000}));
    assert_eq!(deposited["ok"]["account"]["wallet"], 98_000, "{deposited}");
    let deposited = a.call("deposit", &json!({"amount": 500}));
    assert_eq!(deposited["ok"]["account"]["wallet"], 99_500, "{deposited}");
    assert_eq!(
        b.call("account", &json!({}))["ok"]["account"]["wallet"],
        98_000
    );
    let lines: Vec<serde_json::Value> = std::fs::read_to_string(dir.join("wallet.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_default())
        .collect();
    let moves: Vec<(u64, &str, i64)> = lines
        .iter()
        .map(|m| {
            (
                m["identity"].as_u64().unwrap_or_default(),
                m["kind"].as_str().unwrap_or_default(),
                m["balance"].as_i64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        moves,
        [
            (1, "mined", 100_000),
            (2, "mined", 100_000),
            (2, "deposit", 98_000),
            (1, "deposit", 99_500),
        ],
        "one log in the order the wallets moved"
    );
}
