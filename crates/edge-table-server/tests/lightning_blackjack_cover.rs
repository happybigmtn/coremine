//! The kept charge's cover over the book (LJ-01; ADR 0002; grill log Q29, Q48): the module
//! reads the account's open carry before every edit, and splits the Main into its covered
//! part, min(Main, L), chip by chip as the terminal allocates it. Expected values are worked
//! by hand; the per-chip split and the cover line are two code paths held together here.
use craps_terminal::blackjack::economy::Boost;
use craps_terminal::blackjack::rules::{Bet, Card, Decision, Settlement};
use craps_terminal::economy::{
    journal::exposure::OpenCarry,
    quote::types::Carry,
    units::{AccountId, BookId, CarryMultiplier, Cents, Epoch},
};
use edge_table_server::{
    game::{GameCommand, GameModule, OpenContext},
    games::lightning_blackjack::{book::configured, carry::CarryLedger, module::LeydenTable},
    protocol::{PublicBook, Unit},
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};

const MAIN: &str = "hand-1.main";
const CHIPS: [i64; 6] = [100, 200, 500, 2_500, 10_000, 50_000];

/// A ledger whose open carry a test sets between edits.
#[derive(Clone, Default)]
struct Ledger(Rc<Cell<Option<(OpenCarry, u32)>>>);

impl Ledger {
    fn hold(&self, multiplier: u8, limit: i64, closes_left: u32) {
        self.0.set(Some((
            OpenCarry {
                book: BookId(1),
                account: AccountId(1),
                carry: Carry {
                    multiplier: CarryMultiplier(multiplier),
                    limit: Cents(limit),
                },
                payable: Cents(limit),
                exposure: Cents(2 * limit * i64::from(multiplier)),
                forfeit_at: Epoch(7),
            },
            closes_left,
        )));
    }

    fn drop_carry(&self) {
        self.0.set(None);
    }
}

impl CarryLedger for Ledger {
    fn open_carry(&self) -> Option<(OpenCarry, u32)> {
        self.0.get()
    }
}

fn table(spendable: i64, ledger: &Ledger) -> LeydenTable {
    let mut table = LeydenTable::with_ledger(11, Box::new(ledger.clone()));
    table.open(OpenContext {
        spendable,
        backend: "local".into(),
        unit: Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    table
}

fn chip(table: &mut LeydenTable, value: i64) {
    for command in [
        GameCommand::SelectChip { value },
        GameCommand::Place {
            target: MAIN.into(),
            chips: 1,
        },
    ] {
        table
            .command(&command)
            .unwrap_or_else(|refusal| unreachable!("{command:?}: {refusal:?}"));
    }
}

fn betting(table: &LeydenTable) -> Value {
    table.game_state()["betting"].clone()
}

fn covered(table: &LeydenTable) -> Vec<i64> {
    betting(table)["spot"]
        .as_array()
        .map(|spot| spot.iter().filter_map(|c| c["covered"].as_i64()).collect())
        .unwrap_or_default()
}

#[test]
fn a_held_charge_is_published_as_the_ledger_holds_it() {
    let ledger = Ledger::default();
    ledger.hold(6, 500, 7);
    let table = table(100_000, &ledger);
    assert_eq!(
        table.game_state()["carry"],
        serde_json::json!({"multiplier": 6, "limit": 500, "closes_left": 7, "reserve": 6_000})
    );
    assert_eq!(betting(&table)["cover"], 500);
    assert_eq!(betting(&table)["unused"], 500);
}

#[test]
fn a_chip_that_straddles_the_cover_is_split_where_the_cover_ends() {
    // Cover 5.00; chips 2, 1, then 5: the 5 is 2.00 covered and 3.00 plain (second critic G6).
    let ledger = Ledger::default();
    ledger.hold(6, 500, 7);
    let mut table = table(100_000, &ledger);
    chip(&mut table, 200);
    chip(&mut table, 100);
    assert_eq!(
        betting(&table)["unused"],
        200,
        "3.00 of a 5.00 cover is used"
    );
    chip(&mut table, 500);
    assert_eq!(covered(&table), [200, 100, 200]);
    let b = betting(&table);
    assert_eq!(
        (b["main"].as_i64(), b["fee"].as_i64(), b["cost"].as_i64()),
        (Some(800), Some(800), Some(1_600))
    );
    assert_eq!(
        (
            b["qualified"].as_i64(),
            b["ordinary"].as_i64(),
            b["unused"].as_i64()
        ),
        (Some(500), Some(300), Some(0))
    );
}

#[test]
fn the_cover_is_read_again_before_every_edit() {
    let ledger = Ledger::default();
    let mut table = table(100_000, &ledger);
    chip(&mut table, 500);
    assert_eq!(covered(&table), [0]);
    ledger.hold(4, 300, 2); // earned in another session of the identity
    chip(&mut table, 100);
    assert_eq!(covered(&table), [300, 0]);
    assert_eq!(table.game_state()["carry"]["closes_left"], 2);
    ledger.drop_carry(); // forfeited at a daily close
    chip(&mut table, 100);
    assert_eq!(covered(&table), [0, 0, 0]);
    assert_eq!(table.game_state()["carry"], Value::Null);
}

#[test]
fn the_chips_covered_parts_sum_to_the_cover_line_for_every_sequence() {
    let mut rng = StdRng::seed_from_u64(0x4c4a_0001);
    let ledger = Ledger::default();
    // Exhaustive to three chips over a spread of covers, then random sequences to twenty.
    let covers = [
        100, 200, 300, 500, 700, 2_500, 2_600, 10_000, 49_900, 50_000, 500_000,
    ];
    let mut sequences: Vec<Vec<i64>> = Vec::new();
    for a in CHIPS {
        for b in CHIPS {
            for c in CHIPS {
                sequences.push(vec![a, b, c]);
            }
        }
    }
    for _ in 0..400 {
        let length = rng.random_range(1..=20);
        sequences.push((0..length).map(|_| CHIPS[rng.random_range(0..6)]).collect());
    }
    for sequence in &sequences {
        let limit = covers[rng.random_range(0..covers.len())];
        ledger.hold(rng.random_range(2..=25), limit, 7);
        let mut table = table(1_000_000_000, &ledger);
        let mut main = 0;
        for value in sequence {
            if main + value > 500_000 {
                break;
            }
            chip(&mut table, *value);
            main += value;
            let expected = main.min(limit);
            let b = betting(&table);
            assert_eq!(
                covered(&table).iter().sum::<i64>(),
                expected,
                "{sequence:?} L {limit}"
            );
            assert_eq!(b["qualified"], expected, "{sequence:?} L {limit}");
            assert_eq!(b["ordinary"], main - expected);
        }
    }
}

/// A winning result of `stake` as the crate settles it: a natural (ace, ten against a nine
/// up, settled at the deal) or a plain win (twenty against seventeen after a Stand).
fn win(stake: i64, natural: bool) -> Settlement {
    let cards: [(u8, u8); 4] = if natural {
        [(1, 0), (9, 1), (13, 2), (7, 3)]
    } else {
        [(10, 0), (10, 1), (10, 2), (7, 3)]
    };
    let (mut table, _) = configured(0);
    table.balance = 10_000;
    let deck = cards.iter().map(|(rank, suit)| Card {
        rank: *rank,
        suit: *suit,
    });
    let settled = table
        .replay_cards(deck.collect())
        .and_then(|()| table.place(0, Bet::Main, 1_000))
        .and_then(|()| table.deal())
        .and_then(|()| {
            if natural {
                Ok(())
            } else {
                table.reveal_opening()
            }
        })
        .and_then(|()| {
            if natural {
                Ok(())
            } else {
                table.decide(Decision::Stand)
            }
        });
    settled.unwrap_or_else(|error| unreachable!("{error}"));
    let mut result = table
        .projected_settlements()
        .and_then(|results| results.into_iter().next())
        .unwrap_or_else(|| unreachable!("the scripted hand settles"));
    result.stake = stake;
    result
}

#[test]
fn the_boost_arithmetic_never_rounds_on_this_tables_chips() {
    // Every Main is whole chips of 1.00; a hand holds the Main once (a split hand) or twice
    // (a double); a natural pays 3:2 on the covered part. Q29: none of it may round.
    let covers: Vec<i64> = (1..=5_000).step_by(37).map(|units| units * 100).collect();
    let (mut plain, mut natural) = (win(100, false), win(100, true));
    for main in (100..=500_000).step_by(100) {
        for limit in covers.iter().copied() {
            let eligible = main.min(limit);
            for stake in [main, 2 * main] {
                assert_eq!(
                    stake * eligible % main,
                    0,
                    "Main {main} L {limit} stake {stake}"
                );
                let part = stake * eligible / main;
                assert_eq!(part * 3 % 2, 0, "Main {main} L {limit}: natural's 3:2");
                let boost = Boost {
                    eligible,
                    stake: main,
                    multiplier: 6,
                    limit,
                    offer: [2, 3, 4, 5, 6, 8],
                };
                plain.stake = stake;
                natural.stake = stake;
                assert_eq!(boost.addition(&plain), part * 6 - part);
                assert_eq!(boost.addition(&natural), part * 6 - part * 3 / 2);
            }
        }
    }
}

#[test]
fn a_favourite_and_rebet_are_split_by_the_cover_too() {
    let ledger = Ledger::default();
    ledger.hold(5, 1_000, 3);
    let mut table = table(100_000, &ledger);
    table
        .command(&GameCommand::PlaceFavourite {
            book: PublicBook::from([(MAIN.to_owned(), 3_100)]),
        })
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(covered(&table), [1_000, 0, 0]);
}
