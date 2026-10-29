//! DT-01: Meridian Dragon Tiger's book model over the rule crate's `Table` (spec "The slot
//! and the module"; grill Q57–Q68, F2, F3, C6). Amounts are cents of the local unit; the
//! expected limits, steps and texts are the table's published ones (grill Q24, Q68).
use craps_terminal::baccarat::rules::Card;
use craps_terminal::dragon_tiger::rules::{Round, Table};
use edge_table_server::game::GameCommand;
use edge_table_server::games::dragon_tiger::book::BookModel;
use edge_table_server::protocol::{EventBody, PublicBook, Refusal};
use std::collections::BTreeSet;

fn model(spendable: i64) -> BookModel {
    BookModel::new(Table::new(7), spendable)
}

fn place(target: &str, chips: u32) -> GameCommand {
    GameCommand::Place {
        target: target.into(),
        chips,
    }
}

fn chip(value: i64) -> GameCommand {
    GameCommand::SelectChip { value }
}

fn book(entries: &[(&str, i64)]) -> PublicBook {
    entries.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()
}

/// Applies `command`, which must be accepted.
fn ok(model: &mut BookModel, command: &GameCommand) -> Vec<EventBody> {
    model
        .command(command)
        .unwrap_or_else(|refusal| unreachable!("{command:?} refused: {refusal:?}"))
        .events
}

/// Applies `command`, which must be refused, and checks that nothing changed.
fn refused(model: &mut BookModel, command: &GameCommand) -> Refusal {
    let (before, balance, chip) = (model.book(), model.balance(), model.chip());
    let refusal = match model.command(command) {
        Ok(edit) => unreachable!("{command:?} accepted: {edit:?}"),
        Err(refusal) => Refusal::from(refusal),
    };
    assert_eq!(model.book(), before, "{command:?} changed the book");
    assert_eq!(model.balance(), balance, "{command:?} changed the balance");
    assert_eq!(model.chip(), chip, "{command:?} changed the chip");
    refusal
}

fn settle(model: &mut BookModel) {
    let round = Round {
        dragon: Card { rank: 9, suit: 0 },
        tiger: Card { rank: 4, suit: 1 },
    };
    model.commit().unwrap_or_else(|r| unreachable!("{r:?}"));
    model.settle(round).unwrap_or_else(|e| unreachable!("{e}"));
}

#[test]
fn opens_on_the_one_chip_with_an_empty_book() {
    let model = model(10_000);
    assert_eq!(model.chip(), 100);
    assert!(model.book().is_empty());
    assert_eq!(model.total_bet(), 0);
    assert_eq!(model.balance(), 10_000);
}

#[test]
fn select_chip_takes_the_tables_chips_only() {
    let mut model = model(10_000);
    assert_eq!(
        ok(&mut model, &chip(500)),
        [EventBody::ChipSelected { chip: 500 }]
    );
    assert_eq!(model.chip(), 500);
    let refusal = refused(&mut model, &chip(1_000));
    assert_eq!(refusal.rule, "chip_unavailable");
    assert_eq!(
        refusal.reason,
        "Chips are 0.50, 1.00, 2.00, 5.00, 25.00, 100.00 or 500.00"
    );
}

#[test]
fn place_n_chips_is_one_edit_reported_as_book_changed() {
    let mut model = model(10_000);
    ok(&mut model, &chip(200));
    let events = ok(&mut model, &place("dragon", 5));
    assert_eq!(
        events,
        [EventBody::BookChanged {
            command: "place".into(),
            book: book(&[("dragon", 1_000)]),
            locked: BTreeSet::new(),
            total_bet: 1_000,
            balance: 9_000,
            reveal_at: None,
        }]
    );
    assert_eq!(model.undo_depth(), 1, "five chips are one undo step");
    ok(&mut model, &GameCommand::Undo);
    assert!(model.book().is_empty());
    assert_eq!(model.balance(), 10_000);
}

#[test]
fn a_book_may_back_both_sides() {
    let mut model = model(10_000);
    ok(&mut model, &place("dragon", 1));
    ok(&mut model, &place("tiger", 1));
    ok(&mut model, &place("tie", 1));
    ok(&mut model, &place("suited_tie", 1));
    assert_eq!(
        model.book(),
        book(&[
            ("dragon", 100),
            ("tiger", 100),
            ("tie", 100),
            ("suited_tie", 100)
        ])
    );
    assert_eq!(model.total_bet(), 400);
    assert_eq!(model.balance(), 9_600);
}

#[test]
fn place_refusals_are_named_and_change_nothing() {
    let mut model = model(10_000);
    let zero = refused(&mut model, &place("dragon", 0));
    assert_eq!(
        (zero.rule.as_str(), zero.reason.as_str()),
        ("stake_step", "Steps of 0.50")
    );
    assert_eq!(zero.live_limit, Some(50));

    let unknown = refused(&mut model, &place("banker", 1));
    assert_eq!(unknown.rule, "unknown_target");

    // 600.00 on Suited Tie, whose limit is 500.00: refused whole, never clipped.
    let mut rich = self::model(10_000_000);
    ok(&mut rich, &chip(10_000));
    let over = refused(&mut rich, &place("suited_tie", 6));
    assert_eq!(over.rule, "target_limit");
    assert_eq!(over.reason, "Suited Tie limit 500.00");
    assert_eq!(over.live_limit, Some(50_000));
    ok(&mut rich, &place("tie", 9));
    let tie = refused(&mut rich, &place("tie", 2));
    assert_eq!(
        (tie.rule.as_str(), tie.reason.as_str()),
        ("target_limit", "Tie limit 1,000.00")
    );
    ok(&mut rich, &chip(50_000));
    ok(&mut rich, &place("dragon", 10));
    let dragon = refused(&mut rich, &place("dragon", 1));
    assert_eq!(dragon.reason, "Dragon limit 5,000.00");

    let mut poor = self::model(350);
    ok(&mut poor, &chip(500));
    let short = refused(&mut poor, &place("tiger", 1));
    assert_eq!(short.rule, "insufficient_balance");
    assert_eq!(short.reason, "Balance 3.50 cannot cover this chip");
}

/// Grill Q57: the crate keeps its own balance and undo restores a snapshot of it; the model
/// sets it from the spendable amount before every edit, so a deposit counts at once.
#[test]
fn placement_after_a_deposit_and_an_undo_uses_the_new_spendable() {
    let mut model = model(300);
    ok(&mut model, &chip(200));
    ok(&mut model, &place("dragon", 1));
    assert_eq!(model.balance(), 100);
    model.observe_spendable(2_300);
    assert_eq!(model.balance(), 2_100);
    ok(&mut model, &GameCommand::Undo);
    assert_eq!(model.balance(), 2_300);
    // 2,000.00 would not have fitted the old 3.00; it fits the new 23.00.
    ok(&mut model, &place("dragon", 10));
    assert_eq!(model.total_bet(), 2_000);
    assert_eq!(model.balance(), 300);
    let short = refused(&mut model, &place("dragon", 2));
    assert_eq!(short.reason, "Balance 3.00 cannot cover this chip");
    // The settle helper is exercised here too: the next hand starts from an empty book.
    settle(&mut model);
    assert!(model.book().is_empty());
}

#[test]
fn remove_takes_one_chip_or_what_is_left() {
    let mut model = model(10_000);
    ok(&mut model, &chip(200));
    ok(&mut model, &place("tiger", 2));
    ok(&mut model, &chip(500));
    let events = ok(
        &mut model,
        &GameCommand::Remove {
            target: "tiger".into(),
        },
    );
    assert_eq!(
        events,
        [EventBody::BookChanged {
            command: "remove".into(),
            book: PublicBook::new(),
            locked: BTreeSet::new(),
            total_bet: 0,
            balance: 10_000,
            reveal_at: None,
        }]
    );
    let nothing = refused(
        &mut model,
        &GameCommand::Remove {
            target: "tiger".into(),
        },
    );
    assert_eq!(
        (nothing.rule.as_str(), nothing.reason.as_str()),
        ("nothing_on_target", "Nothing on Tiger")
    );
    ok(&mut model, &chip(100));
    ok(&mut model, &place("tie", 3));
    ok(
        &mut model,
        &GameCommand::Remove {
            target: "tie".into(),
        },
    );
    assert_eq!(model.book(), book(&[("tie", 200)]));
    let unknown = refused(
        &mut model,
        &GameCommand::Remove {
            target: "player".into(),
        },
    );
    assert_eq!(unknown.rule, "unknown_target");
}

#[test]
fn clear_empties_the_book_as_one_step_and_undo_restores_it() {
    let mut model = model(10_000);
    ok(&mut model, &place("dragon", 3));
    ok(&mut model, &place("tie", 1));
    ok(&mut model, &GameCommand::Clear);
    assert!(model.book().is_empty());
    assert_eq!(model.balance(), 10_000);
    ok(&mut model, &GameCommand::Undo);
    assert_eq!(model.book(), book(&[("dragon", 300), ("tie", 100)]));
    // Clearing an empty book changes nothing and is no undo step, as at the salon.
    let mut empty = self::model(10_000);
    ok(&mut empty, &GameCommand::Clear);
    assert_eq!(empty.undo_depth(), 0);
}

#[test]
fn undo_with_nothing_to_undo_is_refused() {
    let mut model = model(10_000);
    let refusal = refused(&mut model, &GameCommand::Undo);
    assert_eq!(
        (refusal.rule.as_str(), refusal.reason.as_str()),
        ("nothing_to_undo", "Nothing to undo")
    );
}

#[test]
fn double_is_all_or_nothing() {
    let mut model = model(10_000);
    let empty = refused(&mut model, &GameCommand::Double);
    assert_eq!(
        (empty.rule.as_str(), empty.reason.as_str()),
        ("empty_book", "Place a bet first")
    );
    ok(&mut model, &place("dragon", 2));
    ok(&mut model, &place("tie", 1));
    ok(&mut model, &GameCommand::Double);
    assert_eq!(model.book(), book(&[("dragon", 400), ("tie", 200)]));
    assert_eq!(model.balance(), 9_400);
    ok(&mut model, &GameCommand::Undo);
    assert_eq!(model.book(), book(&[("dragon", 200), ("tie", 100)]));

    // Past a limit: Suited Tie at 300.00 would double to 600.00 over its 500.00. Dragon fits;
    // nothing moves, never clipped.
    let mut rich = self::model(10_000_000);
    ok(&mut rich, &chip(10_000));
    ok(&mut rich, &place("dragon", 1));
    ok(&mut rich, &place("suited_tie", 3));
    let over = refused(&mut rich, &GameCommand::Double);
    assert_eq!(over.rule, "target_limit");
    assert_eq!(over.reason, "Suited Tie limit 500.00");
    assert_eq!(over.live_limit, Some(50_000));

    // Past the balance.
    let mut poor = self::model(500);
    ok(&mut poor, &chip(200));
    ok(&mut poor, &place("dragon", 2));
    let short = refused(&mut poor, &GameCommand::Double);
    assert_eq!(short.rule, "insufficient_balance");
    assert_eq!(short.reason, "Balance 1.00 cannot cover doubling the book");
}

#[test]
fn rebet_restores_the_last_book_onto_an_empty_one() {
    let mut model = model(10_000);
    let none = refused(&mut model, &GameCommand::Rebet);
    assert_eq!(
        (none.rule.as_str(), none.reason.as_str()),
        ("no_previous_book", "No previous hand to rebet")
    );
    ok(&mut model, &place("dragon", 5));
    ok(&mut model, &place("suited_tie", 1));
    settle(&mut model);
    assert_eq!(
        model.previous_book(),
        book(&[("dragon", 500), ("suited_tie", 100)])
    );
    ok(&mut model, &place("tie", 1));
    let busy = refused(&mut model, &GameCommand::Rebet);
    assert_eq!(
        (busy.rule.as_str(), busy.reason.as_str()),
        ("book_not_empty", "Clear the book to rebet")
    );
    ok(&mut model, &GameCommand::Clear);
    let events = ok(&mut model, &GameCommand::Rebet);
    assert!(matches!(&events[..], [EventBody::BookChanged { command, .. }] if command == "rebet"));
    assert_eq!(model.book(), book(&[("dragon", 500), ("suited_tie", 100)]));

    // Past the balance: refused whole.
    model.observe_spendable(550);
    ok(&mut model, &GameCommand::Clear);
    let short = refused(&mut model, &GameCommand::Rebet);
    assert_eq!(short.rule, "no_affordable_previous_book");
    assert_eq!(short.reason, "Balance cannot cover the last book");
}

#[test]
fn a_favourite_is_one_undo_step_all_or_nothing() {
    let favourite = book(&[("dragon", 1_000), ("tie", 250)]);
    let place_favourite = GameCommand::PlaceFavourite {
        book: favourite.clone(),
    };

    // Onto an empty book.
    let mut model = model(10_000);
    let events = ok(&mut model, &place_favourite);
    assert!(
        matches!(&events[..], [EventBody::BookChanged { command, .. }] if command == "place_favourite")
    );
    assert_eq!(model.book(), favourite);
    assert_eq!(model.undo_depth(), 1);
    ok(&mut model, &GameCommand::Undo);
    assert!(model.book().is_empty());

    // Onto a non-empty book: added to it, one step.
    ok(&mut model, &place("dragon", 2));
    ok(&mut model, &place_favourite);
    assert_eq!(model.book(), book(&[("dragon", 1_200), ("tie", 250)]));
    ok(&mut model, &GameCommand::Undo);
    assert_eq!(model.book(), book(&[("dragon", 200)]));

    // The real last book survives a favourite.
    settle(&mut model);
    ok(&mut model, &place_favourite);
    ok(&mut model, &GameCommand::Clear);
    ok(&mut model, &GameCommand::Rebet);
    assert_eq!(model.book(), book(&[("dragon", 200)]));

    // All or nothing: past the balance, past a limit, an unknown target, an empty book and
    // a stake off the step.
    let mut poor = self::model(1_000);
    let short = refused(&mut poor, &place_favourite);
    assert_eq!(short.rule, "insufficient_balance");
    assert_eq!(short.reason, "Balance 10.00 cannot cover this favourite");
    let mut rich = self::model(10_000_000);
    ok(&mut rich, &chip(50_000));
    ok(&mut rich, &place("suited_tie", 1));
    let over = refused(
        &mut rich,
        &GameCommand::PlaceFavourite {
            book: book(&[("tiger", 100), ("suited_tie", 50)]),
        },
    );
    assert_eq!(over.rule, "target_limit");
    assert_eq!(
        rich.book(),
        book(&[("suited_tie", 50_000)]),
        "Tiger was not placed"
    );
    let unknown = refused(
        &mut rich,
        &GameCommand::PlaceFavourite {
            book: book(&[("banker", 100)]),
        },
    );
    assert_eq!(unknown.rule, "unknown_target");
    let empty = refused(
        &mut rich,
        &GameCommand::PlaceFavourite {
            book: PublicBook::new(),
        },
    );
    assert_eq!(empty.rule, "empty_book");
    let odd = refused(
        &mut rich,
        &GameCommand::PlaceFavourite {
            book: book(&[("tie", 30)]),
        },
    );
    assert_eq!(odd.rule, "stake_step");
}

#[test]
fn neighbours_are_not_offered_here() {
    let mut model = model(10_000);
    let refusal = refused(
        &mut model,
        &GameCommand::PlaceNeighbours {
            centre: "7".into(),
            count: 2,
        },
    );
    assert_eq!(refusal.rule, "not_at_this_table");
}

#[test]
fn a_committed_book_is_closed_to_every_edit() {
    let mut model = model(10_000);
    assert_eq!(
        model.commit().map_err(Refusal::from).err().map(|r| r.rule),
        Some("empty_book".into())
    );
    ok(&mut model, &place("dragon", 1));
    assert_eq!(model.commit(), Ok(book(&[("dragon", 100)])));
    for command in [
        chip(200),
        place("tiger", 1),
        GameCommand::Remove {
            target: "dragon".into(),
        },
        GameCommand::Undo,
        GameCommand::Clear,
        GameCommand::Double,
        GameCommand::Rebet,
        GameCommand::PlaceFavourite {
            book: book(&[("tie", 100)]),
        },
    ] {
        let refusal = refused(&mut model, &command);
        assert_eq!(
            (refusal.rule.as_str(), refusal.reason.as_str()),
            ("bets_closed", "Bets are closed")
        );
    }
    model.release();
    ok(&mut model, &place("tiger", 1));
}

/// Grill F3: settling clears the crate's undo stack, and the model's count with it.
#[test]
fn undo_after_a_settle_is_refused() {
    let mut model = model(10_000);
    ok(&mut model, &place("dragon", 1));
    ok(&mut model, &place("tiger", 1));
    settle(&mut model);
    assert_eq!(model.undo_depth(), 0);
    let refusal = refused(&mut model, &GameCommand::Undo);
    assert_eq!(refusal.rule, "nothing_to_undo");
}

mod property {
    use super::{book, chip, model, ok, place, settle};
    use craps_terminal::dragon_tiger::rules::{Bet, CHIPS};
    use edge_table_server::game::GameCommand;
    use edge_table_server::games::dragon_tiger::book::BookModel;
    use edge_table_server::protocol::{PublicBook, Refusal};
    use rand::{rngs::StdRng, Rng, SeedableRng};

    const TARGETS: [&str; 4] = ["dragon", "tiger", "tie", "suited_tie"];

    /// The table's published maximum of a target (grill Q24), written out here.
    fn max(target: &str) -> i64 {
        match target {
            "dragon" | "tiger" => 500_000,
            "tie" => 100_000,
            _ => 50_000,
        }
    }

    fn stake(model: &BookModel, target: &str) -> i64 {
        model.book().get(target).copied().unwrap_or(0)
    }

    fn total(book: &PublicBook) -> i64 {
        book.values().sum()
    }

    /// Every code a command could be refused with, and whether its predicate holds before
    /// the command, from facts the player sees: the book, the chip, the balance, the last
    /// book and the published limits.
    fn predicates(model: &BookModel, command: &GameCommand) -> Vec<(&'static str, bool)> {
        let balance = model.balance();
        match command {
            GameCommand::Place { target, chips } => {
                let amount = i64::from(*chips) * model.chip();
                vec![
                    ("stake_step", *chips == 0),
                    ("target_limit", stake(model, target) + amount > max(target)),
                    ("insufficient_balance", amount > balance),
                ]
            }
            GameCommand::Remove { target } => {
                vec![("nothing_on_target", stake(model, target) == 0)]
            }
            GameCommand::Double => {
                let book = model.book();
                vec![
                    ("empty_book", book.is_empty()),
                    ("insufficient_balance", total(&book) > balance),
                    ("target_limit", book.iter().any(|(t, s)| 2 * s > max(t))),
                ]
            }
            GameCommand::Rebet => {
                let previous = model.previous_book();
                vec![
                    ("book_not_empty", !model.book().is_empty()),
                    ("no_previous_book", previous.is_empty()),
                    ("no_affordable_previous_book", total(&previous) > balance),
                ]
            }
            GameCommand::PlaceFavourite { book } => vec![
                ("empty_book", book.is_empty()),
                ("insufficient_balance", total(book) > balance),
                (
                    "target_limit",
                    book.iter().any(|(t, s)| stake(model, t) + s > max(t)),
                ),
            ],
            _ => vec![],
        }
    }

    fn random_command(rng: &mut StdRng) -> GameCommand {
        let target = TARGETS[rng.random_range(0..TARGETS.len())].to_owned();
        match rng.random_range(0..10) {
            0 => chip(CHIPS[rng.random_range(0..CHIPS.len())]),
            1..=3 => GameCommand::Place {
                target,
                chips: rng.random_range(0..6),
            },
            4 => GameCommand::Remove { target },
            5 => GameCommand::Double,
            6 => GameCommand::Rebet,
            7 => GameCommand::PlaceFavourite {
                book: book(&[(
                    TARGETS[rng.random_range(0..4)],
                    50 * rng.random_range(1..400),
                )]),
            },
            8 => GameCommand::Clear,
            _ => GameCommand::Undo,
        }
    }

    /// Grill Q66: random edit sequences, with deposits and settles between them. Every
    /// refusal names exactly one code and that code's predicate holds; no accepted edit has
    /// a predicate that holds.
    #[test]
    fn every_refusal_is_named_by_a_predicate_that_holds() {
        let mut refusals = std::collections::BTreeMap::<String, u32>::new();
        for seed in 0..64 {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut model = model(rng.random_range(0..2_000_000));
            for _ in 0..400 {
                if rng.random_range(0..40) == 0 {
                    model.observe_spendable(rng.random_range(0..2_000_000));
                }
                if rng.random_range(0..60) == 0 && !model.book().is_empty() {
                    settle(&mut model);
                }
                let command = random_command(&mut rng);
                let predicates = predicates(&model, &command);
                match model.command(&command) {
                    Ok(_) => {
                        let held: Vec<_> = predicates.iter().filter(|(_, h)| *h).collect();
                        assert!(held.is_empty(), "{command:?} accepted although {held:?}");
                    }
                    Err(refusal) => {
                        let refusal = Refusal::from(refusal);
                        let named: Vec<_> = predicates
                            .iter()
                            .filter(|(code, _)| *code == refusal.rule)
                            .collect();
                        if !matches!(command, GameCommand::Undo) {
                            assert_eq!(named.len(), 1, "{command:?} refused {}", refusal.rule);
                            assert!(
                                named[0].1,
                                "{command:?} refused {} without cause",
                                refusal.rule
                            );
                            // Q66: when several hold, the first in the crate's order names it.
                            let first = predicates.iter().find(|(_, held)| *held);
                            assert_eq!(
                                first.map(|(code, _)| *code),
                                Some(refusal.rule.as_str()),
                                "{command:?}: refusal precedence"
                            );
                        }
                        *refusals.entry(refusal.rule).or_default() += 1;
                    }
                }
            }
        }
        for code in [
            "stake_step",
            "target_limit",
            "insufficient_balance",
            "nothing_on_target",
            "empty_book",
            "book_not_empty",
            "no_previous_book",
            "no_affordable_previous_book",
            "nothing_to_undo",
        ] {
            assert!(
                refusals.contains_key(code),
                "the walk never met {code}: {refusals:?}"
            );
        }
    }

    /// Grill F2: 200 edits, then undo until `nothing_to_undo`. The model and the crate agree
    /// edit for edit: each undo restores the book a shadow stack recorded, and exactly the
    /// last 128 edits can be taken back.
    #[test]
    fn two_hundred_edits_then_undo_to_the_crates_cap() {
        let mut model = model(100_000_000);
        let mut shadow: Vec<PublicBook> = Vec::new();
        let mut rng = StdRng::seed_from_u64(200);
        let mut edits = 0;
        while edits < 200 {
            let target = TARGETS[rng.random_range(0..4)];
            let command = if rng.random_range(0..4) == 0 && stake(&model, target) > 0 {
                GameCommand::Remove {
                    target: target.into(),
                }
            } else {
                place(target, rng.random_range(1..3))
            };
            let before = model.book();
            if model.command(&command).is_ok() {
                shadow.push(before);
                edits += 1;
            }
        }
        assert_eq!(model.undo_depth(), 128);
        let mut undone = 0;
        while model.command(&GameCommand::Undo).is_ok() {
            let expected = shadow
                .pop()
                .unwrap_or_else(|| unreachable!("undid past the shadow"));
            assert_eq!(model.book(), expected, "undo {undone}");
            assert_eq!(model.stakes().values().sum::<i64>(), model.total_bet());
            undone += 1;
        }
        assert_eq!(undone, 128);
        assert_eq!(
            shadow.len(),
            200 - 128,
            "the 72 oldest edits are beyond the crate's cap"
        );
        ok(&mut model, &place("dragon", 1));
        ok(&mut model, &GameCommand::Undo);
    }

    #[test]
    fn double_and_favourite_over_both_the_balance_and_the_limit_name_the_balance() {
        // 300.00 on Suited Tie (limit 500.00) out of 500.00 spendable, so 200.00 left: doubling
        // (or adding a 300.00 favourite) breaks both the balance and the limit. The crate
        // checks the balance first.
        let mut model = model(50_000);
        ok(&mut model, &chip(10_000));
        ok(&mut model, &place("suited_tie", 3));
        let refusal = super::refused(&mut model, &GameCommand::Double);
        assert_eq!(refusal.rule, "insufficient_balance", "balance before limit");
        let favourite = GameCommand::PlaceFavourite {
            book: book(&[("suited_tie", 30_000)]),
        };
        let refusal = super::refused(&mut model, &favourite);
        assert_eq!(refusal.rule, "insufficient_balance", "balance before limit");
    }

    #[test]
    fn crate_order_for_a_chip_over_both_the_limit_and_the_balance() {
        // Suited Tie at 500.00 already; one more 500.00 chip with 1.00 left: the crate
        // checks the limit before the balance.
        let mut model = model(50_100);
        ok(&mut model, &chip(50_000));
        ok(&mut model, &place("suited_tie", 1));
        let refusal = super::refused(&mut model, &place("suited_tie", 1));
        assert_eq!(refusal.rule, "target_limit");
        let _ = Bet::SuitedTie;
    }
}

#[test]
fn target_facts_are_the_static_part_of_the_quote() {
    let mut model = model(10_000);
    ok(&mut model, &place("dragon", 3));
    let facts = model
        .target_facts("dragon")
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.id, "dragon");
    assert_eq!(facts.name, "Dragon");
    assert_eq!(facts.payout, 1);
    assert_eq!(facts.payout_line, "1:1 · half back on a tie");
    assert_eq!((facts.stake, facts.chip, facts.limit), (300, 100, 500_000));
    let suited = model
        .target_facts("suited_tie")
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        (suited.payout, suited.payout_line.as_str(), suited.stake),
        (50, "50:1", 0)
    );
    assert!(model.target_facts("banker").is_err());
}

#[test]
fn describe_counts_the_fewest_chips() {
    use edge_table_server::games::dragon_tiger::book::describe;
    // 7.50 = 5 + 2 + 0.50 (three chips); 600.00 = 500 + 100 (two).
    let facts = describe(&book(&[("dragon", 750), ("tie", 60_000)]))
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.chips, 5);
    assert_eq!(facts.numbers, ["Dragon", "Tie"]);
    assert!(describe(&book(&[("banker", 100)])).is_err());
}

/// Every refusal the book can produce, with sample amounts, for the string scan.
fn every_refusal() -> Vec<edge_table_server::games::dragon_tiger::book::BookRefusal> {
    use craps_terminal::dragon_tiger::rules::Bet;
    use edge_table_server::games::dragon_tiger::book::{BookRefusal, Cover};
    let mut all = Vec::new();
    for bet in Bet::ALL {
        for refusal in [
            BookRefusal::UnknownTarget,
            BookRefusal::ChipUnavailable,
            BookRefusal::StakeStep,
            BookRefusal::TargetLimit {
                bet,
                limit: bet.max(),
            },
            BookRefusal::InsufficientBalance {
                balance: 350,
                cover: Cover::Chip,
            },
            BookRefusal::InsufficientBalance {
                balance: 1_234_567,
                cover: Cover::Double,
            },
            BookRefusal::InsufficientBalance {
                balance: 0,
                cover: Cover::Favourite,
            },
            BookRefusal::NothingOnTarget { bet },
            BookRefusal::NothingToUndo,
            BookRefusal::EmptyBook,
            BookRefusal::BookNotEmpty,
            BookRefusal::NoPreviousBook,
            BookRefusal::NoAffordablePreviousBook,
            BookRefusal::BetsClosed,
            BookRefusal::NotAtThisTable,
        ] {
            // A new refusal must be added above: this match has no wildcard.
            match refusal {
                BookRefusal::UnknownTarget
                | BookRefusal::ChipUnavailable
                | BookRefusal::StakeStep
                | BookRefusal::TargetLimit { .. }
                | BookRefusal::InsufficientBalance { .. }
                | BookRefusal::NothingOnTarget { .. }
                | BookRefusal::NothingToUndo
                | BookRefusal::EmptyBook
                | BookRefusal::BookNotEmpty
                | BookRefusal::NoPreviousBook
                | BookRefusal::NoAffordablePreviousBook
                | BookRefusal::BetsClosed
                | BookRefusal::NotAtThisTable => {}
            }
            all.push(refusal);
        }
    }
    all
}

/// Grill Q12, Q13: no string the module produces carries "$", "captured" or a reference
/// mark: every refusal text, the roster's words and the edits' command names.
#[test]
fn no_displayed_string_carries_a_dollar_captured_or_a_mark() {
    use edge_table_server::games::dragon_tiger::book::{BookRefusal, Cover};
    use edge_table_server::games::dragon_tiger::roster;
    const MARKS: [&str; 13] = [
        "$",
        "captured",
        "First Person",
        "Evolution",
        "Go Live",
        "Maximum bet",
        "can't bet on both sides",
        "free hand",
        "Shuffle shoe",
        "Preview potential outcome",
        "observe trends",
        "CUT THE DECK",
        "EvoCardo",
    ];
    let mut strings: Vec<String> = Vec::new();
    for refusal in every_refusal() {
        strings.push(refusal.text());
        strings.push(refusal.code().into());
    }
    let artifact = roster::artifact_json().unwrap_or_default();
    strings.push(artifact);
    strings.extend(
        [
            "place",
            "remove",
            "undo",
            "clear",
            "double",
            "rebet",
            "place_favourite",
        ]
        .map(String::from),
    );
    for string in &strings {
        for mark in MARKS {
            assert!(!string.contains(mark), "{string:?} carries {mark:?}");
        }
        assert!(
            !string
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "{string:?} carries a CJK character"
        );
    }
    assert_eq!(
        BookRefusal::InsufficientBalance {
            balance: 1_234_567,
            cover: Cover::Double
        }
        .text(),
        "Balance 12,345.67 cannot cover doubling the book"
    );
}

/// A favourite arrives from outside the table: stakes near the integer limit are refused,
/// never summed past it.
#[test]
fn a_favourite_with_huge_stakes_is_refused_without_overflow() {
    let huge = i64::MAX - i64::MAX % 50;
    let mut model = model(10_000_000);
    let over = refused(
        &mut model,
        &GameCommand::PlaceFavourite {
            book: book(&[("dragon", huge), ("tiger", huge)]),
        },
    );
    assert_eq!(over.rule, "insufficient_balance");
    let mut infinite = self::model(i64::MAX);
    let over = refused(
        &mut infinite,
        &GameCommand::PlaceFavourite {
            book: book(&[("dragon", huge), ("tiger", huge)]),
        },
    );
    assert_eq!(over.rule, "target_limit");
}

#[test]
fn a_quote_preview_names_the_current_balance_without_reserving_a_chip() {
    use craps_terminal::dragon_tiger::rules::Bet;
    use edge_table_server::games::dragon_tiger::book::{BookRefusal, Cover};
    let mut model = model(100_000);
    ok(&mut model, &chip(100));
    model.observe_spendable(50);
    let before = (model.book(), model.balance(), model.undo_depth());
    assert_eq!(
        model.added(Bet::Dragon),
        Err(BookRefusal::InsufficientBalance {
            balance: 50,
            cover: Cover::Chip
        })
    );
    assert_eq!((model.book(), model.balance(), model.undo_depth()), before);
}
