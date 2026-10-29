//! Stormglass Roulette's statistics drawer (XLR-17; spec "Statistics and favourites", stories 68
//! and 69, grill Q169-Q171): over the identity's last 50, 100 or 500 spins, each pocket's count in
//! the European wheel's order (the heat ring), hot and cold five, the colour, parity, dozen and
//! column splits with zero apart, and what was struck: the times each number was struck, the
//! spins that landed on a struck number, and the largest strike in the window. The note says
//! that past spins do not change the next one and that strikes are drawn fresh every spin.
//!
//! A worked example first, then the `statistics` tool over a seeded history of 520 spins, every
//! figure recounted from the outcomes the public stream carried.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "xxxtreme-lightning-roulette";
const NOTE: &str = "Past spins do not change the next spin. Strikes are drawn fresh every spin.";

/// The European wheel's order, from the printed wheel (0, 32, 15 … 26).
const WHEEL: [u8; 37] = [
    0, 32, 15, 19, 4, 21, 2, 25, 17, 34, 6, 27, 13, 36, 11, 30, 8, 23, 10, 5, 24, 16, 33, 1, 20,
    14, 31, 9, 22, 18, 29, 7, 28, 12, 35, 3, 26,
];

/// The reds of the printed felt.
const REDS: [u8; 18] = [
    1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36,
];

/// A development table for one identity, driven through the tool grammar every transport shares.
struct Table(TableServer);

impl Table {
    fn open(seed: u8) -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), [seed; 32])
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
        table.call("open_table", &json!({"game": GAME}));
        table
    }

    fn call(&mut self, tool: &str, args: &Value) -> Value {
        let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
        self.0.execute("test", command).to_json()
    }

    /// One 0.10 spin on red; the outcome its `outcome_determined` event carried.
    fn spin(&mut self) -> Value {
        let placed = self.call("place", &json!({"target": "red"}));
        assert!(placed["ok"].is_object(), "place: {placed}");
        let reply = self.call("commit", &json!({}));
        reply["events"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["kind"] == "outcome_determined")
            .map(|event| event["outcome"].clone())
            .unwrap_or_else(|| unreachable!("no outcome: {reply}"))
    }

    fn statistics(&mut self, window: usize) -> Value {
        let reply = self.call("statistics", &json!({"window": window}));
        reply["ok"]["statistics"].clone()
    }
}

fn pocket(outcome: &Value) -> u8 {
    outcome["pocket"]
        .as_str()
        .and_then(|label| label.parse().ok())
        .unwrap_or_else(|| unreachable!("pocket: {outcome}"))
}

/// The struck numbers of `outcome` with their final values, from its `struck` list.
fn struck(outcome: &Value) -> Vec<(u8, u64)> {
    outcome["struck"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            let number = entry["pocket"]
                .as_str()
                .and_then(|label| label.parse().ok())
                .unwrap_or_else(|| unreachable!("struck: {entry}"));
            (number, entry["value"].as_u64().unwrap_or_default())
        })
        .collect()
}

/// The four families of `spins` from the printed felt, not from the table's bets: red by the
/// felt's reds, parity of the number, dozen 1-12, 13-24, 25-36, and column 1 holding 1, 4 … 34;
/// 0 apart in every family.
fn tallied_distributions(spins: &[u8]) -> Value {
    let mut families = json!({
        "colour": {"red": 0, "black": 0, "zero": 0},
        "parity": {"odd": 0, "even": 0, "zero": 0},
        "dozen": {"1": 0, "2": 0, "3": 0, "zero": 0},
        "column": {"1": 0, "2": 0, "3": 0, "zero": 0},
    });
    let mut add = |family: &str, part: &str| {
        let count = families[family][part].as_u64().unwrap_or_default();
        families[family][part] = json!(count + 1);
    };
    for &n in spins {
        if n == 0 {
            for family in ["colour", "parity", "dozen", "column"] {
                add(family, "zero");
            }
            continue;
        }
        add("colour", if REDS.contains(&n) { "red" } else { "black" });
        add("parity", if n % 2 == 1 { "odd" } else { "even" });
        add("dozen", &((n - 1) / 12 + 1).to_string());
        add("column", &((n - 1) % 3 + 1).to_string());
    }
    families
}

fn ranked(list: &Value) -> Vec<(String, u64)> {
    list.as_array()
        .unwrap_or_else(|| unreachable!("ranked: {list}"))
        .iter()
        .map(|entry| {
            (
                entry["pocket"].as_str().unwrap_or_default().to_owned(),
                entry["count"].as_u64().unwrap_or(u64::MAX),
            )
        })
        .collect()
}

/// Three spins, newest first, worked by hand.
fn three() -> Vec<Value> {
    vec![
        // 17 lands and is struck at 300 (a restrike of 100 + 200); 4 is struck at 50.
        json!({"pocket": "17",
            "strikes": [{"pocket": "17", "value": 100}, {"pocket": "4", "value": 50}],
            "forks": [],
            "restrikes": [{"pocket": "17", "first": 100, "second": 200, "value": 300}],
            "struck": [{"pocket": "17", "value": 300, "tier": "restrike"},
                       {"pocket": "4", "value": 50, "tier": "strike"}],
            "hit": {"value": 300, "tier": "restrike"}}),
        // 0 lands; 17 is struck at 500 and forks to 32 at 100.
        json!({"pocket": "0",
            "strikes": [{"pocket": "17", "value": 500}],
            "forks": [{"from": "17", "to": "32", "value": 100}],
            "restrikes": [],
            "struck": [{"pocket": "17", "value": 500, "tier": "strike"},
                       {"pocket": "32", "value": 100, "tier": "fork"}],
            "hit": null}),
        // 32 lands, struck at 150.
        json!({"pocket": "32",
            "strikes": [{"pocket": "32", "value": 150}],
            "forks": [], "restrikes": [],
            "struck": [{"pocket": "32", "value": 150, "tier": "strike"}],
            "hit": {"value": 150, "tier": "strike"}}),
    ]
}

#[test]
fn a_worked_history_counts_the_wheel_the_splits_and_what_was_struck() {
    use edge_table_server::games::xxxtreme_lightning_roulette::statistics::statistics;
    let figures = serde_json::to_value(
        statistics(&three()).unwrap_or_else(|e| unreachable!("statistics: {e}")),
    )
    .unwrap_or_default();
    assert_eq!(figures["spins"], 3);
    let wheel: Vec<&str> = figures["wheel"]
        .as_array()
        .unwrap_or_else(|| unreachable!("wheel: {figures}"))
        .iter()
        .filter_map(|cell| cell["pocket"].as_str())
        .collect();
    let printed: Vec<String> = WHEEL.iter().map(u8::to_string).collect();
    assert_eq!(wheel, printed, "the heat ring is in the wheel's order");
    let cell = |label: &str| {
        figures["wheel"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|cell| cell["pocket"] == label)
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(cell("17"), json!({"pocket": "17", "count": 1, "struck": 2}));
    assert_eq!(cell("32"), json!({"pocket": "32", "count": 1, "struck": 2}));
    assert_eq!(cell("0"), json!({"pocket": "0", "count": 1, "struck": 0}));
    assert_eq!(cell("4"), json!({"pocket": "4", "count": 0, "struck": 1}));
    assert_eq!(
        figures["distributions"],
        json!({
            "colour": {"red": 1, "black": 1, "zero": 1},
            "parity": {"odd": 1, "even": 1, "zero": 1},
            "dozen": {"1": 0, "2": 1, "3": 1, "zero": 1},
            "column": {"1": 0, "2": 2, "3": 0, "zero": 1},
        })
    );
    assert_eq!(
        figures["hot"],
        json!([
            {"pocket": "17", "count": 1},
            {"pocket": "0", "count": 1},
            {"pocket": "32", "count": 1},
        ])
    );
    // Two of the three spins landed on a struck number; the largest strike was 17's 500, the
    // second-newest spin.
    assert_eq!(figures["strikes"]["hits"], 2);
    assert_eq!(
        figures["strikes"]["largest"],
        json!({"pocket": "17", "value": 500, "tier": "strike", "ago": 1})
    );
    assert_eq!(figures["note"], NOTE);
}

#[test]
fn no_spins_rank_nothing_and_strike_nothing() {
    use edge_table_server::games::xxxtreme_lightning_roulette::statistics::statistics;
    let figures = serde_json::to_value(statistics(&[]).unwrap_or_else(|e| unreachable!("{e}")))
        .unwrap_or_default();
    assert_eq!(figures["spins"], 0);
    assert_eq!(figures["hot"], json!([]));
    assert_eq!(figures["cold"], json!([]));
    assert_eq!(figures["strikes"], json!({"hits": 0, "largest": null}));
}

#[test]
fn an_outcome_off_the_wheel_is_refused() {
    use edge_table_server::games::xxxtreme_lightning_roulette::statistics::statistics;
    let mut history = three();
    history[1]["pocket"] = json!("00");
    assert!(statistics(&history).is_err(), "00 is not a European pocket");
    let mut history = three();
    history[0]["struck"][0]["pocket"] = json!("37");
    assert!(statistics(&history).is_err(), "37 cannot be struck");
}

#[test]
fn a_seeded_500_spin_history_recounts_exactly_in_each_window() {
    let mut table = Table::open(41);
    // Newest first, as the public stream's outcome events reported them.
    let mut history: Vec<Value> = Vec::new();
    for _ in 0..520 {
        history.insert(0, table.spin());
    }
    let struck_any = history.iter().filter(|o| !struck(o).is_empty()).count();
    assert_eq!(struck_any, 520, "every spin strikes at least one number");
    for window in [50_usize, 100, 500] {
        let stats = table.statistics(window);
        assert_eq!(stats["game"], GAME);
        assert_eq!(stats["window"], window);
        assert_eq!(stats["spins"], window, "{window}: every spin of the window");
        let newest = &history[..window];
        assert_eq!(
            stats["history"].as_array().map(Vec::as_slice),
            Some(newest),
            "{window}: the window is the newest spins, whole"
        );
        let landed: Vec<u8> = newest.iter().map(pocket).collect();
        // Each pocket's count and the times it was struck, in the wheel's order.
        let mut times_struck: BTreeMap<u8, u64> = BTreeMap::new();
        for outcome in newest {
            for (number, _) in struck(outcome) {
                *times_struck.entry(number).or_default() += 1;
            }
        }
        let wheel = stats["wheel"]
            .as_array()
            .unwrap_or_else(|| unreachable!("wheel: {stats}"));
        assert_eq!(wheel.len(), 37);
        for (cell, &number) in wheel.iter().zip(WHEEL.iter()) {
            assert_eq!(cell["pocket"], number.to_string(), "{window}: wheel order");
            let count = landed.iter().filter(|&&n| n == number).count() as u64;
            assert_eq!(cell["count"], count, "{window}: pocket {number}");
            assert_eq!(
                cell["struck"],
                times_struck.get(&number).copied().unwrap_or(0),
                "{window}: times {number} was struck"
            );
        }
        assert_eq!(
            stats["distributions"],
            tallied_distributions(&landed),
            "{window}: every family, tallied from the printed felt"
        );
        // Hot and cold: the five most and least frequent, each count true.
        let counts: BTreeMap<String, u64> = WHEEL
            .iter()
            .map(|&n| (n.to_string(), landed.iter().filter(|&&l| l == n).count() as u64))
            .collect();
        let (hot, cold) = (ranked(&stats["hot"]), ranked(&stats["cold"]));
        for (label, count) in hot.iter().chain(&cold) {
            assert_eq!(counts[label], *count, "{window}: pocket {label}");
        }
        let mut most: Vec<u64> = counts.values().copied().collect();
        most.sort_unstable_by(|a, b| b.cmp(a));
        let fewest: Vec<u64> = most.iter().rev().take(5).copied().collect();
        most.truncate(5);
        let hot_counts: Vec<u64> = hot.iter().map(|(_, c)| *c).collect();
        let cold_counts: Vec<u64> = cold.iter().map(|(_, c)| *c).collect();
        assert_eq!(hot_counts, most, "{window}: hot five");
        assert_eq!(cold_counts, fewest, "{window}: cold five");
        // Hits on a struck number, and the largest strike, recounted.
        let hits = newest
            .iter()
            .filter(|o| struck(o).iter().any(|(n, _)| *n == pocket(o)))
            .count();
        assert_eq!(stats["strikes"]["hits"], hits, "{window}: struck hits");
        let largest = newest
            .iter()
            .flat_map(struck)
            .map(|(_, value)| value)
            .max()
            .unwrap_or_default();
        let shown = &stats["strikes"]["largest"];
        assert_eq!(shown["value"], largest, "{window}: the largest strike");
        let ago = usize::try_from(shown["ago"].as_u64().unwrap_or(u64::MAX)).unwrap_or(usize::MAX);
        assert!(ago < window, "{window}: the largest is inside the window");
        assert!(
            struck(&newest[ago])
                .iter()
                .any(|(n, v)| n.to_string() == shown["pocket"] && *v == largest),
            "{window}: the largest strike is that spin's {shown}"
        );
        assert_eq!(stats["note"], NOTE);
    }
}

#[test]
fn the_drawer_reads_the_spins_there_are_and_offers_no_bet() {
    let mut table = Table::open(7);
    let empty = table.statistics(100);
    assert_eq!(empty["spins"], 0);
    assert_eq!(empty["note"], NOTE);
    let first = table.spin();
    let second = table.spin();
    let stats = table.statistics(50);
    assert_eq!(stats["spins"], 2);
    assert_eq!(stats["history"], json!([second, first]));
    let command = tools::command("statistics", &json!({"window": 500}))
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert!(command.is_read(), "a surface read, left out of the journal");
}

/// The browser's fixture (`web/src/games/xxxtreme-lightning-roulette/fixtures/statistics.json`)
/// is this server's view of 60 seeded spins over the 50-spin window, so the component test draws
/// what the server sends. `XLR_WRITE_FIXTURES=1` rewrites it.
#[test]
fn the_browser_fixture_is_the_servers_view() {
    let mut table = Table::open(41);
    for _ in 0..60 {
        table.spin();
    }
    let view = json!({"statistics": table.statistics(50)});
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/xxxtreme-lightning-roulette/fixtures/statistics.json");
    if std::env::var_os("XLR_WRITE_FIXTURES").is_some() {
        let text = serde_json::to_string_pretty(&view).unwrap_or_default() + "\n";
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("write: {e}"));
    }
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("fixture: {e}"));
    let fixture: Value = serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(
        fixture, view,
        "statistics.json drifted: rerun with XLR_WRITE_FIXTURES=1"
    );
}
