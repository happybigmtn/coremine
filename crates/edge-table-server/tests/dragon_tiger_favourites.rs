//! DT-18: Meridian Dragon Tiger's books as favourites: what a book says about itself
//! (`describe_book`: each spot's stake and limit, the total, the fewest chips) and the round
//! trip through the shared favourites store into DT-01's `place_favourite`, one edit, all or
//! nothing. Amounts are cents of the local unit; the limits are the table's published ones
//! (Dragon and Tiger 5,000.00, Tie 1,000.00, Suited Tie 500.00, steps of 0.50).
use craps_terminal::baccarat::rules::Card;
use craps_terminal::dragon_tiger::rules::{Round, Table};
use edge_table_server::favourites::Favourites;
use edge_table_server::game::GameCommand;
use edge_table_server::games::dragon_tiger::book::{book_summary, describe_book, BookModel};
use edge_table_server::protocol::{PublicBook, Refusal};
use serde_json::json;

const GAME: &str = "dragon-tiger";

fn book(entries: &[(&str, i64)]) -> PublicBook {
    entries.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()
}

fn ok(model: &mut BookModel, command: &GameCommand) {
    if let Err(refusal) = model.command(command) {
        unreachable!("{command:?} refused: {refusal:?}");
    }
}

fn place(target: &str, chips: u32) -> GameCommand {
    GameCommand::Place {
        target: target.into(),
        chips,
    }
}

fn favourite(book: &PublicBook) -> GameCommand {
    GameCommand::PlaceFavourite { book: book.clone() }
}

/// `command` is refused whole: the book, the balance and the undo depth are as they were.
fn refused(model: &mut BookModel, command: &GameCommand) -> Refusal {
    let (before, balance, depth) = (model.book(), model.balance(), model.undo_depth());
    let refusal = match model.command(command) {
        Ok(edit) => unreachable!("{command:?} accepted: {edit:?}"),
        Err(refusal) => Refusal::from(refusal),
    };
    assert_eq!(model.book(), before, "the book moved");
    assert_eq!(model.balance(), balance, "the balance moved");
    assert_eq!(model.undo_depth(), depth, "an undo step was taken");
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
fn an_empty_book_has_no_spots_no_total_and_no_chips() {
    let summary = book_summary(&PublicBook::new()).unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        serde_json::to_value(&summary).unwrap_or_default(),
        json!({"spots": [], "total": 0, "table_limit": 1_150_000})
    );
    let facts = describe_book(&PublicBook::new()).unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.chips, 0);
    assert!(facts.numbers.is_empty());
}

#[test]
fn a_full_book_lists_every_spot_in_table_order_with_its_stake_and_limit() {
    let full = book(&[
        ("suited_tie", 50),
        ("tie", 150),
        ("tiger", 2_500),
        ("dragon", 750),
    ]);
    let summary = book_summary(&full).unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        serde_json::to_value(&summary).unwrap_or_default(),
        json!({
            "spots": [
                {"target": "dragon", "name": "Dragon", "stake": 750, "limit": 500_000},
                {"target": "tiger", "name": "Tiger", "stake": 2_500, "limit": 500_000},
                {"target": "tie", "name": "Tie", "stake": 150, "limit": 100_000},
                {"target": "suited_tie", "name": "Suited Tie", "stake": 50, "limit": 50_000},
            ],
            "total": 3_450,
            "table_limit": 1_150_000,
        })
    );
    // 7.50 = 5 + 2 + 0.50; 25.00 = one 25; 1.50 = 1 + 0.50; 0.50: seven chips.
    let facts = describe_book(&full).unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.chips, 7);
}

#[test]
fn a_book_at_the_limits_is_described_and_one_step_over_is_refused_by_its_limit() {
    let at = book(&[
        ("dragon", 500_000),
        ("tiger", 500_000),
        ("tie", 100_000),
        ("suited_tie", 50_000),
    ]);
    let summary = book_summary(&at).unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(summary.total, summary.table_limit);
    // Ten 500s, ten 500s, two 500s, one 500.
    let facts = describe_book(&at).unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.chips, 23);

    let over = book(&[("dragon", 500_000), ("tie", 100_050)]);
    let refusal = describe_book(&over)
        .err()
        .unwrap_or_else(|| unreachable!("over"));
    assert_eq!(refusal.rule, "target_limit");
    assert_eq!(refusal.live_limit, Some(100_000));
    assert_eq!(refusal.reason, "Tie limit 1,000.00");

    let step = describe_book(&book(&[("tiger", 75)])).err();
    assert_eq!(step.map(|r| r.rule), Some("stake_step".into()));
    let unknown = describe_book(&book(&[("banker", 100)])).err();
    assert_eq!(unknown.map(|r| r.rule), Some("unknown_target".into()));
}

#[test]
fn a_book_saves_lists_and_places_again_as_one_edit() {
    let mut model = BookModel::new(Table::new(11), 100_000);
    ok(&mut model, &place("dragon", 2));
    ok(&mut model, &place("tie", 1));
    let felt = model.book();
    let mut store = Favourites::default();
    let facts = describe_book(&felt).unwrap_or_else(|r| unreachable!("{r:?}"));
    store
        .save(Some("Dragon and a tie"), GAME, felt.clone(), facts)
        .unwrap_or_else(|r| unreachable!("{r:?}"));

    let listed = store.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "f1");
    assert_eq!(listed[0].game, GAME);
    assert_eq!(listed[0].amount, 300);
    assert_eq!(listed[0].chips, 2, "one 2.00 and one 1.00");
    assert_eq!(listed[0].book, book(&[("dragon", 200), ("tie", 100)]));

    settle(&mut model);
    assert!(model.book().is_empty());
    let saved = store.get("f1").unwrap_or_else(|r| unreachable!("{r:?}"));
    ok(&mut model, &favourite(&saved.book));
    assert_eq!(model.book(), felt);
    assert_eq!(model.undo_depth(), 1, "the whole favourite is one edit");
    ok(&mut model, &GameCommand::Undo);
    assert!(model.book().is_empty(), "one undo takes it all back");
    assert_eq!(
        model.previous_book(),
        felt,
        "rebet still restores the hand last settled"
    );
}

#[test]
fn a_favourite_over_the_balance_is_refused_whole() {
    let mut model = BookModel::new(Table::new(11), 1_000);
    ok(&mut model, &place("tiger", 1));
    let refusal = refused(
        &mut model,
        &favourite(&book(&[("dragon", 500), ("tie", 500)])),
    );
    assert_eq!(refusal.rule, "insufficient_balance");
    assert_eq!(refusal.reason, "Balance 9.00 cannot cover this favourite");
}

#[test]
fn a_favourite_over_a_limit_is_refused_whole() {
    let mut model = BookModel::new(Table::new(11), 2_000_000);
    ok(&mut model, &GameCommand::SelectChip { value: 50_000 });
    ok(&mut model, &place("dragon", 10));
    let refusal = refused(
        &mut model,
        &favourite(&book(&[("tiger", 100), ("dragon", 50)])),
    );
    assert_eq!(refusal.rule, "target_limit");
    assert_eq!(refusal.live_limit, Some(500_000));
    assert_eq!(model.book(), book(&[("dragon", 500_000)]));
}

/// DT-04: the favourites drawer lists a favourite's `numbers` beside its chips; at this table
/// they are the targets it backs, by name in the felt's order (Dragon, Tie, Suited Tie, Tiger).
#[test]
fn a_favourite_names_the_targets_it_backs_in_the_felts_order() {
    let facts = describe_book(&book(&[
        ("tiger", 100),
        ("suited_tie", 50),
        ("dragon", 200),
    ]))
    .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.numbers, ["Dragon", "Suited Tie", "Tiger"]);
}
