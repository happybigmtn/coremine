//! Favourites follow the identity (CM-23, spec story 127, grill log Q25): kept by the Table
//! Server, so a favourite saved from the browser's socket is listed and placed by the same
//! identity's agent over MCP, another identity never sees it, and a watcher reads but never
//! saves. Drives the real binary.
mod support;

use serde_json::{json, Value};
use support::{
    reach::{issue, Mcp},
    serve,
    socket::{authority, Socket},
    state_dir,
};

#[test]
fn a_favourite_saved_in_the_browser_is_listed_and_placed_over_mcp_by_the_same_identity() {
    let dir = state_dir("favourites-transports");
    let alice = issue(
        &dir,
        &["--name", "alice", "--label", "human", "--role", "writer"],
    );
    let bob = issue(
        &dir,
        &["--name", "bob", "--label", "agent", "--role", "writer"],
    );
    let eve = issue(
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

    // The browser: compose a book, save it, clear the felt.
    let mut browser = Socket::open(&server.url, &alice).unwrap_or_else(|c| unreachable!("{c:?}"));
    browser.call("open_table", &json!({"game": "american-roulette"}));
    browser.call("select_chip", &json!({"value": 100}));
    browser.call("place", &json!({"target": "straight-17", "chips": 2}));
    browser.call("place", &json!({"target": "corner-17"}));
    let saved = browser.call("save_favourite", &json!({"name": "Around 17"}));
    let id = saved["ok"]["favourite"]["id"].clone();
    assert!(id.is_string(), "{saved}");
    browser.call("clear", &json!({}));

    // The same identity's agent over MCP: listed, then placed in one call.
    let authority = authority(&server.url);
    let mut agent = Mcp::open(&authority, &alice).unwrap_or_else(|s| unreachable!("{s}"));
    let listed = agent.call("favourites", &json!({}));
    let favourites = listed["ok"]["favourites"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(favourites.len(), 1, "{listed}");
    assert_eq!(favourites[0]["id"], id);
    assert_eq!(favourites[0]["name"], "Around 17");
    assert_eq!(favourites[0]["amount"], 300);
    assert_eq!(favourites[0]["numbers"], json!(["17", "18", "20", "21"]));
    let placed = agent.call("place_favourite", &json!({"id": id}));
    assert_eq!(
        placed["state"]["book"],
        json!({"straight-17": 200, "corner-17": 100}),
        "{placed}"
    );
    let committed = agent.call("commit", &json!({}));
    assert!(committed["ok"]["intent"].is_number(), "{committed}");

    // The browser sees the agent's placement and spin in its own session.
    let state = browser.call("state", &json!({}));
    assert_eq!(state["state"]["history"].as_array().map(Vec::len), Some(1));

    // Another identity has favourites of its own.
    let mut other = Mcp::open(&authority, &bob).unwrap_or_else(|s| unreachable!("{s}"));
    assert_eq!(
        other.call("favourites", &json!({}))["ok"]["favourites"],
        json!([])
    );

    // A watcher of alice's session reads her list but cannot change it.
    let mut watcher = Mcp::open(&authority, &eve).unwrap_or_else(|s| unreachable!("{s}"));
    let seen: Value = watcher.call("favourites", &json!({}));
    assert_eq!(seen["ok"]["favourites"].as_array().map(Vec::len), Some(1));
    for (tool, args) in [
        ("save_favourite", json!({})),
        ("delete_favourite", json!({"id": id})),
        ("place_favourite", json!({"id": id})),
    ] {
        let refused = watcher.call(tool, &args);
        assert_eq!(refused["refused"]["rule"], "role", "{tool}: {refused}");
    }
    let stats = watcher.call("statistics", &json!({"window": 50}));
    assert_eq!(
        stats["ok"]["statistics"]["spins"], 1,
        "a watcher reads the statistics: {stats}"
    );
}
