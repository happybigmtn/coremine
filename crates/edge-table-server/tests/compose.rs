//! Composing any book (CM-43): every book command of the agent protocol, parsed by the one
//! tool grammar both transports share (`tools::command`) and executed by the Table Server
//! core on the local ledger. Assertions are on the reply (ok or a refusal value), the public
//! events and the served snapshot.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};

/// The development balance a fresh local ledger seats the player with: 1,000.00.
const START: i64 = 100_000;

struct Table(TableServer);

impl Table {
    fn open() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), [7; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock),
        );
        let mut table = Self(server);
        table.call("open_table", &json!({"game": "american-roulette"}));
        table
    }

    /// One tool call, through the same parser MCP and the browser's socket use.
    fn call(&mut self, tool: &str, args: &Value) -> Value {
        let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
        self.0.execute("test", command).to_json()
    }

    fn book(&mut self) -> Value {
        self.call("state", &json!({}))["state"]["book"].clone()
    }
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events: {reply}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_neighbour_bundle_is_one_edit_and_one_undo() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 100}));
    let placed = table.call("place_neighbours", &json!({"centre": "17", "count": 2}));
    assert!(placed["ok"].is_object(), "{placed}");
    assert_eq!(kinds(&placed), ["book_changed"]);
    // 17 and two wheel neighbours each side: 20, 32 | 17 | 5, 22.
    assert_eq!(
        placed["state"]["book"],
        json!({"straight-17": 100, "straight-20": 100, "straight-22": 100, "straight-32": 100, "straight-5": 100})
    );
    assert_eq!(placed["state"]["total_bet"], 500);
    assert_eq!(placed["state"]["balance"], START - 500);
    assert_eq!(placed["events"][0]["command"], "place_neighbours");

    let undone = table.call("undo", &json!({}));
    assert_eq!(undone["events"][0]["command"], "undo");
    assert_eq!(undone["state"]["book"], json!({}));
    assert_eq!(undone["state"]["balance"], START);
}

#[test]
fn neighbours_wrap_the_wheel_and_keep_0_and_00_apart() {
    let mut table = Table::open();
    let placed = table.call("place_neighbours", &json!({"centre": "00", "count": 1}));
    assert_eq!(
        placed["state"]["book"],
        json!({"straight-00": 10, "straight-1": 10, "straight-27": 10})
    );
    let zero = table.call("place_neighbours", &json!({"centre": "0", "count": 0}));
    assert_eq!(zero["events"][0]["book"]["straight-0"], 10);
}

#[test]
fn a_neighbour_count_outside_0_to_9_or_an_unknown_centre_is_refused_as_a_value() {
    let mut table = Table::open();
    let wide = table.call("place_neighbours", &json!({"centre": "17", "count": 10}));
    assert_eq!(wide["refused"]["rule"], "neighbour_count");
    assert_eq!(kinds(&wide), ["refused"]);
    let unknown = table.call("place_neighbours", &json!({"centre": "37", "count": 2}));
    assert_eq!(unknown["refused"]["rule"], "unknown_target");
    assert_eq!(table.book(), json!({}));
}

#[test]
fn remove_takes_one_chip_of_the_selected_value_off_the_target() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 100}));
    table.call("place", &json!({"target": "red", "chips": 3}));
    let removed = table.call("remove", &json!({"target": "red"}));
    assert_eq!(removed["events"][0]["command"], "remove");
    assert_eq!(removed["state"]["book"], json!({"red": 200}));
    assert_eq!(removed["state"]["balance"], START - 200);
    let empty = table.call("remove", &json!({"target": "black"}));
    assert_eq!(empty["refused"]["rule"], "nothing_on_target");
}

#[test]
fn clear_empties_the_book_and_undo_restores_it() {
    let mut table = Table::open();
    table.call("place", &json!({"target": "straight-17"}));
    table.call("place", &json!({"target": "corner-17"}));
    let cleared = table.call("clear", &json!({}));
    assert_eq!(cleared["events"][0]["command"], "clear");
    assert_eq!(cleared["state"]["book"], json!({}));
    assert_eq!(cleared["state"]["balance"], START);
    let restored = table.call("undo", &json!({}));
    assert_eq!(
        restored["state"]["book"],
        json!({"straight-17": 10, "corner-17": 10})
    );
    let nothing = Table::open().call("undo", &json!({}));
    assert_eq!(nothing["refused"]["rule"], "nothing_to_undo");
}

#[test]
fn rebet_reserves_the_previous_book_without_committing() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 100}));
    table.call("place", &json!({"target": "red"}));
    table.call("place", &json!({"target": "dozen-2"}));
    let refused = table.call("rebet", &json!({}));
    assert_eq!(refused["refused"]["rule"], "book_not_empty");
    table.call("commit", &json!({}));
    let rebet = table.call("rebet", &json!({}));
    assert_eq!(kinds(&rebet), ["book_changed"], "a rebet commits nothing");
    assert_eq!(rebet["events"][0]["command"], "rebet");
    assert_eq!(rebet["state"]["book"], json!({"red": 100, "dozen-2": 100}));
    assert_eq!(rebet["state"]["phase"], "open");
}

#[test]
fn double_doubles_every_target() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 100}));
    table.call("place", &json!({"target": "red"}));
    table.call("place", &json!({"target": "straight-0"}));
    let doubled = table.call("double", &json!({}));
    assert_eq!(doubled["events"][0]["command"], "double");
    assert_eq!(
        doubled["state"]["book"],
        json!({"red": 200, "straight-0": 200})
    );
    assert_eq!(doubled["ok"]["capped"], json!([]));
    let empty = Table::open().call("double", &json!({}));
    assert_eq!(empty["refused"]["rule"], "empty_book");
}

#[test]
fn double_names_each_target_held_at_its_maximum_and_refuses_when_none_can_grow() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 10_000}));
    // 17 holds 300.00 of its 500.00 maximum; red 100.00.
    table.call("place", &json!({"target": "straight-17", "chips": 3}));
    table.call("place", &json!({"target": "red"}));
    let doubled = table.call("double", &json!({}));
    assert_eq!(
        doubled["state"]["book"],
        json!({"straight-17": 50_000, "red": 20_000})
    );
    assert_eq!(
        doubled["ok"]["capped"],
        json!([{"target": "straight-17", "rule": "target_limit", "reason": "Per-target limit reached", "live_limit": 50_000}])
    );

    let mut full = Table::open();
    full.call("select_chip", &json!({"value": 10_000}));
    full.call("place", &json!({"target": "straight-17", "chips": 5}));
    let refused = full.call("double", &json!({}));
    assert_eq!(refused["refused"]["rule"], "target_limit");
    assert_eq!(refused["refused"]["live_limit"], 50_000);
    assert_eq!(kinds(&refused), ["refused"]);
    assert_eq!(full.book(), json!({"straight-17": 50_000}));
}

#[test]
fn a_placement_past_a_maximum_is_refused_with_the_rule_and_the_limit() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 50_000}));
    table.call("place", &json!({"target": "straight-17"}));
    let refused = table.call("place", &json!({"target": "straight-17"}));
    assert_eq!(refused["refused"]["rule"], "target_limit");
    assert_eq!(refused["refused"]["live_limit"], 50_000);
    let over = table.call("place", &json!({"target": "red", "chips": 2}));
    assert_eq!(over["refused"]["rule"], "insufficient_balance");
    assert_eq!(over["refused"]["live_limit"], START - 50_000);
}

/// A refusal's reason names the rule in words; the amount it ran into travels as
/// `live_limit`, in atomic units beside the table's unit, so no reason writes an atomic
/// amount that a reader would take for whole units.
#[test]
fn a_refusal_reason_writes_no_atomic_amount() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 50_000}));
    table.call("place", &json!({"target": "straight-17"}));
    let limit = table.call("place", &json!({"target": "straight-17"}));
    assert_eq!(limit["refused"]["reason"], "Per-target limit reached");
    assert_eq!(limit["refused"]["live_limit"], 50_000);

    let unavailable = table.call("select_chip", &json!({"value": 20}));
    assert_eq!(unavailable["refused"]["rule"], "chip_unavailable");
    assert_eq!(
        unavailable["refused"]["reason"],
        "That chip is not offered at this table"
    );

    table.call("place", &json!({"target": "straight-18"}));
    let unaffordable = table.call("select_chip", &json!({"value": 50_000}));
    assert_eq!(unaffordable["refused"]["rule"], "chip_unaffordable");
    assert_eq!(
        unaffordable["refused"]["reason"],
        "That chip is above the balance"
    );
    assert_eq!(unaffordable["refused"]["live_limit"], 0);
}

#[test]
fn quote_of_a_target_gives_the_tooltip_name_payout_maximum_and_cost() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 100}));
    table.call("place", &json!({"target": "split-17-20", "chips": 2}));
    let reply = table.call("quote", &json!({"target": "split-17-20"}));
    let target = &reply["ok"]["target"];
    assert_eq!(target["id"], "split-17-20", "{reply}");
    assert_eq!(target["name"], "Split 17/20");
    assert_eq!(target["payout"], 17);
    assert!(
        target.get("payout_line").is_none(),
        "an exact n:1 payout has no printed line: {target}"
    );
    assert_eq!(target["stake"], 200);
    assert_eq!(target["chip"], 100);
    assert_eq!(target["limit"], 100_000);
    // The most this target can still take: under its maximum, the balance and the economy.
    let live = target["live_maximum"].as_i64().unwrap_or_default();
    assert!(live > 0 && live <= 100_000 - 200, "{target}");
    assert!(target["live_rule"].is_string(), "{target}");
    // The cost row: the selected chip on this target alone, priced by the ledger.
    assert_eq!(target["cost"]["stake"], 100);
    assert!(target["cost"]["expected_cost"].is_string(), "{target}");
    assert_eq!(target["admissibility"], json!({"ok": true}));
    assert_eq!(kinds(&reply), Vec::<String>::new(), "a quote is a read");

    let unknown = table.call("quote", &json!({"target": "straight-37"}));
    assert_eq!(unknown["refused"]["rule"], "unknown_target");
}

#[test]
fn quote_of_a_full_target_says_why_one_more_chip_would_be_refused() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 50_000}));
    table.call("place", &json!({"target": "straight-17"}));
    let reply = table.call("quote", &json!({"target": "straight-17"}));
    let target = &reply["ok"]["target"];
    assert_eq!(target["live_maximum"], 0, "{reply}");
    assert_eq!(target["admissibility"]["refused"]["rule"], "target_limit");
}

#[test]
fn every_book_tool_is_listed() {
    let names: Vec<String> = tools::list()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect();
    for tool in [
        "place_neighbours",
        "remove",
        "undo",
        "clear",
        "rebet",
        "double",
    ] {
        assert!(names.iter().any(|name| name == tool), "{tool} missing");
    }
    let quote = tools::list()
        .into_iter()
        .find(|tool| tool["name"] == "quote")
        .unwrap_or_default();
    assert!(quote["inputSchema"]["properties"]["target"].is_object());
}

#[test]
fn the_book_quote_names_the_minimum_stake() {
    let mut table = Table::open();
    table.call("place", &json!({"target": "red"}));
    let quote = table.call("quote", &json!({}));
    // The local ledger's minimum is one atomic unit (ECONOMY D22), below every stake step.
    assert_eq!(quote["ok"]["quote"]["minimum_stake"], 1, "{quote}");
}
