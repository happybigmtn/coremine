//! Touchstone's `statistics` and favourites through the tool grammar every transport shares
//! (GW-11; spec "Statistics, roads and favourites", grill Q150-Q154, critic C9): the table's
//! figures and the current shoe's roads as grids, read from the identity's public outcomes;
//! favourites saved, listed and placed as one edit, all or nothing. Played in process through
//! [`TableServer::execute`] on a funded local ledger. Every expected figure is counted here from
//! the raw outcomes the reply carries (`history`), never through the slot's roads or statistics.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};

const GAME: &str = "golden-wealth-baccarat";
const GENESIS: i64 = 1_792_000_000;
const ONE: i64 = 100;
const DAY: i64 = 86_400;

struct Table(TableServer, ScriptedClock);

impl Table {
    /// A table on a ledger whose house has capacity (the journeys' donation, read after the
    /// next daily close), so marked books are admitted.
    fn open() -> Self {
        let clock = ScriptedClock::at(UnixTime(GENESIS));
        let ledger = LocalLedger::development(clock.clone(), [11; 32])
            .and_then(|l| l.with_house_donation(Cents(100_000_000_000_000)))
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        clock.advance(DAY + 1);
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock.clone()),
        );
        let mut table = Self(server, clock);
        table.ok("open_table", &json!({ "game": GAME }));
        table.ok("select_chip", &json!({ "value": ONE }));
        table
    }

    fn call(&mut self, tool: &str, args: &Value) -> Value {
        let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
        self.0.execute("test", command).to_json()
    }

    fn ok(&mut self, tool: &str, args: &Value) -> Value {
        let reply = self.call(tool, args);
        assert!(reply["ok"].is_object(), "{tool} {args}: {reply}");
        reply
    }

    /// `coups` coups of one chip on Player, the first placed and the rest rebet.
    fn play(&mut self, coups: usize) {
        for n in 0..coups {
            if n == 0 {
                self.ok("place", &json!({ "target": "player" }));
            } else {
                self.ok("rebet", &json!({}));
            }
            self.ok("commit", &json!({}));
        }
    }

    fn statistics(&mut self) -> Value {
        self.ok("statistics", &json!({ "window": 100 }))["ok"]["statistics"].clone()
    }

    fn book(&mut self) -> Value {
        self.ok("state", &json!({}))["state"]["book"].clone()
    }
}

fn count(history: &[Value], test: impl Fn(&Value) -> bool) -> u64 {
    history.iter().filter(|o| test(o)).count() as u64
}

/// Dealt cards of `hand` whose identity is named in the outcome's `charged`.
fn charged_on(outcome: &Value, hand: &str) -> u64 {
    let charged: Vec<&Value> = outcome["charged"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| &c["card"])
        .collect();
    outcome[hand]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|card| charged.contains(card))
        .count() as u64
}

/// The winning target's compound mark of an outcome.
fn mark(o: &Value) -> u64 {
    o["charges"][o["winner"].as_str().unwrap_or_default()]
        .as_u64()
        .unwrap_or(1)
}

/// The roads in `stats` are the current shoe's coups of `history`, as grids.
fn roads_agree(stats: &Value, history: &[Value]) {
    // The roads: the current shoe's coups, oldest first, one bead each down columns of six.
    let shoe = history[0]["shoe"].clone();
    let mut in_shoe: Vec<&Value> = history.iter().take_while(|o| o["shoe"] == shoe).collect();
    in_shoe.reverse();
    let roads = &stats["roads"];
    assert_eq!(roads["shoe"], shoe);
    assert_eq!(roads["coups"], in_shoe.len() as u64);
    let beads: Vec<Value> = roads["bead"]["columns"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|column| column.as_array().cloned().unwrap_or_default())
        .collect();
    assert_eq!(roads["bead"]["rows"], 6);
    assert_eq!(beads.len(), in_shoe.len());
    for (n, (bead, outcome)) in beads.iter().zip(&in_shoe).enumerate() {
        assert_eq!(bead["coup"], n as u64 + 1);
        assert_eq!(bead["winner"], outcome["winner"], "bead {n}");
        assert_eq!(bead["natural"], outcome["natural"], "bead {n}");
        assert_eq!(bead["player_pair"], outcome["pairs"]["player"], "bead {n}");
        assert_eq!(bead["banker_pair"], outcome["pairs"]["banker"], "bead {n}");
    }
    // The big road: one ring per Player or Banker coup; ties ride on the ring before them.
    let cells = roads["big"]["cells"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let decided = in_shoe.iter().filter(|o| o["winner"] != "tie").count();
    assert_eq!(cells.len(), decided, "{roads}");
    let ties: u64 = cells
        .iter()
        .map(|c| c["ties"].as_u64().unwrap_or(0))
        .sum::<u64>()
        + roads["big"]["leading_ties"].as_u64().unwrap_or(0);
    assert_eq!(
        ties,
        count(
            &in_shoe.iter().map(|o| (*o).clone()).collect::<Vec<_>>(),
            |o| o["winner"] == "tie"
        )
    );
    // The gold diamond: coups of the shoe whose winning hand was hallmarked.
    let charged: Vec<u64> = in_shoe
        .iter()
        .zip(1..)
        .filter(|(o, _)| mark(o) > 1)
        .map(|(_, n)| n)
        .collect();
    assert_eq!(roads["charged"], json!(charged), "{roads}");
}

#[test]
fn statistics_serve_the_tables_figures_and_the_current_shoes_roads_as_grids() {
    let mut table = Table::open();
    let empty = table.statistics();
    assert_eq!(empty["spins"], 0, "{empty}");
    assert_eq!(empty["coups"], 0, "{empty}");
    assert_eq!(empty["roads"]["shoe"], Value::Null, "{empty}");
    assert!(empty["highest_winning_mark"].is_null(), "{empty}");

    table.play(24);
    let stats = table.statistics();
    let history: Vec<Value> = stats["history"].as_array().cloned().unwrap_or_default();
    assert_eq!(history.len(), 24, "{stats}");
    assert_eq!(stats["game"], GAME);
    assert_eq!(stats["window"], 100);
    assert_eq!(stats["spins"], 24, "the shell counts what is counted");
    assert!(
        stats["note"].as_str().is_some_and(|n| n.contains("coup")),
        "{stats}"
    );
    assert_eq!(stats["coups"], 24);
    for side in ["player", "banker", "tie"] {
        assert_eq!(
            stats["wins"][side],
            count(&history, |o| o["winner"] == side),
            "{side}"
        );
    }
    assert_eq!(stats["naturals"], count(&history, |o| o["natural"] == true));
    for side in ["player", "banker"] {
        assert_eq!(
            stats["pairs"][side],
            count(&history, |o| o["pairs"][side] == true)
        );
    }
    let struck: u64 = history
        .iter()
        .map(|o| charged_on(o, "player") + charged_on(o, "banker"))
        .sum();
    let winning: u64 = history
        .iter()
        .map(|o| match o["winner"].as_str() {
            Some("tie") => charged_on(o, "player") + charged_on(o, "banker"),
            Some(hand) => charged_on(o, hand),
            None => unreachable!("a winner: {o}"),
        })
        .sum();
    assert_eq!(stats["charges"]["struck"], struck, "{stats}");
    assert_eq!(stats["charges"]["winning"], winning, "{stats}");
    assert_eq!(stats["charges"]["lost"], struck - winning, "{stats}");
    assert_eq!(stats["charged_coups"], count(&history, |o| mark(o) > 1));
    let highest = history.iter().map(mark).filter(|m| *m > 1).max();
    assert_eq!(stats["highest_winning_mark"], json!(highest), "{stats}");

    roads_agree(&stats, &history);
    // Table facts only: what a book was paid stays on its receipt (C9).
    for figure in ["returns", "net", "gross", "payout"] {
        assert!(stats.get(figure).is_none(), "{figure} in {stats}");
    }
}

#[test]
fn a_window_counts_only_the_last_coups() {
    let mut table = Table::open();
    table.play(53);
    let fifty = table.ok("statistics", &json!({ "window": 50 }))["ok"]["statistics"].clone();
    assert_eq!(fifty["spins"], 50, "{fifty}");
    assert_eq!(fifty["coups"], 50, "{fifty}");
    // The roads are the whole shoe on the table whatever the window: 53 coups of shoe 1
    // (at most 318 of its cards), its first coup bead 1.
    let all = table.statistics();
    let history: Vec<Value> = all["history"].as_array().cloned().unwrap_or_default();
    assert!(history.iter().all(|o| o["shoe"] == 1), "one shoe");
    roads_agree(&all, &history);
    assert_eq!(all["roads"]["coups"], 53, "{all}");
    assert_eq!(
        fifty["roads"], all["roads"],
        "the window cuts the figures, not the roads"
    );
}

#[test]
fn a_favourite_is_saved_listed_and_placed_as_one_edit_all_or_nothing() {
    let mut table = Table::open();
    table.ok("place", &json!({ "target": "banker" }));
    table.ok("place", &json!({ "target": "banker" }));
    table.ok("place", &json!({ "target": "player_pair" }));
    let saved = table.ok("save_favourite", &json!({ "name": "Banker and a Pair" }));
    let id = saved["ok"]["favourite"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let listed = table.ok("favourites", &json!({}));
    let list = listed["ok"]["favourites"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(list.len(), 1, "{listed}");
    // describe_book: the fewest of the table's chips that make each stake, and its amount.
    assert_eq!(list[0]["game"], GAME);
    assert_eq!(
        list[0]["book"],
        json!({ "banker": 2 * ONE, "player_pair": ONE })
    );
    assert_eq!(list[0]["amount"], 3 * ONE);
    assert!(
        list[0]["chips"]
            .as_u64()
            .is_some_and(|c| (2..=3).contains(&c)),
        "{listed}"
    );

    table.ok("clear", &json!({}));
    table.ok("place", &json!({ "target": "player" }));
    let placed = table.ok("place_favourite", &json!({ "id": id }));
    assert!(placed["refused"].is_null(), "{placed}");
    assert_eq!(
        table.book(),
        json!({ "player": ONE, "banker": 2 * ONE, "player_pair": ONE })
    );
    // One edit: one undo takes the whole favourite off and leaves what was there.
    table.ok("undo", &json!({}));
    assert_eq!(table.book(), json!({ "player": ONE }));

    // All or nothing: a favourite the Pair's limit cannot take leaves the book unchanged.
    let big = table.ok("favourites", &json!({}))["ok"]["favourites"][0]["id"]
        .as_str()
        .map(str::to_owned);
    assert_eq!(big.as_deref(), Some(id.as_str()));
    let limit = table.ok("quote", &json!({ "target": "player_pair" }))["ok"]["target"]["limit"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("a Pair limit"));
    let chips = limit / (5 * ONE);
    table.ok("select_chip", &json!({ "value": 5 * ONE }));
    for _ in 0..chips {
        table.ok("place", &json!({ "target": "player_pair" }));
    }
    let before = table.book();
    let refused = table.call("place_favourite", &json!({ "id": id }));
    assert!(refused["refused"].is_object(), "{refused}");
    assert_eq!(refused["refused"]["rule"], "target_limit", "{refused}");
    assert_eq!(table.book(), before, "nothing of the favourite was placed");
}

#[test]
fn reopening_the_table_starts_a_new_shoe_on_the_roads_and_the_session_keeps_counting() {
    let mut table = Table::open();
    table.play(3);
    // A page that seats again opens the table again: a fresh shoe, numbered 1 like the last.
    table.ok("open_table", &json!({ "game": GAME }));
    table.ok("select_chip", &json!({ "value": ONE }));
    table.ok("place", &json!({ "target": "player" }));
    table.ok("commit", &json!({}));
    table.ok("rebet", &json!({}));
    table.ok("commit", &json!({}));
    let stats = table.statistics();
    assert_eq!(stats["coups"], 5, "the session's figures count every coup");
    let history = stats["history"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        history[0]["shoe"], history[4]["shoe"],
        "both openings deal shoe 1"
    );
    let roads = &stats["roads"];
    assert_eq!(roads["coups"], 2, "only the shoe on the table: {roads}");
    let beads: usize = roads["bead"]["columns"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|column| column.as_array().map_or(0, Vec::len))
        .sum();
    assert_eq!(beads, 2, "{roads}");
}

impl Table {
    /// One coup on the first main bet the house admits: late in a shoe the variance rule (A5)
    /// can refuse one side while the others stand.
    fn coup_on_any_admitted_main_bet(&mut self) {
        for target in ["player", "banker", "tie"] {
            self.ok("place", &json!({ "target": target }));
            let reply = self.call("commit", &json!({}));
            if reply["ok"].is_object() {
                return;
            }
            assert_eq!(reply["refused"]["rule"], "A5", "{reply}");
            self.ok("clear", &json!({}));
        }
        unreachable!("no main bet was admitted");
    }

    /// The number of the shoe on the table, read from the public state.
    fn shoe_number(&mut self) -> u64 {
        self.ok("state", &json!({}))["state"]["shoe"]["shoe"]
            .as_u64()
            .unwrap_or_else(|| unreachable!("a shoe number"))
    }
}

#[test]
fn the_coup_that_exhausts_a_shoe_leaves_the_new_shoes_roads_empty_at_bets_open() {
    let mut table = Table::open();
    let first = table.shoe_number();
    // Play through a real shuffle: coup after coup until the table's shoe is a new one.
    let mut played = 0;
    while table.shoe_number() == first {
        assert!(played < 200, "the shoe never ran out");
        // The house's capacity is hourly: a long run lets it refill between coups.
        table.1.advance(3_600);
        table.coup_on_any_admitted_main_bet();
        played += 1;
    }
    let second = table.shoe_number();
    assert_ne!(second, first);

    // Bets are open on the new shoe: its roads hold nothing, not the finished shoe's.
    let stats = table.statistics();
    assert_eq!(stats["coups"], played, "the session counts every coup");
    assert_eq!(stats["roads"]["shoe"], Value::Null, "{}", stats["roads"]);
    assert_eq!(stats["roads"]["coups"], 0, "{}", stats["roads"]);
    assert_eq!(stats["roads"]["charged"], json!([]), "{}", stats["roads"]);

    // The next coup is bead 1 of the new shoe.
    table.ok("rebet", &json!({}));
    table.ok("commit", &json!({}));
    let stats = table.statistics();
    let roads = &stats["roads"];
    assert_eq!(roads["shoe"], second, "{roads}");
    assert_eq!(roads["coups"], 1, "{roads}");
    assert_eq!(roads["bead"]["columns"][0][0]["coup"], 1, "{roads}");
}
