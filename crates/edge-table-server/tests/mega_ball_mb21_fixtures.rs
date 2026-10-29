//! MB-21's server-built fixtures (CR-MB1: the funded local ledger admits one card per draw): the
//! refusals the browser's refusal journeys show, built by the server and committed beside the
//! package (`web/src/games/mega-ball/bundles/fixtures/server-built.json`), so the browser's
//! tests show the server's own rules and texts for books the local ledger cannot reach. Books of
//! many cards are composed on the module with a fixture house; the house's own refusal and the
//! empty draw are the funded local server's, over MCP. `EDGE_WRITE_FIXTURES=1` rewrites the file.
mod support;

use edge_table_server::{
    game::{GameCommand, GameModule},
    games::mega_ball::BallDraw,
    protocol::Refusal,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use support::{serve_with, state_dir, Client};

const SEED: u64 = 0x6d62_0021;

fn place(n: u32) -> GameCommand {
    GameCommand::Place {
        target: "cards".into(),
        chips: n,
    }
}

fn chip(value: i64) -> GameCommand {
    GameCommand::SelectChip { value }
}

fn ok(table: &mut BallDraw, command: &GameCommand) {
    if let Err(refusal) = table.command(command) {
        unreachable!("{command:?} refused: {refusal:?}");
    }
}

fn refused(table: &mut BallDraw, command: &GameCommand) -> Value {
    match table.command(command) {
        Err(Refusal {
            rule,
            reason,
            live_limit,
            ..
        }) => json!({"rule": rule, "reason": reason, "live_limit": live_limit}),
        Ok(edit) => unreachable!("{command:?} accepted: {edit:?}"),
    }
}

/// The quote's refusal of a bundle (`added`), as `quote({target})` carries it.
fn quoted(table: &BallDraw, target: &str) -> Value {
    let quote = table
        .target_quote(target)
        .unwrap_or_else(|r| unreachable!("{target}: {r:?}"));
    match quote.added {
        Err(Refusal {
            rule,
            reason,
            live_limit,
            ..
        }) => json!({"rule": rule, "reason": reason, "live_limit": live_limit}),
        Ok(_) => Value::Null,
    }
}

fn admitting(spendable: i64) -> BallDraw {
    BallDraw::fixture(SEED, spendable, |_, _| Ok(()))
}

fn built() -> Value {
    // 401 cards: 400 held at 0.01, then one more.
    let mut full = admitting(100_000_000);
    ok(&mut full, &chip(1));
    ok(&mut full, &place(400));
    let card_limit = refused(&mut full, &place(1));
    let card_limit_quote = quoted(&full, "cards");

    // 101 cards at 100.00: the round stake limit.
    let mut dear = admitting(100_000_000);
    ok(&mut dear, &chip(10_000));
    ok(&mut dear, &place(100));
    let round_stake = refused(&mut dear, &place(1));
    let round_stake_quote = quoted(&dear, "cards:10");

    // More cards than the balance pays for.
    let mut poor = admitting(50);
    ok(&mut poor, &chip(1));
    let balance = refused(&mut poor, &place(51));
    let balance_quote = quoted(&poor, "cards:100");

    // The house, live: the funded local server admits one 0.01 card and refuses a second.
    let dir = state_dir("mb21-fixtures-house");
    let server = serve_with(&dir, &["--funded-local"]);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": "mega-ball"}));
    client.call("select_chip", &json!({"value": 1}));
    let empty_draw = client.call("commit", &json!({}))["refused"].clone();
    let first = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(first["ok"].is_object(), "one card is admitted: {first}");
    let house = client.call("place", &json!({"target": "cards", "chips": 1}))["refused"].clone();
    let house_quote = client.call("quote", &json!({"target": "cards:10"}))["ok"]["target"]
        ["admissibility"]["refused"]
        .clone();
    drop(server);

    json!({
        "source": "crates/edge-table-server/tests/mega_ball_mb21_fixtures.rs",
        "card_limit": {"press": card_limit, "quote": card_limit_quote, "held": 400, "price": 1},
        "round_stake": {"press": round_stake, "quote": round_stake_quote, "held": 100, "price": 10_000},
        "balance": {"press": balance, "quote": balance_quote, "held": 0, "price": 1, "spendable": 50},
        "house": {"press": house, "quote": house_quote, "held": 1, "price": 1},
        "empty_draw": {"press": empty_draw},
    })
}

#[test]
fn the_browser_refusal_fixtures_are_the_servers() {
    let built = built();
    for case in ["card_limit", "round_stake", "balance", "house"] {
        let press = &built[case]["press"];
        assert!(press["rule"].is_string(), "{case}: {press}");
        assert!(press["reason"].is_string(), "{case}: {press}");
        assert!(
            built[case]["quote"]["rule"].is_string(),
            "{case} quote: {}",
            built[case]["quote"]
        );
    }
    assert_eq!(built["card_limit"]["press"]["rule"], "card_limit");
    assert_eq!(built["round_stake"]["press"]["rule"], "table_limit");
    assert_eq!(built["balance"]["press"]["rule"], "insufficient_balance");
    assert_eq!(
        built["empty_draw"]["press"]["reason"],
        "Buy a card before drawing"
    );
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/mega-ball/bundles/fixtures/server-built.json");
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&built).unwrap_or_default()
    );
    if std::env::var_os("EDGE_WRITE_FIXTURES").is_some() {
        std::fs::write(&path, &text).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        committed, text,
        "the committed fixtures are the server's (EDGE_WRITE_FIXTURES=1)"
    );
}
