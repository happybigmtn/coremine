//! DC-11, Lantern Wheel favourites (spec "Favourites", story 54, grill Q48 and Q49): a saved
//! book shows the fewest of the table's chips per stake and no numbers list; placing it is all
//! or nothing and one undo step; a favourite that cannot fit is refused whole and writes
//! nothing; and a favourite saved over the browser's socket is listed and placed by the same
//! identity over MCP. Expected values are worked from the table's chips (0.10, 0.50, 1.00,
//! 5.00, 25.00, 100.00, 500.00) and the published limits (40 at 500.00), not from the code.
mod support;

use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{GameModule, GameRegistry},
    games::dream_catcher::LanternWheel,
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use support::{serve, socket::Socket, state_dir, Client};

fn book(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
    pairs.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()
}

#[test]
fn a_favourite_counts_the_fewest_chips_per_stake_and_lists_no_numbers() {
    let module = LanternWheel::new();
    // 6.10 on 1 is 5.00 + 1.00 + 0.10, three chips; 500.00 on 40 is one chip; 0.60 on 2 is
    // 0.50 + 0.10, two chips.
    let facts = module
        .describe_book(&book(&[("one", 610), ("forty", 50_000), ("two", 60)]))
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.chips, 6);
    assert!(facts.numbers.is_empty(), "{:?}", facts.numbers);
    assert!(module.describe_book(&book(&[("seven", 10)])).is_err());
}

/// A development table for one identity, driven through the tool grammar every transport
/// shares.
struct Table(TableServer);

impl Table {
    fn open() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), [12; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "human".into(),
            },
            Box::new(clock),
        );
        let mut table = Self(server);
        table.call("open_table", &json!({"game": "dream-catcher"}));
        table
    }

    fn call(&mut self, tool: &str, args: &Value) -> Value {
        let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
        self.0.execute("test", command).to_json()
    }

    fn place(&mut self, chip: i64, target: &str) {
        self.call("select_chip", &json!({"value": chip}));
        let reply = self.call("place", &json!({"target": target}));
        assert!(reply["refused"].is_null(), "{reply}");
    }

    fn book(&mut self) -> Value {
        self.call("state", &json!({}))["state"]["book"].clone()
    }

    fn balance(&mut self) -> i64 {
        let reply = self.call("state", &json!({}));
        reply["state"]["balance"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("{reply}"))
    }
}

#[test]
fn empty_undo_refuses_without_changing_the_book_or_balance() {
    let mut table = Table::open();
    let balance = table.balance();
    let refused = table.call("undo", &json!({}));
    assert_eq!(refused["refused"]["rule"], "nothing_to_undo", "{refused}");
    assert_eq!(refused["state"]["book"], json!({}), "{refused}");
    assert_eq!(refused["state"]["balance"], balance, "{refused}");
    assert_eq!(table.book(), json!({}));
    assert_eq!(table.balance(), balance);
}

/// Composes 6.10 on 1 and 500.00 on 40 and saves it as `name`; its ID.
fn save(table: &mut Table, name: &str) -> String {
    for (chip, target) in [(500, "one"), (100, "one"), (10, "one"), (50_000, "forty")] {
        table.place(chip, target);
    }
    let saved = table.call("save_favourite", &json!({"name": name}));
    let favourite = &saved["ok"]["favourite"];
    assert_eq!(favourite["chips"], 4, "{saved}");
    assert_eq!(favourite["numbers"], json!([]), "{saved}");
    assert_eq!(favourite["amount"], 50_610, "{saved}");
    favourite["id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("{saved}"))
        .to_owned()
}

#[test]
fn a_favourite_is_placed_whole_and_taken_back_with_one_undo() {
    let mut table = Table::open();
    let id = save(&mut table, "One and forty");
    table.call("clear", &json!({}));
    table.place(50, "two");
    let placed = table.call("place_favourite", &json!({"id": id}));
    assert!(placed["refused"].is_null(), "{placed}");
    assert_eq!(
        placed["state"]["book"],
        json!({"one": 610, "two": 50, "forty": 50_000})
    );
    let changes: Vec<&Value> = placed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "book_changed")
        .collect();
    assert_eq!(changes.len(), 1, "one edit: {placed}");
    assert_eq!(changes[0]["command"], "place_favourite");
    // One undo takes the whole favourite back, and the one before it the 0.50 on 2.
    let undone = table.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"two": 50}), "{undone}");
    let undone = table.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({}), "{undone}");
}

#[test]
fn a_favourite_that_cannot_fit_is_refused_whole_and_writes_nothing() {
    let mut table = Table::open();
    let id = save(&mut table, "One and forty");
    // 40 already holds 0.10: the favourite's 500.00 would pass 40's 500.00 maximum, so
    // nothing of it is placed, not even the 6.10 on 1 that would fit.
    table.call("clear", &json!({}));
    table.place(10, "forty");
    let refused = table.call("place_favourite", &json!({"id": id}));
    assert_eq!(refused["refused"]["rule"], "target_limit", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], 50_000, "{refused}");
    assert_eq!(table.book(), json!({"forty": 10}));
    let changes = refused["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "book_changed")
        .count();
    assert_eq!(changes, 0, "{refused}");
    // Undo still takes back the 0.10 on 40: the refusal left no undo step behind.
    let undone = table.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({}), "{undone}");

    // The same favourite twice over passes 40's maximum on the second placement.
    let first = table.call("place_favourite", &json!({"id": id}));
    assert!(first["refused"].is_null(), "{first}");
    let second = table.call("place_favourite", &json!({"id": id}));
    assert_eq!(second["refused"]["rule"], "target_limit", "{second}");
    assert_eq!(table.book(), json!({"one": 610, "forty": 50_000}));
}

#[test]
fn a_favourite_beyond_the_balance_is_refused_whole() {
    let mut table = Table::open();
    let id = save(&mut table, "One and forty");
    table.call("clear", &json!({}));
    // Leave less than the favourite's 506.10 free: 500.00 on 1 and 25.00 on 2 more.
    let balance = table.call("state", &json!({}))["state"]["balance"]
        .as_i64()
        .unwrap_or_default();
    assert!(balance < 2 * 50_610, "the development balance {balance}");
    let mut held = 0;
    while balance - held >= 50_610 {
        table.place(2_500, "two");
        held += 2_500;
    }
    let before = table.book();
    let refused = table.call("place_favourite", &json!({"id": id}));
    assert_eq!(
        refused["refused"]["rule"], "insufficient_balance",
        "{refused}"
    );
    assert_eq!(table.book(), before);
}

#[test]
fn a_favourite_saved_over_the_socket_is_listed_and_placed_over_mcp() {
    let dir = state_dir("dc-favourites");
    let server = serve(&dir);
    let mut socket = Socket::connect(&server.url, &dir);
    socket.call("open_table", &json!({"game": "dream-catcher"}));
    for (chip, target) in [(100, "five"), (10, "five"), (50, "twenty")] {
        socket.call("select_chip", &json!({"value": chip}));
        socket.call("place", &json!({"target": target}));
    }
    let saved = socket.call("save_favourite", &json!({"name": "Five and twenty"}));
    let id = saved["ok"]["favourite"]["id"].clone();
    assert!(id.is_string(), "{saved}");
    socket.call("clear", &json!({}));

    let mut mcp = Client::connect(&server);
    let listed = mcp.call("favourites", &json!({}));
    let favourites = listed["ok"]["favourites"].clone();
    assert_eq!(
        favourites,
        json!([{
            "id": id, "name": "Five and twenty", "game": "dream-catcher",
            "book": {"five": 110, "twenty": 50}, "chips": 3, "numbers": [], "amount": 160,
        }]),
        "{listed}"
    );
    let placed = mcp.call("place_favourite", &json!({"id": id}));
    assert_eq!(
        placed["state"]["book"],
        json!({"five": 110, "twenty": 50}),
        "{placed}"
    );
    // One undo step over MCP too; the socket sees the same felt.
    let undone = mcp.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({}), "{undone}");
    let again = mcp.call("place_favourite", &json!({"id": id}));
    assert!(again["refused"].is_null(), "{again}");
    let state = socket.call("state", &json!({}));
    assert_eq!(state["state"]["book"], json!({"five": 110, "twenty": 50}));
}

#[test]
fn a_favourite_stays_one_undo_step_when_the_rule_tables_undo_overflows() {
    let mut table = Table::open();
    for (chip, target) in [(10, "two"), (10, "five"), (10, "ten")] {
        table.place(chip, target);
    }
    let saved = table.call("save_favourite", &json!({}));
    let id = saved["ok"]["favourite"]["id"].clone();
    table.call("clear", &json!({}));
    table.call("undo", &json!({})); // the clear
    table.call("undo", &json!({}));
    table.call("undo", &json!({}));
    table.call("undo", &json!({}));
    assert_eq!(table.book(), json!({}));
    // 126 single placements and a three-number favourite: 129 edits of the rule table, whose
    // undo keeps the newest 128, so the first placement can no longer be undone.
    table.call("select_chip", &json!({"value": 10}));
    for _ in 0..126 {
        table.call("place", &json!({"target": "one"}));
    }
    let placed = table.call("place_favourite", &json!({"id": id}));
    assert!(placed["refused"].is_null(), "{placed}");
    let undone = table.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"one": 1_260}), "{undone}");
    for _ in 0..125 {
        table.call("undo", &json!({}));
    }
    assert_eq!(table.book(), json!({"one": 10}));
    let refused = table.call("undo", &json!({}));
    assert_eq!(refused["refused"]["rule"], "nothing_to_undo", "{refused}");
}

#[test]
fn an_evicted_favourite_is_never_half_undone() {
    let mut table = Table::open();
    for target in ["two", "five", "ten"] {
        table.place(10, target);
    }
    let saved = table.call("save_favourite", &json!({}));
    let id = saved["ok"]["favourite"]["id"].clone();
    table.call("clear", &json!({}));
    for _ in 0..4 {
        table.call("undo", &json!({})); // the clear and the three placements
    }
    assert_eq!(table.book(), json!({}));
    // The favourite is the oldest undo step, then 126 single placements: the rule table's
    // 128-deep stack has dropped the favourite's first snapshot.
    let placed = table.call("place_favourite", &json!({"id": id}));
    assert!(placed["refused"].is_null(), "{placed}");
    table.call("select_chip", &json!({"value": 10}));
    for _ in 0..126 {
        table.call("place", &json!({"target": "one"}));
    }
    for _ in 0..126 {
        let undone = table.call("undo", &json!({}));
        assert!(undone["refused"].is_null(), "{undone}");
    }
    let whole = json!({"two": 10, "five": 10, "ten": 10});
    let balance = table.balance();
    assert_eq!(table.book(), whole);
    // The favourite's step is gone whole: undo refuses and leaves the book and balance alone.
    let refused = table.call("undo", &json!({}));
    assert_eq!(refused["refused"]["rule"], "nothing_to_undo", "{refused}");
    assert_eq!(refused["state"]["book"], whole, "{refused}");
    assert_eq!(refused["state"]["balance"], balance, "{refused}");
    assert_eq!(table.book(), whole);
    assert_eq!(table.balance(), balance);
    let again = table.call("undo", &json!({}));
    assert_eq!(again["refused"]["rule"], "nothing_to_undo", "{again}");
    assert_eq!(again["state"]["book"], whole, "{again}");
    assert_eq!(again["state"]["balance"], balance, "{again}");
    assert_eq!(table.book(), whole);
    assert_eq!(table.balance(), balance);
}

#[test]
fn the_evicted_favourite_refusal_is_the_same_over_the_socket_and_mcp() {
    let dir = state_dir("dc-favourites-evicted");
    let server = serve(&dir);
    let mut socket = Socket::connect(&server.url, &dir);
    // Both surfaces share the identity's command rate: wait out a rate limit and retry.
    fn paced(mut call: impl FnMut() -> Value) -> Value {
        loop {
            let reply = call();
            if reply["refused"]["rule"] != "rate_limit" {
                return reply;
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }
    let opened = paced(|| socket.call("open_table", &json!({"game": "dream-catcher"})));
    assert!(opened["refused"].is_null(), "{opened}");
    let selected = paced(|| socket.call("select_chip", &json!({"value": 10})));
    assert!(selected["refused"].is_null(), "{selected}");
    for target in ["two", "five", "ten"] {
        let placed = paced(|| socket.call("place", &json!({"target": target})));
        assert!(placed["refused"].is_null(), "{placed}");
    }
    let saved = paced(|| socket.call("save_favourite", &json!({})));
    assert!(saved["refused"].is_null(), "{saved}");
    let id = saved["ok"]["favourite"]["id"].clone();
    let cleared = paced(|| socket.call("clear", &json!({})));
    assert!(cleared["refused"].is_null(), "{cleared}");
    let mut mcp = Client::connect(&server);
    let placed = paced(|| mcp.call("place_favourite", &json!({"id": id})));
    assert!(placed["refused"].is_null(), "{placed}");
    // The felt is shared: 126 single placements over MCP evict the favourite whole.
    for _ in 0..126 {
        let placed = paced(|| mcp.call("place", &json!({"target": "one"})));
        assert!(placed["refused"].is_null(), "{placed}");
    }
    for turn in 0..126 {
        let undone = paced(|| {
            if turn % 2 == 0 {
                mcp.call("undo", &json!({}))
            } else {
                socket.call("undo", &json!({}))
            }
        });
        assert!(undone["refused"].is_null(), "{undone}");
    }
    let whole = json!({"two": 10, "five": 10, "ten": 10});
    let before = paced(|| socket.call("state", &json!({})));
    let balance = before["state"]["balance"].clone();
    assert_eq!(before["state"]["book"], whole, "{before}");
    let mut refusals = Vec::new();
    for surface in 0..2 {
        let refused = paced(|| {
            if surface == 0 {
                mcp.call("undo", &json!({}))
            } else {
                socket.call("undo", &json!({}))
            }
        });
        assert_eq!(refused["refused"]["rule"], "nothing_to_undo", "{refused}");
        assert_eq!(refused["state"]["book"], whole, "{refused}");
        assert_eq!(refused["state"]["balance"], balance, "{refused}");
        refusals.push(refused["refused"].clone());
    }
    assert_eq!(refusals[0], refusals[1]);
    let state = paced(|| socket.call("state", &json!({})));
    assert_eq!(state["state"]["book"], whole, "{state}");
    assert_eq!(state["state"]["balance"], balance, "{state}");
}
