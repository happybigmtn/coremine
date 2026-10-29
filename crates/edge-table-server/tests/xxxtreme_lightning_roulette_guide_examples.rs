//! Stormglass Roulette's strike guide examples (XLR-19; spec "The strike guide", grill Q147
//! and Q148): every worked example the guide prints is settled here through the rule crate's
//! `Round::return_multiple`, and frozen in
//! `fixtures/xxxtreme-lightning-roulette/guide-examples.json`. The browser's guide prints its
//! figures from that file, and its unit test fails if a page's figure differs from it.
//!
//! Expected returns are worked by hand from the spec ("0.10 straight on 17 struck at 200×
//! returns 20.00; 0.10 on Black returns 0.20; a 0.10 split on 17/20 returns 1.80"), never from
//! the code under test. Rerun with `XLR_WRITE_FIXTURES=1` to rewrite the file.
use craps_terminal::xxxtreme_lightning_roulette::rules::{Chain, DoubleStrike, Lightning, Round};
use edge_table_server::games::xxxtreme_lightning_roulette::roster;
use serde_json::{json, Value};

const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/xxxtreme-lightning-roulette/guide-examples.json"
);
/// The local ledger's unit: one unit is 100 atomic, so a 0.10 chip is 10.
const ATOMIC_PER_UNIT: i64 = 100;

/// One worked example: the guide page it belongs to, the bet, the spin, and the gross
/// return (stake included) worked by hand, in atomic units.
struct Example {
    page: u8,
    name: &'static str,
    target: &'static str,
    stake: i64,
    round: Round,
    returned: i64,
}

fn strike(number: u8, multiplier: u16) -> Lightning {
    Lightning { number, multiplier }
}

fn examples() -> Vec<Example> {
    // Page 4's spin: 17 struck at 200×, the ball in 17.
    let struck_17 = || Round {
        number: 17,
        lightning: vec![strike(17, 200), strike(4, 50)],
        chains: vec![],
        doubles: vec![],
    };
    vec![
        Example {
            page: 1,
            name: "strike",
            target: "straight-17",
            stake: 10,
            round: Round {
                number: 17,
                lightning: vec![strike(17, 150), strike(5, 300)],
                chains: vec![],
                doubles: vec![],
            },
            returned: 1_500,
        },
        Example {
            page: 2,
            name: "fork",
            target: "straight-22",
            stake: 10,
            round: Round {
                number: 22,
                lightning: vec![strike(7, 250), strike(22, 100)],
                chains: vec![Chain { from: 7, to: 22 }],
                doubles: vec![],
            },
            returned: 1_000,
        },
        Example {
            page: 3,
            name: "restrike",
            target: "straight-29",
            stake: 10,
            round: Round {
                number: 29,
                lightning: vec![strike(29, 600), strike(11, 50)],
                chains: vec![],
                doubles: vec![DoubleStrike {
                    number: 29,
                    first: 100,
                    second: 500,
                }],
            },
            returned: 6_000,
        },
        Example {
            page: 4,
            name: "struck_straight",
            target: "straight-17",
            stake: 10,
            round: struck_17(),
            returned: 2_000,
        },
        Example {
            page: 4,
            name: "black",
            target: "black",
            stake: 10,
            round: struck_17(),
            returned: 20,
        },
        Example {
            page: 4,
            name: "split",
            target: "split-17-20",
            stake: 10,
            round: struck_17(),
            returned: 180,
        },
        Example {
            page: 4,
            name: "unstruck_straight",
            target: "straight-8",
            stake: 10,
            round: Round {
                number: 8,
                lightning: vec![strike(17, 200)],
                chains: vec![],
                doubles: vec![],
            },
            returned: 200,
        },
        Example {
            page: 5,
            name: "next_spin",
            target: "straight-17",
            stake: 10,
            round: Round {
                number: 17,
                lightning: vec![strike(9, 100)],
                chains: vec![],
                doubles: vec![],
            },
            returned: 200,
        },
    ]
}

fn label(n: u8) -> String {
    n.to_string()
}

fn settle(example: &Example) -> i64 {
    let bet = roster::bet(example.target)
        .unwrap_or_else(|| unreachable!("the roster offers no {}", example.target));
    example
        .round
        .validate()
        .unwrap_or_else(|e| unreachable!("{}: {e}", example.name));
    example.stake * i64::from(example.round.return_multiple(bet))
}

fn generated() -> String {
    let examples: Vec<Value> = examples()
        .iter()
        .map(|example| {
            let round = &example.round;
            json!({
                "page": example.page,
                "name": example.name,
                "target": example.target,
                "stake": example.stake,
                "pocket": label(round.number),
                "strikes": round.lightning.iter().map(|l| json!({"pocket": label(l.number), "value": l.multiplier})).collect::<Vec<_>>(),
                "forks": round.chains.iter().map(|c| json!({"from": label(c.from), "to": label(c.to)})).collect::<Vec<_>>(),
                "restrikes": round.doubles.iter().map(|d| json!({"pocket": label(d.number), "first": d.first, "second": d.second})).collect::<Vec<_>>(),
                "returned": settle(example),
            })
        })
        .collect();
    let file = json!({
        "schema": 1,
        "generator": "tests/xxxtreme_lightning_roulette_guide_examples.rs through Round::return_multiple",
        "note": "The strike guide's worked examples (XLR-19). Amounts are atomic; returned is the gross, stake included.",
        "atomic_per_unit": ATOMIC_PER_UNIT,
        "examples": examples,
    });
    let mut text =
        serde_json::to_string_pretty(&file).unwrap_or_else(|e| unreachable!("json: {e}"));
    text.push('\n');
    text
}

#[test]
fn every_example_returns_what_the_spec_works_by_hand() {
    for example in examples() {
        assert_eq!(settle(&example), example.returned, "{}", example.name);
    }
}

#[test]
fn page_four_returns_the_spec_figures() {
    let returned = |name: &str| {
        let example = examples()
            .into_iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| unreachable!("no {name}"));
        settle(&example)
    };
    // 0.10 straight on 17 struck at 200× returns 20.00.
    assert_eq!(returned("struck_straight"), 20 * ATOMIC_PER_UNIT);
    // 0.10 on Black returns 0.20 (17 is black).
    assert_eq!(returned("black"), ATOMIC_PER_UNIT / 5);
    // A 0.10 split on 17/20 returns 1.80.
    assert_eq!(returned("split"), 180);
    // An unstruck straight pays 19:1: 0.10 returns 2.00.
    assert_eq!(returned("unstruck_straight"), 2 * ATOMIC_PER_UNIT);
}

#[test]
fn every_example_stays_inside_the_authored_strike_law() {
    let law = roster::strike_law();
    let range = roster::strike_range();
    for example in examples() {
        let round = &example.round;
        let forked: Vec<u8> = round.chains.iter().map(|c| c.to).collect();
        for l in &round.lightning {
            let value = if let Some(d) = round.doubles.iter().find(|d| d.number == l.number) {
                assert!(d.first >= law.restrikes.eligible_from, "{}", example.name);
                assert!(
                    law.restrikes.seconds.contains(&d.second),
                    "{}",
                    example.name
                );
                d.first
            } else {
                l.multiplier
            };
            let values = if forked.contains(&l.number) {
                &law.forks.values
            } else {
                &law.strikes.values
            };
            assert!(
                values.contains(&value),
                "{}: {} at {value}",
                example.name,
                l.number
            );
            assert!((range[0]..=range[1]).contains(&l.multiplier));
        }
        assert!(round.lightning.len() <= law.struck_at_most);
    }
}

#[test]
fn the_checked_in_fixture_equals_the_generator() {
    let text = generated();
    if std::env::var_os("XLR_WRITE_FIXTURES").is_some() {
        std::fs::write(PATH, &text).unwrap_or_else(|e| unreachable!("write: {e}"));
        return;
    }
    let file = std::fs::read_to_string(PATH).unwrap_or_default();
    assert!(
        file == text,
        "{PATH} is stale: rerun with XLR_WRITE_FIXTURES=1"
    );
}
