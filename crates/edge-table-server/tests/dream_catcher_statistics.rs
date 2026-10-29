//! DC-11, the Lantern Wheel's statistics (spec "Statistics", stories 52 and 53): over the
//! identity's own last 50, 100 or 500 rounds, each sector's stops against its expected share
//! of stops (its panes in 54) and its rounds against its expected share of rounds (a number
//! wins a round at its panes in 52, because a ×2 or ×7 stop spins again; a bonus sector shows
//! in a round at 1 in 53), the rounds since each sector last landed, the chains seen and the
//! largest boost, with the line "past rounds do not change the next". Expected values are
//! worked by hand from the published wheel (23, 15, 7, 4, 2 and 1 panes for 1, 2, 5, 10, 20
//! and 40; one ×2 and one ×7 pane), not from the module's code.
use craps_terminal::dream_catcher::rules::{Bet, Round, Sector};
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{GameModule, GameRegistry},
    games::dream_catcher::{outcome, LanternWheel},
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const N1: Sector = Sector::Number(Bet::One);
const N2: Sector = Sector::Number(Bet::Two);
const N5: Sector = Sector::Number(Bet::Five);
const N10: Sector = Sector::Number(Bet::Ten);
const N20: Sector = Sector::Number(Bet::Twenty);
const N40: Sector = Sector::Number(Bet::Forty);
const X2: Sector = Sector::Multiplier(2);
const X7: Sector = Sector::Multiplier(7);

/// Public outcomes of `rounds` (newest first), as the outcome event carries them.
fn history(rounds: &[Vec<Sector>]) -> Vec<Value> {
    rounds
        .iter()
        .enumerate()
        .map(|(at, spins)| {
            outcome::public(
                &Round {
                    spins: spins.clone(),
                },
                &BTreeMap::new(),
                &format!("t{at}"),
            )
        })
        .collect()
}

fn statistics(rounds: &[Vec<Sector>]) -> Value {
    LanternWheel::new()
        .statistics(&history(rounds))
        .unwrap_or_else(|r| unreachable!("{r:?}"))
}

/// The row of sector `id` (`one` … `forty`, `x2`, `x7`).
fn row<'a>(stats: &'a Value, id: &str) -> &'a Value {
    stats["sectors"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["sector"] == id))
        .unwrap_or_else(|| unreachable!("no row {id}: {stats}"))
}

/// Six rounds, newest first, counted by hand: ×2 then 5; 1; ×7, ×2 then 1; 40; 1; 2.
fn six() -> Vec<Vec<Sector>> {
    vec![
        vec![X2, N5],
        vec![N1],
        vec![X7, X2, N1],
        vec![N40],
        vec![N1],
        vec![N2],
    ]
}

#[test]
fn each_sector_counts_its_rounds_and_its_stops_beside_its_expected_shares() {
    let stats = statistics(&six());
    assert_eq!(stats["spins"], 6, "rounds counted");
    assert_eq!(stats["stops"], 9, "every landing");
    let ids: Vec<&str> = stats["sectors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["sector"].as_str())
        .collect();
    assert_eq!(
        ids,
        ["one", "two", "five", "ten", "twenty", "forty", "x2", "x7"]
    );
    assert_eq!(
        row(&stats, "one"),
        &json!({
            "sector": "one", "label": "1", "panes": 23,
            "stops": 3, "stop_share": [23, 54], "expected_stops": 3.8,
            "rounds": 3, "round_share": [23, 52], "expected_rounds": 2.7,
            "since": 1,
        })
    );
    assert_eq!(
        row(&stats, "x2"),
        &json!({
            "sector": "x2", "label": "2X", "panes": 1,
            "stops": 2, "stop_share": [1, 54], "expected_stops": 0.2,
            "rounds": 2, "round_share": [1, 53], "expected_rounds": 0.1,
            "since": 0,
        })
    );
    for (id, stops, since) in [
        ("two", 1, json!(5)),
        ("five", 1, json!(0)),
        ("ten", 0, Value::Null),
        ("twenty", 0, Value::Null),
        ("forty", 1, json!(3)),
        ("x7", 1, json!(2)),
    ] {
        assert_eq!(row(&stats, id)["stops"], stops, "{id} stops");
        assert_eq!(row(&stats, id)["since"], since, "{id} since");
    }
    assert_eq!(row(&stats, "forty")["stop_share"], json!([1, 54]));
    assert_eq!(row(&stats, "forty")["round_share"], json!([1, 52]));
    assert_eq!(row(&stats, "ten")["round_share"], json!([4, 52]));
}

#[test]
fn chains_seen_the_longest_and_the_largest_boost() {
    let stats = statistics(&six());
    assert_eq!(
        stats["chains"],
        json!({"seen": 2, "longest": 2, "largest_boost": 14})
    );
    let plain = statistics(&[vec![N1], vec![N20]]);
    assert_eq!(
        plain["chains"],
        json!({"seen": 0, "longest": 0, "largest_boost": 1})
    );
}

#[test]
fn the_disclosure_line_travels_with_the_figures_and_names_no_hot_or_cold() {
    let stats = statistics(&six());
    assert_eq!(stats["note"], "Past rounds do not change the next round.");
    let text = stats.to_string().to_lowercase();
    assert!(!text.contains("hot") && !text.contains("cold"), "{text}");
    let empty = statistics(&[]);
    assert_eq!(empty["spins"], 0);
    assert_eq!(empty["stops"], 0);
    assert_eq!(row(&empty, "one")["since"], Value::Null);
}

#[test]
fn an_outcome_of_another_game_is_refused() {
    let refused = LanternWheel::new().statistics(&[json!({"pocket": "17"})]);
    assert!(refused.is_err(), "{refused:?}");
}

/// A 520-round script, newest first: round `i` is chain `i % 7` (none, ×2, ×7, ×2 ×2, none,
/// ×7 ×7, none) before number `i % 11` of 1, 1, 2, 1, 5, 2, 10, 1, 20, 2, 40.
fn scripted() -> Vec<Vec<Sector>> {
    let chains: [&[Sector]; 7] = [&[], &[X2], &[X7], &[X2, X2], &[], &[X7, X7], &[]];
    let numbers = [N1, N1, N2, N1, N5, N2, N10, N1, N20, N2, N40];
    (0..520)
        .map(|i| {
            let mut spins = chains[i % 7].to_vec();
            spins.push(numbers[i % 11]);
            spins
        })
        .collect()
}

#[test]
fn constructed_histories_of_50_100_and_500_rounds_give_exact_counts_and_gaps() {
    let all = scripted();
    // Hand tallies over the first n rounds of the script.
    let count = |n: usize, f: &dyn Fn(usize) -> bool| (0..n).filter(|i| f(*i)).count();
    for n in [50_usize, 100, 500] {
        let stats = statistics(&all[..n]);
        assert_eq!(stats["spins"], n);
        // Numbers: 1 is i % 11 in {0, 1, 3, 7}; 2 in {2, 5, 9}; 40 at 10.
        let ones = count(n, &|i| [0, 1, 3, 7].contains(&(i % 11)));
        let twos = count(n, &|i| [2, 5, 9].contains(&(i % 11)));
        let forties = count(n, &|i| i % 11 == 10);
        assert_eq!(row(&stats, "one")["rounds"], ones, "{n}");
        assert_eq!(row(&stats, "one")["stops"], ones, "{n}");
        assert_eq!(row(&stats, "two")["rounds"], twos, "{n}");
        assert_eq!(row(&stats, "forty")["rounds"], forties, "{n}");
        // ×2: one stop at i % 7 == 1, two at 3; ×7: one at 2, two at 5.
        let x2_rounds = count(n, &|i| [1, 3].contains(&(i % 7)));
        let x2_stops = count(n, &|i| i % 7 == 1) + 2 * count(n, &|i| i % 7 == 3);
        let x7_stops = count(n, &|i| i % 7 == 2) + 2 * count(n, &|i| i % 7 == 5);
        assert_eq!(row(&stats, "x2")["rounds"], x2_rounds, "{n}");
        assert_eq!(row(&stats, "x2")["stops"], x2_stops, "{n}");
        assert_eq!(row(&stats, "x7")["stops"], x7_stops, "{n}");
        assert_eq!(stats["stops"], n + x2_stops + x7_stops, "{n}");
        // Gaps: the newest round is 1 (i = 0); 2 first at i = 2; 10 at 6; 20 at 8; 40 at 10;
        // ×7 at 2.
        for (id, since) in [
            ("one", 0),
            ("two", 2),
            ("five", 4),
            ("ten", 6),
            ("twenty", 8),
            ("forty", 10),
            ("x2", 1),
            ("x7", 2),
        ] {
            assert_eq!(row(&stats, id)["since"], since, "{n}: {id}");
        }
        // Chains: i % 7 in {1, 2, 3, 5}; the largest boost is ×7 ×7 = 49, the longest two.
        assert_eq!(
            stats["chains"],
            json!({"seen": count(n, &|i| [1, 2, 3, 5].contains(&(i % 7))), "longest": 2, "largest_boost": 49}),
            "{n}"
        );
        // 1 wins 23 rounds in 52, to one decimal: 50 x 23/52 = 22.1, 100 -> 44.2, 500 -> 221.2.
        let expected_ones = match n {
            50 => 22.1,
            100 => 44.2,
            _ => 221.2,
        };
        assert_eq!(
            row(&stats, "one")["expected_rounds"],
            json!(expected_ones),
            "{n}"
        );
    }
}

/// A development table for one identity, driven through the tool grammar every transport
/// shares.
struct Table(TableServer, ScriptedClock);

impl Table {
    fn open() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), [11; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "human".into(),
            },
            Box::new(clock.clone()),
        );
        let mut table = Self(server, clock);
        table.call("open_table", &json!({"game": "dream-catcher"}));
        table
    }

    fn call(&mut self, tool: &str, args: &Value) -> Value {
        let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
        self.0.execute("test", command).to_json()
    }

    /// One 0.10 round on 1; the stops its `outcome_determined` event carried.
    fn round(&mut self) -> Vec<String> {
        self.call("place", &json!({"target": "one"}));
        let mut reply = self.call("commit", &json!({}));
        if reply["refused"]["rule"] == "A2" {
            // A fresh EDGE hour, so A2's table-hour room admits the round.
            self.1.advance(3_600);
            reply = self.call("commit", &json!({}));
        }
        reply["events"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["kind"] == "outcome_determined")
            .and_then(|event| event["outcome"]["spins"].as_array())
            .unwrap_or_else(|| unreachable!("no outcome: {reply}"))
            .iter()
            .filter_map(|stop| stop["sector"].as_str().map(str::to_owned))
            .collect()
    }
}

#[test]
fn the_statistics_tool_counts_the_newest_50_100_and_500_rounds_of_the_event_stream() {
    let mut table = Table::open();
    let mut rounds: Vec<Vec<String>> = Vec::new();
    for _ in 0..510 {
        rounds.insert(0, table.round());
    }
    for window in [50_usize, 100, 500] {
        let reply = table.call("statistics", &json!({"window": window}));
        let stats = &reply["ok"]["statistics"];
        assert_eq!(stats["game"], "dream-catcher");
        assert_eq!(stats["window"], window);
        assert_eq!(stats["spins"], window);
        let newest = &rounds[..window];
        let stops: usize = newest.iter().map(Vec::len).sum();
        assert_eq!(stats["stops"], stops, "{window}");
        for id in ["one", "two", "five", "ten", "twenty", "forty", "x2", "x7"] {
            let landed = newest.iter().flatten().filter(|s| *s == id).count();
            let rounds_with = newest.iter().filter(|r| r.iter().any(|s| s == id)).count();
            let since = newest.iter().position(|r| r.iter().any(|s| s == id));
            assert_eq!(row(stats, id)["stops"], landed, "{window}: {id}");
            assert_eq!(row(stats, id)["rounds"], rounds_with, "{window}: {id}");
            assert_eq!(row(stats, id)["since"], json!(since), "{window}: {id}");
        }
        let chains = newest.iter().filter(|r| r.len() > 1).count();
        assert_eq!(stats["chains"]["seen"], chains, "{window}");
    }
}
