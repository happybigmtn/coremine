//! The American Roulette book model through its public commands: every edit either changes
//! the book or returns a refusal value and leaves it untouched. Amounts are cents of the
//! local unit; the table's chips are 10, 50, 100, 500, 2,500, 10,000 and 50,000.
use craps_terminal::american_roulette::rules::{Bet, Pocket};
use edge_table_server::american_roulette::book::{BookCommand, BookModel, Phase, Refusal};
use std::collections::BTreeMap;

const SEVENTEEN: Bet = Bet::Straight(Pocket::Number(17));

fn model() -> BookModel {
    BookModel::new(100_000)
}

fn apply(model: &mut BookModel, command: BookCommand) {
    model
        .apply(command)
        .unwrap_or_else(|refusal| unreachable!("{command:?} refused: {refusal}"));
}

fn place(target: Bet) -> BookCommand {
    BookCommand::Place { target, chips: 1 }
}

#[test]
fn a_fresh_model_has_an_open_empty_book_and_the_smallest_chip() {
    let model = model();
    assert!(model.book().is_empty());
    assert_eq!(model.balance(), 100_000);
    assert_eq!(model.chip(), 10);
    assert_eq!(model.phase(), Phase::Open);
}

#[test]
fn placing_puts_the_selected_chip_on_the_target_and_reserves_it_from_the_balance() {
    let mut model = model();
    apply(&mut model, BookCommand::SelectChip { value: 500 });
    apply(&mut model, place(Bet::Red));
    apply(
        &mut model,
        BookCommand::Place {
            target: Bet::Red,
            chips: 3,
        },
    );
    assert_eq!(model.book(), &BTreeMap::from([(Bet::Red, 2_000)]));
    assert_eq!(model.balance(), 98_000);
}

#[test]
fn a_chip_is_clamped_to_the_room_left_under_the_target_limit_then_refused() {
    let mut model = BookModel::new(1_000_000);
    apply(&mut model, BookCommand::SelectChip { value: 50_000 });
    apply(&mut model, place(SEVENTEEN));
    assert_eq!(model.book()[&SEVENTEEN], 50_000);
    let Err(refusal) = model.apply(place(SEVENTEEN)) else {
        unreachable!("a full target takes no chip")
    };
    assert_eq!(refusal, Refusal::TargetLimit { limit: 50_000 });
    assert_eq!(refusal.rule(), "target_limit");
    assert_eq!(refusal.live_limit(), Some(50_000));
    assert_eq!(model.book()[&SEVENTEEN], 50_000);
}

#[test]
fn a_placement_beyond_the_balance_is_refused_and_changes_nothing() {
    let mut model = BookModel::new(60);
    apply(&mut model, BookCommand::SelectChip { value: 50 });
    apply(&mut model, place(Bet::Odd));
    assert_eq!(
        model.apply(place(Bet::Odd)),
        Err(Refusal::InsufficientBalance)
    );
    assert_eq!(model.book(), &BTreeMap::from([(Bet::Odd, 50)]));
    assert_eq!(model.balance(), 10);
}

#[test]
fn a_chip_above_the_balance_or_off_the_rail_cannot_be_selected() {
    let mut model = BookModel::new(400);
    assert_eq!(
        model.apply(BookCommand::SelectChip { value: 500 }),
        Err(Refusal::ChipUnaffordable { value: 500 })
    );
    assert_eq!(
        model.apply(BookCommand::SelectChip { value: 20 }),
        Err(Refusal::ChipUnavailable { value: 20 })
    );
    assert_eq!(model.chip(), 10);
}

#[test]
fn a_multi_chip_placement_is_all_or_nothing_and_one_undo() {
    let mut model = BookModel::new(1_000);
    apply(&mut model, BookCommand::SelectChip { value: 500 });
    assert_eq!(
        model.apply(BookCommand::Place {
            target: Bet::Low,
            chips: 3
        }),
        Err(Refusal::InsufficientBalance)
    );
    assert!(model.book().is_empty());
    apply(
        &mut model,
        BookCommand::Place {
            target: Bet::Low,
            chips: 2,
        },
    );
    apply(&mut model, BookCommand::Undo);
    assert!(model.book().is_empty());
}

#[test]
fn neighbours_place_one_chip_on_each_wheel_neighbour_as_one_undo() {
    let mut model = model();
    apply(&mut model, BookCommand::SelectChip { value: 100 });
    apply(
        &mut model,
        BookCommand::PlaceNeighbours {
            centre: Pocket::DoubleZero,
            count: 2,
        },
    );
    // On the American wheel 00 sits between 1 and 27, with 13 and 10 beyond them.
    let expected: BTreeMap<_, _> = [13, 1, 27, 10]
        .map(|n| (Bet::Straight(Pocket::Number(n)), 100))
        .into_iter()
        .chain([(Bet::Straight(Pocket::DoubleZero), 100)])
        .collect();
    assert_eq!(model.book(), &expected);
    apply(&mut model, BookCommand::Undo);
    assert!(model.book().is_empty());
    assert_eq!(
        model.apply(BookCommand::PlaceNeighbours {
            centre: Pocket::Number(0),
            count: 10,
        }),
        Err(Refusal::NeighbourCount { count: 10 })
    );
}

#[test]
fn remove_takes_one_selected_chip_off_a_target_or_what_is_left() {
    let mut model = model();
    apply(&mut model, BookCommand::SelectChip { value: 50 });
    apply(
        &mut model,
        BookCommand::Place {
            target: Bet::Black,
            chips: 2,
        },
    );
    apply(&mut model, BookCommand::SelectChip { value: 10 });
    apply(&mut model, place(Bet::Black));
    apply(&mut model, BookCommand::SelectChip { value: 100 });
    apply(&mut model, BookCommand::Remove { target: Bet::Black });
    assert_eq!(model.book(), &BTreeMap::from([(Bet::Black, 10)]));
    apply(&mut model, BookCommand::Remove { target: Bet::Black });
    assert!(
        model.book().is_empty(),
        "the last 10 goes with the next 100 chip"
    );
    apply(&mut model, BookCommand::Undo);
    apply(&mut model, BookCommand::Undo);
    apply(&mut model, BookCommand::SelectChip { value: 50 });
    apply(&mut model, BookCommand::Remove { target: Bet::Black });
    assert_eq!(model.book(), &BTreeMap::from([(Bet::Black, 60)]));
    assert_eq!(
        model.apply(BookCommand::Remove { target: Bet::Red }),
        Err(Refusal::NothingOnTarget)
    );
}

#[test]
fn double_doubles_every_target_within_its_limit() {
    let mut model = BookModel::new(1_000_000);
    apply(&mut model, BookCommand::SelectChip { value: 50_000 });
    apply(&mut model, place(SEVENTEEN));
    apply(&mut model, BookCommand::SelectChip { value: 100 });
    apply(&mut model, place(Bet::Dozen(2)));
    apply(&mut model, BookCommand::Double);
    assert_eq!(
        model.book(),
        &BTreeMap::from([(SEVENTEEN, 50_000), (Bet::Dozen(2), 200)])
    );
    assert_eq!(
        BookModel::new(10).apply(BookCommand::Double),
        Err(Refusal::EmptyBook)
    );
}

#[test]
fn double_beyond_the_balance_is_refused() {
    let mut model = BookModel::new(150);
    apply(&mut model, BookCommand::SelectChip { value: 100 });
    apply(&mut model, place(Bet::Even));
    assert_eq!(
        model.apply(BookCommand::Double),
        Err(Refusal::DoubleCapacity)
    );
    assert_eq!(model.book(), &BTreeMap::from([(Bet::Even, 100)]));
}

#[test]
fn clear_returns_every_stake_and_undo_restores_it() {
    let mut model = model();
    apply(&mut model, place(Bet::Red));
    apply(&mut model, place(Bet::Column(3)));
    apply(&mut model, BookCommand::Clear);
    assert!(model.book().is_empty());
    assert_eq!(model.balance(), 100_000);
    apply(&mut model, BookCommand::Undo);
    assert_eq!(model.book().len(), 2);
    apply(&mut model, BookCommand::Undo);
    apply(&mut model, BookCommand::Undo);
    assert_eq!(model.apply(BookCommand::Undo), Err(Refusal::NothingToUndo));
}

#[test]
fn a_committed_book_is_closed_to_edits_until_it_settles() {
    let mut model = model();
    apply(&mut model, BookCommand::SelectChip { value: 100 });
    apply(&mut model, place(SEVENTEEN));
    apply(&mut model, place(Bet::Red));
    let committed = model.commit().unwrap_or_else(|r| unreachable!("{r}"));
    assert_eq!(committed.len(), 2);
    assert_eq!(model.phase(), Phase::Committed);
    assert_eq!(model.apply(place(Bet::Black)), Err(Refusal::BetsClosed));
    assert_eq!(model.commit(), Err(Refusal::BetsClosed));
    assert_eq!(
        BookModel::new(10).settle(Pocket::Number(1)),
        Err(Refusal::NotCommitted)
    );
    // 17 is black: the straight wins 36 × 100, Red loses.
    let returned = model
        .settle(Pocket::Number(17))
        .unwrap_or_else(|r| unreachable!("{r}"));
    assert_eq!(returned, 3_600);
    assert_eq!(model.phase(), Phase::Open);
    assert!(model.book().is_empty());
    assert_eq!(model.balance(), 100_000 - 200 + 3_600);
    assert_eq!(model.apply(BookCommand::Undo), Err(Refusal::NothingToUndo));
}

#[test]
fn rebet_restores_the_last_settled_book_only_onto_an_empty_book() {
    let mut model = model();
    assert_eq!(
        model.apply(BookCommand::Rebet),
        Err(Refusal::NoAffordablePreviousBook)
    );
    apply(&mut model, place(Bet::High));
    assert!(model.commit().is_ok());
    assert!(model.settle(Pocket::Number(0)).is_ok());
    apply(&mut model, place(Bet::Low));
    assert_eq!(model.apply(BookCommand::Rebet), Err(Refusal::BookNotEmpty));
    apply(&mut model, BookCommand::Clear);
    apply(&mut model, BookCommand::Rebet);
    assert_eq!(model.book(), &BTreeMap::from([(Bet::High, 10)]));
}

#[test]
fn a_refused_commit_returns_the_book_to_the_table() {
    let mut model = model();
    assert_eq!(model.commit(), Err(Refusal::EmptyBook));
    apply(&mut model, place(Bet::Red));
    assert!(model.commit().is_ok());
    model.release();
    assert_eq!(model.phase(), Phase::Open);
    assert_eq!(model.book(), &BTreeMap::from([(Bet::Red, 10)]));
    apply(&mut model, BookCommand::Undo);
    assert!(model.book().is_empty());
}

#[test]
fn the_balance_follows_the_spendable_amount_the_backend_reports() {
    let mut model = model();
    apply(&mut model, BookCommand::SelectChip { value: 500 });
    apply(&mut model, place(Bet::Red));
    model.observe_spendable(700);
    assert_eq!(model.balance(), 200);
    assert_eq!(
        model.apply(place(Bet::Red)),
        Err(Refusal::InsufficientBalance)
    );
}

/// The book model's refusals read the same in any unit: the amount a refusal carries is its
/// value (and the reply's `live_limit`), never part of its words.
#[test]
fn a_refusal_names_its_rule_without_writing_its_amount() {
    for (refusal, text) in [
        (
            Refusal::TargetLimit { limit: 50_000 },
            "Per-target limit reached",
        ),
        (
            Refusal::TableLimit { limit: 25_000_000 },
            "Table limit reached",
        ),
        (Refusal::BelowStep { quantum: 10 }, "Below the stake step"),
        (
            Refusal::ChipUnavailable { value: 20 },
            "That chip is not offered at this table",
        ),
        (
            Refusal::ChipUnaffordable { value: 500 },
            "That chip is above the balance",
        ),
    ] {
        assert_eq!(refusal.to_string(), text);
    }
}
