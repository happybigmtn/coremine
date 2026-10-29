//! Book parity (ADR 0003 §4; spec "Book model"): the terminal table `rules::Table` and the
//! table's own book model, driven side by side, agree on the book, the total, what is left
//! to place and the refusal (rule and order) after every step.
use craps_terminal::xxxtreme_lightning_roulette::rules::{Bet, Table, CHIPS, INITIAL_BALANCE};
use edge_table_server::games::xxxtreme_lightning_roulette::book::{
    BookCommand, BookModel, Refusal, UNDO_DEPTH,
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::BTreeMap;

#[test]
fn a_chip_larger_than_the_room_is_clamped_like_the_terminal_table() {
    let mut table = Table::new(1);
    let mut model = BookModel::new(INITIAL_BALANCE);
    let seventeen = Bet::Straight(17);
    assert!(table.place(seventeen, 50_000).is_ok());
    assert!(model
        .apply(BookCommand::Stake {
            target: seventeen,
            amount: 50_000
        })
        .is_ok());
    assert_eq!(&table.stakes, model.book());
    assert_eq!(table.balance, model.balance());
    assert_eq!(model.book().get(&seventeen), Some(&10_000));
}

/// The terminal table's refusal message, as the model's stable rule name.
fn terminal_rule(message: &str) -> &'static str {
    match message {
        "Target is outside this European topology" => "unknown_target",
        "Per-target limit reached" => "target_limit",
        "Local minimum/step is $0.10" => "stake_step",
        "Insufficient local balance" => "insufficient_balance",
        "Table limit reached" => "table_limit",
        "Insufficient balance/table capacity to double all bets" => "double_capacity",
        "No edit to undo" => "nothing_to_undo",
        "Place a bet first" => "empty_book",
        "Clear the current book before rebetting" => "book_not_empty",
        "No affordable previous book" => "no_affordable_previous_book",
        other => unreachable!("an unmapped terminal refusal: {other}"),
    }
}

/// Targets off the roster, which both refuse as outside the topology.
const OFF_ROSTER: [Bet; 6] = [
    Bet::Straight(37),
    Bet::Split([1, 3]),
    Bet::Split([3, 4]),
    Bet::Corner(3),
    Bet::Street(2),
    Bet::Dozen(4),
];

/// Amounts that reach every eligibility rule: the chips, off-step and non-positive stakes,
/// each target family's limit, stakes past them and past the table maximum.
const AMOUNTS: [i64; 22] = [
    10, 50, 100, 500, 2_500, 10_000, 50_000, 0, -10, 5, 15, 1_005, 75_000, 100_000, 150_000,
    300_000, 500_000, 500_010, 1_000_000, 12_500_000, 12_500_010, 20,
];

/// Spendable amounts: broke, a few chips, the terminal's opening balance, and enough to run
/// into the table maximum.
const SPENDABLE: [i64; 5] = [0, 120, INITIAL_BALANCE, 2_000_000, 40_000_000];

#[derive(Clone, Copy, Debug)]
enum Step {
    Edit(BookCommand),
    Spin,
}

struct Side {
    table: Table,
    model: BookModel,
}

impl Side {
    fn new(seed: u64, spendable: i64) -> Self {
        let mut table = Table::new(seed);
        table.balance = spendable;
        Self {
            table,
            model: BookModel::new(spendable),
        }
    }

    /// Applies `step` to both and returns each side's refusal rule, if any.
    fn step(&mut self, step: Step) -> (Option<&'static str>, Option<&'static str>) {
        match step {
            Step::Edit(command) => {
                let terminal = match command {
                    BookCommand::Stake { target, amount } => self.table.place(target, amount),
                    BookCommand::Undo => self.table.undo(),
                    BookCommand::Clear => {
                        self.table.clear();
                        Ok(())
                    }
                    BookCommand::Double => self.table.double(),
                    BookCommand::Rebet => self.table.rebet(),
                    other => unreachable!("not a terminal table edit: {other:?}"),
                };
                let model = self.model.apply(command);
                (
                    terminal.err().map(|e| terminal_rule(&e)),
                    model.err().map(Refusal::rule),
                )
            }
            Step::Spin => {
                if self.table.stakes.is_empty() {
                    let committed = self.model.commit().err().map(Refusal::rule);
                    return (Some("empty_book"), committed);
                }
                let round = self.table.demonstration_round();
                let gross = self.table.gross(&round);
                let terminal = self.table.settle(round.clone());
                assert!(terminal.is_ok(), "{terminal:?}");
                let committed = self.model.commit();
                assert!(committed.is_ok(), "{committed:?}");
                assert_eq!(self.model.settle(&round), Ok(gross));
                (None, None)
            }
        }
    }

    fn agree(&self, context: &str) {
        assert_eq!(&self.table.stakes, self.model.book(), "book: {context}");
        assert_eq!(self.table.active(), self.model.active(), "total: {context}");
        assert_eq!(
            self.table.balance,
            self.model.balance(),
            "balance: {context}"
        );
    }
}

fn random_step(rng: &mut StdRng, side: &Side) -> Step {
    let roster = Bet::roster();
    let target = |rng: &mut StdRng| {
        // Mostly on the book's own targets, so limits and doubles are reached.
        let held: Vec<Bet> = side.model.book().keys().copied().collect();
        match rng.random_range(0..10) {
            0 => OFF_ROSTER[rng.random_range(0..OFF_ROSTER.len())],
            1..=4 if !held.is_empty() => held[rng.random_range(0..held.len())],
            _ => roster[rng.random_range(0..roster.len())],
        }
    };
    match rng.random_range(0..20) {
        0..=9 => Step::Edit(BookCommand::Stake {
            target: target(rng),
            amount: AMOUNTS[rng.random_range(0..AMOUNTS.len())],
        }),
        10..=11 => Step::Edit(BookCommand::Stake {
            target: target(rng),
            amount: CHIPS[rng.random_range(0..CHIPS.len())],
        }),
        12..=13 => Step::Edit(BookCommand::Undo),
        14 => Step::Edit(BookCommand::Clear),
        15..=16 => Step::Edit(BookCommand::Double),
        17..=18 => Step::Edit(BookCommand::Rebet),
        _ => Step::Spin,
    }
}

#[test]
fn ten_thousand_random_edit_sequences_agree_after_every_step() {
    let mut rng = StdRng::seed_from_u64(0x5707_6c55);
    let mut refused: BTreeMap<&str, usize> = BTreeMap::new();
    let mut steps = 0;
    for sequence in 0..10_000_u64 {
        let spendable = SPENDABLE[rng.random_range(0..SPENDABLE.len())];
        let mut side = Side::new(sequence, spendable);
        for index in 0..rng.random_range(1..=64) {
            let step = random_step(&mut rng, &side);
            let (terminal, model) = side.step(step);
            let context = format!("sequence {sequence}, step {index}: {step:?}");
            assert_eq!(terminal, model, "refusal: {context}");
            side.agree(&context);
            if let Some(rule) = model {
                *refused.entry(rule).or_default() += 1;
            }
            steps += 1;
        }
    }
    // The sequences reach every rule the terminal table has but the table maximum, which
    // needs nearly every target at its limit (the long sequences below reach it).
    for rule in [
        "unknown_target",
        "stake_step",
        "insufficient_balance",
        "target_limit",
        "double_capacity",
        "nothing_to_undo",
        "empty_book",
        "book_not_empty",
        "no_affordable_previous_book",
    ] {
        assert!(
            refused.get(rule).copied().unwrap_or(0) > 0,
            "{rule} never reached: {refused:?}"
        );
    }
    assert!(steps > 300_000, "{steps} steps");
}

/// Applies `step` to both, checks they agree, and returns the shared refusal rule.
fn agreed(side: &mut Side, step: Step, context: &str) -> Option<&'static str> {
    let (terminal, model) = side.step(step);
    assert_eq!(terminal, model, "refusal: {context}: {step:?}");
    side.agree(context);
    model
}

#[test]
fn every_target_at_its_limit_runs_into_the_table_maximum() {
    let mut side = Side::new(9, 40_000_000);
    let mut rules = Vec::new();
    // A chip larger than any room on every target, twice: the first fills it to its limit,
    // the second is refused at the limit, until the table maximum binds.
    for round in 0..2 {
        for target in Bet::roster() {
            let step = Step::Edit(BookCommand::Stake {
                target,
                amount: 12_500_010,
            });
            rules.extend(agreed(&mut side, step, &format!("fill {round} {target:?}")));
        }
    }
    assert!(rules.contains(&"table_limit"), "{rules:?}");
    assert!(rules.contains(&"target_limit"), "{rules:?}");
    assert!(side.model.active() <= 12_500_000);
    // A double at the cap: every held target is at its limit, so it costs nothing, is one
    // more undo step on both, and the model names every target as capped.
    let held: Vec<Bet> = side.model.book().keys().copied().collect();
    let mut model = side.model.clone();
    assert_eq!(model.apply(BookCommand::Double).map(|a| a.capped), Ok(held));
    let double = agreed(
        &mut side,
        Step::Edit(BookCommand::Double),
        "double at the cap",
    );
    assert_eq!(double, None);
    // Undo walks back 128 edits and then has nothing left, though more were made.
    for undo in 0..UNDO_DEPTH {
        let refused = agreed(
            &mut side,
            Step::Edit(BookCommand::Undo),
            &format!("undo {undo}"),
        );
        assert_eq!(refused, None, "undo {undo}");
    }
    let past = agreed(
        &mut side,
        Step::Edit(BookCommand::Undo),
        "undo past the depth",
    );
    assert_eq!(past, Some("nothing_to_undo"));
    assert!(!side.model.book().is_empty(), "the oldest edits stay");
}

#[test]
fn a_book_doubled_at_its_limits_names_the_capped_targets() {
    let mut side = Side::new(3, INITIAL_BALANCE);
    for (target, amount) in [(Bet::Straight(7), 6_000), (Bet::Red, 1_000)] {
        agreed(
            &mut side,
            Step::Edit(BookCommand::Stake { target, amount }),
            "place",
        );
    }
    // The model's own reply, after the terminal's double has been compared.
    let mut model = side.model.clone();
    let applied = model.apply(BookCommand::Double);
    assert_eq!(
        agreed(&mut side, Step::Edit(BookCommand::Double), "double"),
        None
    );
    assert_eq!(applied.map(|a| a.capped), Ok(vec![Bet::Straight(7)]));
    assert_eq!(side.model.book().get(&Bet::Straight(7)), Some(&10_000));
    assert_eq!(side.model.book().get(&Bet::Red), Some(&2_000));
}

#[test]
fn rebets_after_spins_until_the_previous_book_is_unaffordable() {
    let mut side = Side::new(11, 3_000);
    let zero = Step::Edit(BookCommand::Stake {
        target: Bet::Straight(0),
        amount: 1_000,
    });
    assert_eq!(agreed(&mut side, zero, "place"), None);
    let mut rules = Vec::new();
    for spin in 0..50 {
        assert_eq!(agreed(&mut side, Step::Spin, &format!("spin {spin}")), None);
        // Settlement forgot undo on both.
        assert_eq!(side.model.undo_depth(), 0);
        let rebet = agreed(
            &mut side,
            Step::Edit(BookCommand::Rebet),
            &format!("rebet {spin}"),
        );
        rules.extend(rebet);
        if rebet.is_some() {
            break;
        }
        let again = agreed(
            &mut side,
            Step::Edit(BookCommand::Rebet),
            "rebet onto a book",
        );
        assert_eq!(again, Some("book_not_empty"));
    }
    assert_eq!(rules, vec!["no_affordable_previous_book"]);
}

/// Each refusal rule once, from a book that reaches it, with this table's wording.
#[test]
fn each_refusal_names_its_rule_in_this_tables_words() {
    let straight = Bet::Straight(17);
    let refused = |model: &mut BookModel, command| match model.apply(command) {
        Err(refusal) => (refusal.rule(), refusal.to_string()),
        Ok(applied) => unreachable!("{command:?} was applied: {applied:?}"),
    };
    let words = |rule: &'static str, reason: &str| (rule, reason.to_string());
    let stake = |target, amount| BookCommand::Stake { target, amount };

    let mut model = BookModel::new(INITIAL_BALANCE);
    assert_eq!(
        refused(&mut model, stake(Bet::Straight(37), 100)),
        words("unknown_target", "Target is outside this European topology")
    );
    assert_eq!(
        refused(&mut model, stake(straight, 15)),
        words("stake_step", "Below the table's stake step")
    );
    assert_eq!(
        refused(&mut model, stake(Bet::Red, 200_000)),
        words("insufficient_balance", "Insufficient balance")
    );
    assert_eq!(
        refused(&mut model, BookCommand::Undo),
        words("nothing_to_undo", "No edit to undo")
    );
    assert_eq!(
        refused(&mut model, BookCommand::Double),
        words("empty_book", "Place a bet first")
    );
    assert_eq!(
        refused(&mut model, BookCommand::Rebet),
        words("no_affordable_previous_book", "No affordable previous book")
    );
    assert_eq!(
        refused(&mut model, BookCommand::Remove { target: straight }),
        words("nothing_on_target", "No chips on that target")
    );
    assert_eq!(
        refused(&mut model, BookCommand::SelectChip { value: 20 }),
        words("chip_unavailable", "That chip is not offered at this table")
    );
    assert!(model.apply(stake(straight, 10_000)).is_ok());
    assert_eq!(
        refused(&mut model, stake(straight, 10)),
        words("target_limit", "Per-target limit reached")
    );
    assert_eq!(
        refused(&mut model, BookCommand::Rebet),
        words("book_not_empty", "Clear the current book before rebetting")
    );
    assert!(model.apply(stake(Bet::Red, 90_000)).is_ok());
    assert_eq!(
        refused(&mut model, BookCommand::Double),
        words(
            "double_capacity",
            "Insufficient balance/table capacity to double all bets"
        )
    );
    assert_eq!(
        refused(&mut model, BookCommand::SelectChip { value: 50_000 }),
        words("chip_unaffordable", "That chip is above the balance")
    );

    let mut rich = BookModel::new(40_000_000);
    for target in Bet::roster() {
        // Refused once the table maximum binds; the book keeps what fitted.
        let _ = rich.apply(stake(target, target.limit()));
    }
    let empty = Bet::roster()
        .into_iter()
        .find(|target| !rich.book().contains_key(target));
    let Some(empty) = empty else {
        unreachable!("the table maximum is below the roster's summed limits")
    };
    assert_eq!(
        refused(&mut rich, stake(empty, empty.limit())),
        words("table_limit", "Table limit reached")
    );

    assert_eq!(model.commit().map(|book| book.len()), Ok(2));
    assert_eq!(
        refused(&mut model, BookCommand::Clear),
        words("bets_closed", "Bets are closed")
    );
    let mut open = BookModel::new(INITIAL_BALANCE);
    let not_committed = open.settle(&Table::new(1).demonstration_round());
    assert_eq!(
        not_committed.map_err(|r| (r.rule(), r.to_string())),
        Err(words("not_committed", "No committed book to settle"))
    );
}

#[test]
fn the_limits_a_refusal_ran_into_travel_as_values() {
    let mut model = BookModel::new(INITIAL_BALANCE);
    let step = model.apply(BookCommand::Stake {
        target: Bet::Red,
        amount: 5,
    });
    assert_eq!(step.map_err(Refusal::live_limit), Err(Some(10)));
    let _ = model.apply(BookCommand::Stake {
        target: Bet::Split([0, 1]),
        amount: 50_000,
    });
    let limit = model.apply(BookCommand::Stake {
        target: Bet::Split([0, 1]),
        amount: 10,
    });
    assert_eq!(limit.map_err(Refusal::live_limit), Err(Some(50_000)));
}

#[test]
fn chips_place_and_remove_in_the_selected_value() {
    let mut model = BookModel::new(INITIAL_BALANCE);
    assert_eq!(model.chip(), 10);
    assert!(model
        .apply(BookCommand::SelectChip { value: 2_500 })
        .is_ok());
    let placed = model.apply(BookCommand::Place {
        target: Bet::Straight(32),
        chips: 5,
    });
    // Five chips of 25.00 on a 100.00 straight: four fit, the fifth is clamped to nothing
    // and refused at the limit, so the whole edit is refused.
    assert_eq!(placed.map_err(Refusal::rule), Err("target_limit"));
    let placed = model.apply(BookCommand::Place {
        target: Bet::Straight(32),
        chips: 4,
    });
    assert_eq!(placed.map(|a| a.capped), Ok(vec![]));
    assert_eq!(model.book().get(&Bet::Straight(32)), Some(&10_000));
    assert_eq!(model.undo_depth(), 1, "several chips are one edit");
    assert!(model.apply(BookCommand::SelectChip { value: 100 }).is_ok());
    assert!(model
        .apply(BookCommand::Remove {
            target: Bet::Straight(32)
        })
        .is_ok());
    assert_eq!(model.book().get(&Bet::Straight(32)), Some(&9_900));
    assert!(model
        .apply(BookCommand::SelectChip { value: 50_000 })
        .is_ok());
    assert!(model
        .apply(BookCommand::Remove {
            target: Bet::Straight(32)
        })
        .is_ok());
    assert!(model.book().is_empty(), "what is left comes off");
    let zero = model.apply(BookCommand::Place {
        target: Bet::Red,
        chips: 0,
    });
    assert_eq!(zero.map_err(Refusal::rule), Err("stake_step"));
}

#[test]
fn the_spendable_amount_is_observed_not_held() {
    let mut model = BookModel::new(1_000);
    assert!(model
        .apply(BookCommand::Stake {
            target: Bet::Odd,
            amount: 1_000
        })
        .is_ok());
    assert_eq!(model.balance(), 0);
    // A deposit lands: undo restores the book, never a stale balance.
    model.observe_spendable(5_000);
    assert_eq!(model.balance(), 4_000);
    assert!(model.apply(BookCommand::Undo).is_ok());
    assert_eq!(model.balance(), 5_000);
    // A released commit reopens bets with the book in place.
    assert!(model.apply(BookCommand::Rebet).is_err());
    assert!(model
        .apply(BookCommand::Stake {
            target: Bet::ZeroFour,
            amount: 500
        })
        .is_ok());
    assert!(model.commit().is_ok());
    model.release();
    assert_eq!(model.book().get(&Bet::ZeroFour), Some(&500));
    assert!(model.apply(BookCommand::Clear).is_ok());
    assert!(
        model.apply(BookCommand::Undo).is_ok(),
        "clear is one undo step"
    );
    assert_eq!(model.book().get(&Bet::ZeroFour), Some(&500));
}

/// The model is UI-free and transport-free (codebase-design review): it reads the rule
/// crate and the standard library, never the server's session, protocol or transports.
#[test]
fn the_book_model_depends_on_no_server_type() {
    let source = include_str!("../src/games/xxxtreme_lightning_roulette/book.rs");
    let uses: Vec<&str> = source
        .lines()
        .filter(|line| line.contains("crate::") || line.contains("super::"))
        .collect();
    assert!(uses.is_empty(), "{uses:?}");
    for line in source.lines().filter(|line| line.starts_with("use ")) {
        assert!(
            line.starts_with("use craps_terminal::xxxtreme_lightning_roulette::rules")
                || line.starts_with("use std::"),
            "{line}"
        );
    }
}

/// A preview gives the book the edit would leave, or the refusal it would get, and changes
/// nothing: not the book, not the balance, not the undo history.
#[test]
fn a_preview_matches_the_edit_and_leaves_the_model_untouched() {
    let mut rng = StdRng::seed_from_u64(0x0b74_f7a1);
    let mut model = BookModel::new(20_000);
    for step in 0..2_000 {
        let target = Bet::Straight(rng.random_range(0..=36));
        let command = match rng.random_range(0..6) {
            0..=2 => BookCommand::Stake {
                target,
                amount: CHIPS[rng.random_range(0..CHIPS.len())],
            },
            3 => BookCommand::Remove { target },
            4 => BookCommand::Double,
            _ => BookCommand::Clear,
        };
        let (book, depth) = (model.book().clone(), model.undo_depth());
        let preview = model.preview(command);
        assert_eq!(model.book(), &book, "step {step}");
        assert_eq!(model.undo_depth(), depth, "step {step}");
        let applied = model.apply(command).map(|_| model.book().clone());
        assert_eq!(preview, applied, "step {step}: {command:?}");
    }
}

/// A malformed round (Codex review of fee2d87d): the terminal table refuses it before
/// touching its book, so the model refuses it too and its book, previous book, balance,
/// undo history and phase stay as they were.
#[test]
fn a_malformed_round_is_refused_like_the_terminal_table_and_changes_nothing() {
    use craps_terminal::xxxtreme_lightning_roulette::rules::{Chain, Lightning, Round};
    use edge_table_server::games::xxxtreme_lightning_roulette::book::Phase;
    let seventeen = Bet::Straight(17);
    let malformed = [
        // A multiplier below the 50x floor.
        Round {
            number: 17,
            lightning: vec![Lightning {
                number: 17,
                multiplier: 1,
            }],
            chains: vec![],
            doubles: vec![],
        },
        // Off the European wheel.
        Round {
            number: 37,
            lightning: vec![],
            chains: vec![],
            doubles: vec![],
        },
        // A chain whose endpoints were never disclosed.
        Round {
            number: 4,
            lightning: vec![],
            chains: vec![Chain { from: 4, to: 9 }],
            doubles: vec![],
        },
    ];
    for round in malformed {
        let mut table = Table::new(1);
        let mut model = BookModel::new(INITIAL_BALANCE);
        // A settled book first, so the previous book is not empty.
        assert!(table.place(Bet::Red, 100).is_ok());
        assert!(model
            .apply(BookCommand::Stake {
                target: Bet::Red,
                amount: 100
            })
            .is_ok());
        let first = table.demonstration_round();
        assert!(table.settle(first.clone()).is_ok());
        assert!(model.commit().is_ok());
        assert!(model.settle(&first).is_ok());
        assert!(table.place(seventeen, 100).is_ok());
        assert!(model
            .apply(BookCommand::Stake {
                target: seventeen,
                amount: 100
            })
            .is_ok());
        assert!(model.commit().is_ok());
        let book = model.book().clone();
        let previous = model.previous().clone();
        let balance = model.balance();
        let undo = model.undo_depth();

        let terminal = table.settle(round.clone());
        assert!(terminal.is_err(), "terminal settled {round:?}");
        assert_eq!(
            model.settle(&round).map_err(Refusal::rule),
            Err("invalid_round"),
            "{round:?}"
        );
        assert_eq!(model.book(), &book, "book: {round:?}");
        assert_eq!(&table.stakes, model.book(), "parity book: {round:?}");
        assert_eq!(model.previous(), &previous, "previous: {round:?}");
        assert_eq!(model.balance(), balance, "balance: {round:?}");
        assert_eq!(table.balance, model.balance(), "parity balance: {round:?}");
        assert_eq!(model.undo_depth(), undo, "undo: {round:?}");
        assert_eq!(model.phase(), Phase::Committed, "phase: {round:?}");
    }
}
