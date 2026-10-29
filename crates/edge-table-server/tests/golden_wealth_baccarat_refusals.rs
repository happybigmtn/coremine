//! The refusal-code property test (grill Q55, C6): random edit sequences over many shoes, per
//! crate method. An oracle written from the table's printed rules (whole chips of at least
//! 1.00; a fee of a fifth; limits 2,000 / 2,000 / 250 / 500 / 500; late in the shoe each Pair
//! at most a fifth of Player, Banker and Tie) predicts, from what the module reports, which
//! code each method's order names first. Every refusal must carry exactly that code, and no
//! accepted edit may have one.
use edge_table_server::{
    game::GameCommand,
    games::golden_wealth_baccarat::{boosted::book::Book, profile::PROFILE},
    protocol::PublicBook,
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::{BTreeMap, BTreeSet};

const ONE: i64 = 100;
const TARGETS: [&str; 5] = ["player", "banker", "tie", "player_pair", "banker_pair"];
const CHIPS: [i64; 7] = [1, 2, 5, 25, 100, 500, 1_000];

fn max(id: &str) -> i64 {
    match id {
        "player" | "banker" => 2_000 * ONE,
        "tie" => 250 * ONE,
        _ => 500 * ONE,
    }
}

fn fee(stake: i64) -> i64 {
    stake / 5
}

fn pair(id: &str) -> bool {
    id.ends_with("_pair")
}

fn stake(book: &PublicBook, id: &str) -> i64 {
    book.get(id).copied().unwrap_or(0)
}

fn main_book(book: &PublicBook) -> i64 {
    ["player", "banker", "tie"]
        .iter()
        .map(|id| stake(book, id))
        .sum()
}

/// What the oracle sees: only what the module reports.
struct Seen {
    book: PublicBook,
    previous: PublicBook,
    balance: i64,
    late: bool,
    chip: i64,
    undo: usize,
}

fn add_book(seen: &Seen, added: &PublicBook, empty: &'static str) -> Option<&'static str> {
    if added.is_empty() {
        return Some(empty);
    }
    if added.values().map(|s| s + fee(*s)).sum::<i64>() > seen.balance {
        return Some("insufficient_balance");
    }
    let mut candidate = seen.book.clone();
    for (id, s) in added {
        *candidate.entry(id.clone()).or_default() += s;
    }
    let main = main_book(&candidate);
    for id in TARGETS {
        let s = stake(&candidate, id);
        if s > max(id) {
            return Some("target_limit");
        }
        if seen.late && pair(id) && s > main / 5 {
            return Some("pair_late_shoe");
        }
    }
    None
}

/// The code the method behind `command` names first, or `None` when it accepts.
fn predict(seen: &Seen, command: &GameCommand) -> Option<&'static str> {
    match command {
        GameCommand::SelectChip { value } => {
            (!CHIPS.iter().any(|c| c * ONE == *value)).then_some("chip_unavailable")
        }
        GameCommand::PlaceNeighbours { .. } => Some("not_at_this_table"),
        GameCommand::Place { target, chips } => {
            let amount = i64::from(*chips) * seen.chip;
            let s = stake(&seen.book, target) + amount;
            if amount <= 0 || s % ONE != 0 || s < ONE || s > max(target) {
                return Some(if s > max(target) {
                    "target_limit"
                } else {
                    "below_step"
                });
            }
            if amount + fee(amount) > seen.balance {
                return Some("insufficient_balance");
            }
            (seen.late && pair(target) && s > main_book(&seen.book) / 5).then_some("pair_late_shoe")
        }
        GameCommand::Remove { target } => {
            let s = stake(&seen.book, target);
            if s == 0 {
                return Some("nothing_on_target");
            }
            let mut next = seen.book.clone();
            next.insert(target.clone(), s - s.min(seen.chip));
            let main = main_book(&next);
            (seen.late
                && TARGETS
                    .iter()
                    .any(|id| pair(id) && stake(&next, id) > main / 5))
            .then_some("pair_dependent")
        }
        GameCommand::Undo => (seen.undo == 0).then_some("nothing_to_undo"),
        GameCommand::Clear => seen.book.is_empty().then_some("empty_book"),
        GameCommand::Double => add_book(seen, &seen.book, "empty_book"),
        GameCommand::Rebet => {
            if seen.book.is_empty() {
                add_book(seen, &seen.previous, "no_previous_book")
            } else {
                Some("book_not_empty")
            }
        }
        GameCommand::PlaceFavourite { book } => {
            if book
                .iter()
                .any(|(id, s)| (*s < ONE || s % ONE != 0) && *s <= max(id))
            {
                return Some("below_step");
            }
            add_book(seen, book, "empty_book")
        }
    }
}

fn method(command: &GameCommand) -> &'static str {
    match command {
        GameCommand::SelectChip { .. } => "select_chip",
        GameCommand::PlaceNeighbours { .. } => "place_neighbours",
        GameCommand::Place { .. } => "place",
        GameCommand::Remove { .. } => "remove",
        GameCommand::Undo => "undo",
        GameCommand::Clear => "clear",
        GameCommand::Double => "double",
        GameCommand::Rebet => "rebet",
        GameCommand::PlaceFavourite { .. } => "place_favourite",
    }
}

fn random_command(rng: &mut StdRng) -> GameCommand {
    match rng.random_range(0..100) {
        0..=9 => GameCommand::SelectChip {
            value: if rng.random_range(0..10) == 0 {
                3 * ONE
            } else {
                CHIPS[rng.random_range(0..CHIPS.len())] * ONE
            },
        },
        10..=44 => GameCommand::Place {
            target: TARGETS[rng.random_range(0..TARGETS.len())].to_owned(),
            chips: rng.random_range(0..=3),
        },
        45..=59 => GameCommand::Remove {
            target: TARGETS[rng.random_range(0..TARGETS.len())].to_owned(),
        },
        60..=69 => GameCommand::Undo,
        70..=74 => GameCommand::Clear,
        75..=82 => GameCommand::Double,
        83..=90 => GameCommand::Rebet,
        91..=98 => {
            let mut book = PublicBook::new();
            for _ in 0..rng.random_range(0..=3) {
                let id = TARGETS[rng.random_range(0..TARGETS.len())];
                let s = match rng.random_range(0..12) {
                    0 => 50,
                    1 => 1_000 * ONE,
                    _ => CHIPS[rng.random_range(0..5)] * ONE,
                };
                book.insert(id.to_owned(), s);
            }
            GameCommand::PlaceFavourite { book }
        }
        _ => GameCommand::PlaceNeighbours {
            centre: "17".into(),
            count: 1,
        },
    }
}

fn changes_book(command: &GameCommand) -> bool {
    !matches!(
        command,
        GameCommand::SelectChip { .. } | GameCommand::PlaceNeighbours { .. } | GameCommand::Undo
    )
}

#[test]
fn every_refusal_carries_the_code_its_methods_order_names_and_no_acceptance_has_one() {
    let mut seen_codes: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut accepted: BTreeMap<&str, usize> = BTreeMap::new();
    for seed in 0..40_u64 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut spendable = 5_000 * ONE;
        let mut book = Book::new(seed, PROFILE.rules, spendable);
        let mut undo = 0_usize;
        for step in 0..1_500 {
            if rng.random_range(0..100) < 12 {
                book.settle_coup()
                    .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
                undo = 0;
                continue;
            }
            if rng.random_range(0..100) < 3 {
                spendable = match rng.random_range(0..3) {
                    0 => rng.random_range(0..50) * 30,
                    1 => rng.random_range(0..400) * ONE,
                    _ => 5_000 * ONE,
                };
                book.observe_spendable(spendable);
            }
            let command = random_command(&mut rng);
            let seen = Seen {
                book: book.public_book(),
                previous: book.previous_book(),
                balance: book.balance(),
                late: book.late_shoe(),
                chip: book.chip(),
                undo,
            };
            let predicted = predict(&seen, &command);
            let got = book.command(&command);
            let context = format!("seed {seed} step {step} {command:?} late {}", seen.late);
            match (&got, predicted) {
                (Ok(_), None) => {
                    *accepted.entry(method(&command)).or_default() += 1;
                    if changes_book(&command) {
                        undo = (undo + 1).min(128);
                    } else if command == GameCommand::Undo {
                        undo -= 1;
                    }
                }
                (Err(refusal), Some(code)) => {
                    assert_eq!(refusal.rule, code, "{context}");
                    assert_eq!(book.public_book(), seen.book, "{context}: refusal wrote");
                    assert_eq!(book.balance(), seen.balance, "{context}: refusal wrote");
                    seen_codes
                        .entry(method(&command))
                        .or_default()
                        .insert(refusal.rule.clone());
                }
                (Ok(_), Some(code)) => unreachable!("{context}: accepted, oracle says {code}"),
                (Err(refusal), None) => {
                    unreachable!("{context}: refused {}, oracle accepts", refusal.rule)
                }
            }
        }
    }
    assert_every_order_was_exercised(&seen_codes, &accepted);
}

/// Each method's order was exercised through every code it can name, and every edit method
/// was accepted at least once.
fn assert_every_order_was_exercised(
    seen_codes: &BTreeMap<&str, BTreeSet<String>>,
    accepted: &BTreeMap<&str, usize>,
) {
    let codes = |method: &str| -> Vec<String> {
        seen_codes
            .get(method)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default()
    };
    let list = |codes: &[&str]| -> Vec<String> { codes.iter().map(|c| (*c).to_owned()).collect() };
    assert_eq!(
        codes("place"),
        list(&[
            "below_step",
            "insufficient_balance",
            "pair_late_shoe",
            "target_limit"
        ])
    );
    assert_eq!(
        codes("remove"),
        list(&["nothing_on_target", "pair_dependent"])
    );
    // A book on the table always meets the late-shoe cap (late changes only at a coup, which
    // clears the book, and every edit is checked), and doubling keeps each Pair within a fifth:
    // a double can never be named `pair_late_shoe`, though its order would.
    assert_eq!(
        codes("double"),
        list(&["empty_book", "insufficient_balance", "target_limit"])
    );
    // Rebet lays a book that met its limits onto an empty one, so it never passes a limit;
    // it can pass the late-shoe cap when the shoe turned late after that book.
    assert_eq!(
        codes("rebet"),
        list(&[
            "book_not_empty",
            "insufficient_balance",
            "no_previous_book",
            "pair_late_shoe"
        ])
    );
    assert_eq!(
        codes("place_favourite"),
        list(&[
            "below_step",
            "empty_book",
            "insufficient_balance",
            "pair_late_shoe",
            "target_limit"
        ])
    );
    for method in [
        "place",
        "remove",
        "undo",
        "clear",
        "double",
        "rebet",
        "place_favourite",
    ] {
        assert!(
            accepted.get(method).copied().unwrap_or(0) > 0,
            "{method} never accepted"
        );
    }
}
