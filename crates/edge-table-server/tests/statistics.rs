//! The statistics drawer (CM-23, spec "Statistics and favourites"): the identity's own spins
//! at this table, hot and cold five, the wheel heat ring's counts and the red/black,
//! odd/even, dozen and column distributions over the last 50, 100 or 500 spins, with the line
//! "past spins do not change the next spin". Worked examples first, then the `statistics`
//! tool against the history the public event stream recorded.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    american_roulette::statistics::statistics,
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};

fn of(history: &[&str]) -> Value {
    let history: Vec<String> = history.iter().map(|pocket| (*pocket).to_owned()).collect();
    serde_json::to_value(statistics(&history).unwrap_or_else(|e| unreachable!("{e}")))
        .unwrap_or_else(|e| unreachable!("{e}"))
}

/// Eight spins, newest first, counted by hand: 17 black three times, 0 and 00, then 1, 32
/// and 5 red.
const EIGHT: [&str; 8] = ["17", "17", "0", "00", "1", "32", "17", "5"];

#[test]
fn distributions_count_each_family_with_the_zeros_apart() {
    let stats = of(&EIGHT);
    assert_eq!(stats["spins"], 8);
    assert_eq!(
        stats["distributions"],
        json!({
            "colour": {"red": 3, "black": 3, "zero": 2},
            "parity": {"odd": 5, "even": 1, "zero": 2},
            "dozen": {"1": 2, "2": 3, "3": 1, "zero": 2},
            "column": {"1": 1, "2": 5, "3": 0, "zero": 2},
        })
    );
}

#[test]
fn every_pocket_has_its_count_for_the_heat_ring() {
    let stats = of(&EIGHT);
    let pockets = stats["pockets"]
        .as_object()
        .unwrap_or_else(|| unreachable!("pockets: {stats}"));
    assert_eq!(pockets.len(), 38, "0, 00 and 1-36");
    assert_eq!(stats["pockets"]["17"], 3);
    assert_eq!(stats["pockets"]["00"], 1);
    assert_eq!(stats["pockets"]["36"], 0);
    let total: u64 = pockets.values().filter_map(Value::as_u64).sum();
    assert_eq!(total, 8);
}

#[test]
fn hot_five_rank_by_count_then_by_the_latest_hit() {
    let stats = of(&EIGHT);
    assert_eq!(
        stats["hot"],
        json!([
            {"pocket": "17", "count": 3},
            {"pocket": "0", "count": 1},
            {"pocket": "00", "count": 1},
            {"pocket": "1", "count": 1},
            {"pocket": "32", "count": 1},
        ])
    );
}

#[test]
fn hot_names_only_pockets_that_came_up_and_no_spins_rank_nothing() {
    // Two spins, newest first: 17, then 5. A pocket that never came up is not hot.
    assert_eq!(
        of(&["17", "5"])["hot"],
        json!([
            {"pocket": "17", "count": 1},
            {"pocket": "5", "count": 1},
        ])
    );
    let none = of(&[]);
    assert_eq!(none["hot"], json!([]));
    assert_eq!(
        none["cold"],
        json!([]),
        "with no spins nothing is cold either"
    );
}

#[test]
fn cold_five_rank_by_count_then_longest_absent_then_felt_order() {
    // Never-seen pockets come first, in the felt's order (0, 00, then 1 to 36).
    assert_eq!(
        of(&EIGHT)["cold"],
        json!([
            {"pocket": "2", "count": 0},
            {"pocket": "3", "count": 0},
            {"pocket": "4", "count": 0},
            {"pocket": "6", "count": 0},
            {"pocket": "7", "count": 0},
        ])
    );
    // When every cold pocket has been seen, the one absent longest is coldest.
    let mut all: Vec<String> = ["0", "00"]
        .into_iter()
        .map(str::to_owned)
        .chain((1..=36).map(|n| n.to_string()))
        .collect();
    all.insert(0, "9".into());
    let history: Vec<&str> = all.iter().map(String::as_str).collect();
    // `all` is newest first: 9 twice, then 0, 00, 1 … 36, so 36 was seen longest ago.
    let cold = &of(&history)["cold"];
    assert_eq!(
        cold,
        &json!([
            {"pocket": "36", "count": 1},
            {"pocket": "35", "count": 1},
            {"pocket": "34", "count": 1},
            {"pocket": "33", "count": 1},
            {"pocket": "32", "count": 1},
        ])
    );
}

#[test]
fn the_disclosure_line_is_part_of_the_statistics() {
    assert_eq!(
        of(&EIGHT)["note"],
        "Past spins do not change the next spin."
    );
    assert_eq!(of(&[])["spins"], 0);
}

#[test]
fn a_pocket_that_is_not_on_the_wheel_is_refused() {
    assert!(statistics(&["37".to_owned()]).is_err());
}

/// A development table for one identity, driven through the tool grammar every transport
/// shares.
struct Table(TableServer);

impl Table {
    fn open() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), [23; 32])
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

    /// One 0.10 spin on red; the pocket its `outcome_determined` event carried.
    fn spin(&mut self) -> String {
        self.call("place", &json!({"target": "red"}));
        let reply = self.call("commit", &json!({}));
        reply["events"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["kind"] == "outcome_determined")
            .and_then(|event| event["outcome"]["pocket"].as_str())
            .unwrap_or_else(|| unreachable!("no outcome: {reply}"))
            .to_owned()
    }
}

/// The reds of the American layout, from the printed felt.
const REDS: [u8; 18] = [
    1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36,
];

/// Each pocket's spins in `spins`, for all 38 pockets.
fn tally(spins: &[String]) -> std::collections::BTreeMap<String, usize> {
    ["0", "00"]
        .into_iter()
        .map(str::to_owned)
        .chain((1..=36).map(|n: u8| n.to_string()))
        .map(|pocket| {
            let count = spins.iter().filter(|spin| **spin == pocket).count();
            (pocket, count)
        })
        .collect()
}

/// The four families of `spins` from the printed felt, not from the table's bets: red by the
/// felt's reds, parity of the number, dozen 1 to 12, 13 to 24, 25 to 36, and column 1 holding
/// 1, 4 … 34; 0 and 00 apart in every family.
fn tallied_distributions(spins: &[String]) -> Value {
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
    for spin in spins {
        let Some(n) = spin.parse::<u8>().ok().filter(|n| (1..=36).contains(n)) else {
            for family in ["colour", "parity", "dozen", "column"] {
                add(family, "zero");
            }
            continue;
        };
        add("colour", if REDS.contains(&n) { "red" } else { "black" });
        add("parity", if n % 2 == 1 { "odd" } else { "even" });
        add("dozen", &((n - 1) / 12 + 1).to_string());
        add("column", &((n - 1) % 3 + 1).to_string());
    }
    families
}

#[test]
fn the_statistics_tool_counts_the_last_50_100_and_500_spins_of_the_history() {
    let mut table = Table::open();
    // Newest first, as the public stream's outcome events reported them.
    let mut history: Vec<String> = Vec::new();
    for _ in 0..520 {
        history.insert(0, table.spin());
    }
    for window in [50_usize, 100, 500] {
        let reply = table.call("statistics", &json!({"window": window}));
        let stats = &reply["ok"]["statistics"];
        assert_eq!(stats["game"], "american-roulette");
        assert_eq!(stats["window"], window);
        assert_eq!(stats["spins"], window, "{window}: every spin of the window");
        let newest = &history[..window];
        let listed: Vec<&str> = stats["history"]
            .as_array()
            .unwrap_or_else(|| unreachable!("history: {stats}"))
            .iter()
            .filter_map(|outcome| outcome["pocket"].as_str())
            .collect();
        assert_eq!(listed, newest, "{window}: the window is the newest spins");
        for (label, count) in stats["pockets"].as_object().into_iter().flatten() {
            let tallied = newest.iter().filter(|pocket| *pocket == label).count();
            assert_eq!(
                count.as_u64(),
                Some(tallied as u64),
                "{window}: pocket {label}"
            );
        }
        assert_eq!(
            stats["distributions"],
            tallied_distributions(newest),
            "{window}: every family, tallied from the printed felt"
        );
        let counts = tally(newest);
        let ranked = |list: &Value| -> Vec<(String, usize)> {
            list.as_array()
                .unwrap_or_else(|| unreachable!("ranked: {stats}"))
                .iter()
                .map(|entry| {
                    let pocket = entry["pocket"].as_str().unwrap_or_default().to_owned();
                    let count = usize::try_from(entry["count"].as_u64().unwrap_or(u64::MAX))
                        .unwrap_or(usize::MAX);
                    (pocket, count)
                })
                .collect()
        };
        let (hot, cold) = (ranked(&stats["hot"]), ranked(&stats["cold"]));
        for (pocket, count) in hot.iter().chain(&cold) {
            assert_eq!(counts[pocket.as_str()], *count, "{window}: pocket {pocket}");
        }
        let mut most: Vec<usize> = counts.values().copied().collect();
        most.sort_unstable_by(|a, b| b.cmp(a));
        let fewest: Vec<usize> = most.iter().rev().take(5).copied().collect();
        let most: Vec<usize> = most.into_iter().take(5).collect();
        assert_eq!(
            hot.iter().map(|(_, count)| *count).collect::<Vec<_>>(),
            most,
            "{window}: the hot five are the five most frequent"
        );
        assert_eq!(
            cold.iter().map(|(_, count)| *count).collect::<Vec<_>>(),
            fewest,
            "{window}: the cold five are the five least frequent"
        );
        assert_eq!(stats["note"], "Past spins do not change the next spin.");
    }
}

#[test]
fn statistics_cover_the_spins_there_are_and_survive_reopening_the_table() {
    let mut table = Table::open();
    let empty = table.call("statistics", &json!({}));
    assert_eq!(
        empty["ok"]["statistics"]["window"], 100,
        "100 spins by default"
    );
    assert_eq!(empty["ok"]["statistics"]["spins"], 0);
    let first = table.spin();
    let second = table.spin();
    table.call("open_table", &json!({"game": "american-roulette"}));
    let stats = table.call("statistics", &json!({"window": 50}))["ok"]["statistics"].clone();
    assert_eq!(stats["spins"], 2);
    assert_eq!(
        stats["history"],
        json!([{"pocket": second}, {"pocket": first}])
    );
}

#[test]
fn statistics_offer_the_three_windows_only_and_change_nothing() {
    assert!(tools::command("statistics", &json!({"window": 42})).is_err());
    let command = tools::command("statistics", &json!({"window": 500}))
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert!(
        command.is_read(),
        "a surface read, open to a watcher, left out of the journal"
    );
    let listed = tools::list();
    let tool = listed
        .iter()
        .find(|tool| tool["name"] == "statistics")
        .unwrap_or_else(|| unreachable!("statistics is listed"));
    assert_eq!(
        tool["inputSchema"]["properties"]["window"]["enum"],
        json!([50, 100, 500])
    );
}
