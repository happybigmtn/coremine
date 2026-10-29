//! Favourites (CM-23, spec "Statistics and favourites"): up to 30 saved books per identity,
//! kept by the Table Server, each with its chip count, the numbers it covers and its amount,
//! placed in one action. Driven through the tool grammar every transport shares.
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
        let ledger = LocalLedger::development(clock.clone(), [31; 32])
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
        table.call("open_table", &json!({"game": "american-roulette"}));
        table
    }

    fn call(&mut self, tool: &str, args: &Value) -> Value {
        let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
        self.0.execute("test", command).to_json()
    }

    fn favourites(&mut self) -> Vec<Value> {
        let reply = self.call("favourites", &json!({}));
        reply["ok"]["favourites"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| unreachable!("favourites: {reply}"))
    }
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn the_book_on_the_felt_is_saved_with_its_chips_numbers_and_amount() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 500}));
    table.call("place", &json!({"target": "split-17-20", "chips": 3}));
    table.call("select_chip", &json!({"value": 100}));
    table.call("place", &json!({"target": "red"}));
    let saved = table.call("save_favourite", &json!({"name": "Seventeen and red"}));
    assert!(saved["ok"]["favourite"].is_object(), "{saved}");
    assert!(
        kinds(&saved).is_empty(),
        "saving changes no table: no public event"
    );
    assert_eq!(
        saved["state"]["book"],
        json!({"split-17-20": 1500, "red": 100}),
        "the book stays on the felt"
    );
    let listed = table.favourites();
    assert_eq!(listed.len(), 1);
    let favourite = &listed[0];
    assert_eq!(favourite["name"], "Seventeen and red");
    assert_eq!(favourite["game"], "american-roulette");
    assert_eq!(favourite["book"], json!({"split-17-20": 1500, "red": 100}));
    assert_eq!(favourite["amount"], 1600);
    // 15.00 is three 5.00 chips; 1.00 is one: four chips, the fewest that make the book.
    assert_eq!(favourite["chips"], 4);
    // The split covers 17 and 20 (both black); red covers its eighteen numbers.
    let numbers: Vec<&str> = favourite["numbers"]
        .as_array()
        .unwrap_or_else(|| unreachable!("numbers: {favourite}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        numbers.len(),
        20,
        "17, 20 and the eighteen reds: {numbers:?}"
    );
    assert!(numbers.contains(&"17") && numbers.contains(&"20") && numbers.contains(&"1"));
    assert!(!numbers.contains(&"0") && !numbers.contains(&"2"));
}

#[test]
fn a_favourite_is_placed_in_one_action_and_one_undo() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 100}));
    table.call("place_neighbours", &json!({"centre": "17", "count": 2}));
    table.call("save_favourite", &json!({}));
    table.call("clear", &json!({}));
    table.call("place", &json!({"target": "black"}));
    let id = table.favourites()[0]["id"].clone();
    let placed = table.call("place_favourite", &json!({"id": id}));
    assert!(placed["ok"].is_object(), "{placed}");
    assert_eq!(kinds(&placed), ["book_changed"]);
    assert_eq!(placed["events"][0]["command"], "place_favourite");
    assert_eq!(
        placed["state"]["book"],
        json!({"black": 100, "straight-17": 100, "straight-20": 100, "straight-22": 100,
               "straight-32": 100, "straight-5": 100}),
        "the favourite joins what is already on the felt"
    );
    assert_eq!(placed["state"]["balance"], START - 600);
    let undone = table.call("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"black": 100}));
}

#[test]
fn the_thirty_first_favourite_is_refused_until_one_is_deleted() {
    let mut table = Table::open();
    for n in 1..=30 {
        table.call("place", &json!({"target": format!("straight-{n}")}));
        let saved = table.call("save_favourite", &json!({}));
        assert!(saved["ok"].is_object(), "favourite {n}: {saved}");
        table.call("clear", &json!({}));
    }
    assert_eq!(table.favourites().len(), 30);
    table.call("place", &json!({"target": "straight-31"}));
    let refused = table.call("save_favourite", &json!({}));
    assert_eq!(refused["refused"]["rule"], "favourites_full", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], 30);
    assert_eq!(table.favourites().len(), 30, "nothing was saved");

    let first = table.favourites()[0]["id"].clone();
    let deleted = table.call("delete_favourite", &json!({"id": first}));
    assert!(deleted["ok"].is_object(), "{deleted}");
    assert!(table.call("save_favourite", &json!({}))["ok"].is_object());
    let ids: Vec<Value> = table.favourites().iter().map(|f| f["id"].clone()).collect();
    assert_eq!(ids.len(), 30);
    assert!(
        !ids.contains(&first),
        "a deleted favourite's ID is never reused"
    );
}

#[test]
fn an_empty_felt_saves_the_last_settled_book_and_nothing_saves_nothing() {
    let mut table = Table::open();
    let refused = table.call("save_favourite", &json!({}));
    assert_eq!(refused["refused"]["rule"], "empty_book", "{refused}");
    table.call("place", &json!({"target": "odd", "chips": 2}));
    table.call("commit", &json!({}));
    let saved = table.call("save_favourite", &json!({}));
    assert_eq!(
        saved["ok"]["favourite"]["book"],
        json!({"odd": 20}),
        "{saved}"
    );
}

#[test]
fn the_list_names_the_favourite_an_unnamed_save_would_make() {
    let mut table = Table::open();
    let next = |table: &mut Table| table.call("favourites", &json!({}))["ok"]["next_name"].clone();
    assert_eq!(next(&mut table), "Favourite 1");
    table.call("place", &json!({"target": "red"}));
    table.call("save_favourite", &json!({}));
    table.call("clear", &json!({}));
    table.call("place", &json!({"target": "black"}));
    table.call("save_favourite", &json!({"name": "Black"}));
    table.call("delete_favourite", &json!({"id": "f1"}));
    // Numbers follow the saves, as IDs do: a deleted favourite's number is not offered again.
    assert_eq!(next(&mut table), "Favourite 3");
    table.call("clear", &json!({}));
    table.call("place", &json!({"target": "odd"}));
    let saved = table.call("save_favourite", &json!({}));
    assert_eq!(saved["ok"]["favourite"]["name"], "Favourite 3", "{saved}");
    assert_eq!(saved["ok"]["favourite"]["id"], "f3");
}

#[test]
fn the_same_book_is_saved_once_and_unknown_favourites_are_refused() {
    let mut table = Table::open();
    table.call("place", &json!({"target": "dozen-2"}));
    table.call("save_favourite", &json!({}));
    let again = table.call("save_favourite", &json!({"name": "again"}));
    assert_eq!(again["refused"]["rule"], "favourite_exists", "{again}");
    let missing = table.call("place_favourite", &json!({"id": "f99"}));
    assert_eq!(missing["refused"]["rule"], "unknown_favourite");
    let gone = table.call("delete_favourite", &json!({"id": "f99"}));
    assert_eq!(gone["refused"]["rule"], "unknown_favourite");
    let long = table.call("save_favourite", &json!({"name": "x".repeat(41)}));
    assert_eq!(long["refused"]["rule"], "favourite_name", "{long}");
}

#[test]
fn a_favourite_the_balance_cannot_cover_is_refused_whole() {
    let mut table = Table::open();
    table.call("select_chip", &json!({"value": 50_000}));
    table.call("place", &json!({"target": "red"}));
    table.call("save_favourite", &json!({}));
    let id = table.favourites()[0]["id"].clone();
    table.call("place", &json!({"target": "black"}));
    // 500.00 on red and 500.00 on black hold the whole 1,000.00: 500.00 more cannot fit.
    let refused = table.call("place_favourite", &json!({"id": id}));
    assert_eq!(
        refused["refused"]["rule"], "insufficient_balance",
        "{refused}"
    );
    assert_eq!(
        refused["state"]["book"],
        json!({"red": 50_000, "black": 50_000})
    );
}

#[test]
fn favourites_are_listed_as_reads_and_edited_as_commands() {
    let read = tools::command("favourites", &json!({})).unwrap_or_else(|e| unreachable!("{e}"));
    assert!(read.is_read());
    for (tool, args) in [
        ("save_favourite", json!({"name": "n"})),
        ("delete_favourite", json!({"id": "f1"})),
        ("place_favourite", json!({"id": "f1"})),
    ] {
        let command = tools::command(tool, &args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
        assert!(!command.is_read(), "{tool} changes the identity's state");
    }
    let names: Vec<Value> = tools::list()
        .iter()
        .map(|tool| tool["name"].clone())
        .collect();
    for tool in [
        "favourites",
        "save_favourite",
        "delete_favourite",
        "place_favourite",
    ] {
        assert!(names.contains(&json!(tool)), "{tool} is listed");
    }
}
