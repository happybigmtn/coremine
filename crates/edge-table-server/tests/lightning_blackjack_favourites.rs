//! LJ-11 (grill log Q217): a favourite at Leyden Twenty-One is a saved Main amount, placed
//! all or nothing through `place_favourite`. Saved from the felt, placed onto an empty book, and
//! refused onto a non-empty book whose live limit (what the balance pays with the fee) it
//! passes, leaving the book as it was; undone as one step and placed again. The same script over MCP
//! (the stdio proxy) and over the browser's socket, on two servers of one seed, leaves equal
//! canonical journals and equal economy journals.
mod support;

use edge_table_server::transcript::{self, canonical_journal};
use serde_json::{json, Value};
use std::path::Path;
use support::{serve_with, socket::Socket, state_dir, Client, Server};

const GAME: &str = "lightning-blackjack";
const MAIN: &str = "hand-1.main";
const DONATION: i64 = 1_000_000_000;

fn seeded_server(dir: &Path) -> Server {
    let seed = dir.join("fixed-seed");
    std::fs::write(&seed, "11".repeat(32)).unwrap_or_else(|e| unreachable!("seed: {e}"));
    let clock = dir.join("clock-offset");
    std::fs::write(&clock, "0").unwrap_or_else(|e| unreachable!("clock: {e}"));
    let server = serve_with(
        dir,
        &[
            "--seed-file",
            seed.to_str().unwrap_or_default(),
            "--house-donation",
            &DONATION.to_string(),
            "--clock-file",
            clock.to_str().unwrap_or_default(),
        ],
    );
    std::fs::write(&clock, "86401").unwrap_or_else(|e| unreachable!("advance clock: {e}"));
    server
}

/// The script, through `call`; returns the replies that carry its checks.
fn script(call: &mut dyn FnMut(&str, &Value) -> Value) -> Vec<Value> {
    call("account", &json!({}));
    call("open_table", &json!({"game": GAME}));
    call("select_chip", &json!({"value": 10_000}));
    call("place", &json!({"target": MAIN, "chips": 3}));
    let saved = call("save_favourite", &json!({"name": "Three hundred"}));
    let id = saved["ok"]["favourite"]["id"].clone();
    call("clear", &json!({}));
    let placed = call("place_favourite", &json!({"id": id}));
    let refused = call("place_favourite", &json!({"id": id}));
    let undone = call("undo", &json!({}));
    let again = call("place_favourite", &json!({"id": id}));
    let listed = call("favourites", &json!({}));
    vec![saved, placed, refused, undone, again, listed]
}

fn main_of(reply: &Value) -> Value {
    reply["state"]["book"][MAIN].clone()
}

fn assert_script(replies: &[Value], transport: &str) {
    let [saved, placed, refused, undone, again, listed] = replies else {
        unreachable!("six replies")
    };
    let favourite = &saved["ok"]["favourite"];
    assert_eq!(favourite["amount"], 30_000, "{transport}: {saved}");
    assert_eq!(favourite["game"], GAME, "{transport}: {saved}");
    assert_eq!(
        favourite["book"],
        json!({MAIN: 30_000}),
        "{transport}: {saved}"
    );
    // A one-target book names its target, so the drawer reads "3 chips · Main · 300.00".
    assert_eq!(
        favourite["numbers"],
        json!(["Main"]),
        "{transport}: {saved}"
    );
    assert_eq!(favourite["chips"], 3, "{transport}: {saved}");
    assert_eq!(main_of(placed), 30_000, "{transport}: {placed}");
    // All or nothing: the second favourite would need 600.00 more with its fee.
    assert_eq!(
        refused["refused"]["rule"], "insufficient_balance",
        "{transport}: {refused}"
    );
    assert_eq!(
        main_of(refused),
        30_000,
        "{transport}: the book is unchanged: {refused}"
    );
    assert!(
        refused["refused"]["live_limit"].is_number(),
        "{transport}: {refused}"
    );
    // The favourite is one undo step.
    assert!(
        undone["state"]["book"].get(MAIN).is_none(),
        "{transport}: {undone}"
    );
    assert_eq!(main_of(again), 30_000, "{transport}: {again}");
    assert_eq!(
        listed["ok"]["favourites"].as_array().map(Vec::len),
        Some(1),
        "{transport}"
    );
}

fn journals(dir: &Path) -> (Vec<Value>, Vec<Value>) {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (_, records) = transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let economy = support::journal(dir)
        .0
        .iter()
        .map(|envelope| {
            // The genesis is each server's own start time; every other field is the script's.
            let mut event = json!(envelope.event);
            if let Some(object) = event.as_object_mut() {
                object.remove("genesis");
            }
            event
        })
        .collect();
    (canonical_journal(&records), economy)
}

#[test]
fn a_favourite_saved_placed_and_refused_whole_leaves_equal_journals_over_mcp_and_the_socket() {
    let mcp_dir = state_dir("lj-favourites-mcp");
    let mcp_server = seeded_server(&mcp_dir);
    let mut agent = Client::connect(&mcp_server);
    let replies = script(&mut |tool, arguments| agent.call(tool, arguments));
    assert_script(&replies, "mcp");

    let socket_dir = state_dir("lj-favourites-socket");
    let socket_server = seeded_server(&socket_dir);
    let mut browser = Socket::connect(&socket_server.url, &socket_dir);
    let replies = script(&mut |tool, arguments| browser.call(tool, arguments));
    assert_script(&replies, "socket");

    drop(agent);
    drop(browser);
    drop(mcp_server);
    drop(socket_server);
    let (mcp, mcp_economy) = journals(&mcp_dir);
    let (socket, socket_economy) = journals(&socket_dir);
    assert!(mcp
        .iter()
        .any(|entry| entry["command"]["command"] == "place_favourite"
            || entry.to_string().contains("place_favourite")));
    assert_eq!(mcp, socket, "canonical journals");
    assert_eq!(mcp_economy, socket_economy, "economy journals");
}
