//! Touchstone's book model at the module (GW-01): every command of the shared
//! grammar over the boosted crate's `Table`, the balance rule and every refusal code.
//! Expected values are worked from the table's printed rules (stake plus a fifth as fee;
//! limits 2,000 / 2,000 / 250 / 500 / 500; the late-shoe Pair cap a fifth of the main book),
//! not from the module's code.
use edge_table_server::{
    game::{Edit, GameCommand},
    games::golden_wealth_baccarat::{boosted::book::Book, profile::PROFILE},
    protocol::{EventBody, PublicBook, Refusal},
};

/// 1.00 in the ledger's atomic units.
const ONE: i64 = 100;

fn book(spendable: i64) -> Book {
    Book::new(7, PROFILE.rules, spendable)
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

fn remove(target: &str) -> GameCommand {
    GameCommand::Remove {
        target: target.into(),
    }
}

fn ok(book: &mut Book, command: &GameCommand) -> Edit {
    book.command(command)
        .unwrap_or_else(|refusal| unreachable!("{command:?} refused: {refusal:?}"))
}

fn refused(book: &mut Book, command: &GameCommand) -> Refusal {
    let before = (book.public_book(), book.balance(), book.total_bet());
    let refusal = match book.command(command) {
        Ok(edit) => unreachable!("{command:?} accepted: {edit:?}"),
        Err(refusal) => refusal,
    };
    assert_eq!(
        before,
        (book.public_book(), book.balance(), book.total_bet()),
        "{command:?} was refused yet changed the book"
    );
    refusal
}

/// The edit's `game_state` beside its `book_changed` (GW-04c): the book's stake and its fee, a
/// fifth of the stake, for the fee line.
fn fee_line(book: &Book, stake: i64, fee: i64) -> EventBody {
    EventBody::GameState {
        state: serde_json::json!({
            "charged": [],
            "late_shoe": book.late_shoe(),
            "book": {"stake": stake, "fee": fee},
        }),
        reveal_at: None,
    }
}

fn stakes(pairs: &[(&str, i64)]) -> PublicBook {
    pairs.iter().map(|(id, s)| ((*id).to_owned(), *s)).collect()
}

#[test]
fn a_one_chip_moves_total_bet_by_one_and_balance_by_one_twenty() {
    let mut book = book(100 * ONE);
    let edit = ok(&mut book, &place("player", 1));
    assert_eq!(book.total_bet(), ONE);
    assert_eq!(book.balance(), 100 * ONE - 120);
    assert_eq!(
        edit.events,
        vec![
            EventBody::BookChanged {
                command: "place".into(),
                book: stakes(&[("player", ONE)]),
                total_bet: ONE,
                balance: 100 * ONE - 120,
                locked: std::collections::BTreeSet::new(),
                reveal_at: None,
            },
            fee_line(&book, ONE, 20),
        ]
    );
}

fn rule(book: &mut Book, command: &GameCommand) -> (String, Option<i64>) {
    let refusal = refused(book, command);
    (refusal.rule, refusal.live_limit)
}

fn code(rule: &str, live_limit: Option<i64>) -> (String, Option<i64>) {
    (rule.to_owned(), live_limit)
}

#[test]
fn every_chip_of_the_rail_selects_and_any_other_is_unavailable() {
    let mut book = book(100 * ONE);
    for value in [1, 2, 5, 25, 100, 500, 1_000] {
        let edit = ok(&mut book, &chip(value * ONE));
        assert_eq!(
            edit.events,
            vec![EventBody::ChipSelected { chip: value * ONE }]
        );
        assert_eq!(book.chip(), value * ONE);
    }
    assert_eq!(rule(&mut book, &chip(10 * ONE)).0, "chip_unavailable");
    assert_eq!(book.chip(), 1_000 * ONE);
}

#[test]
fn place_takes_n_chips_and_refuses_the_step_the_limit_and_the_balance() {
    let mut book = book(10_000 * ONE);
    ok(&mut book, &chip(25 * ONE));
    ok(&mut book, &place("tie", 3));
    assert_eq!(book.public_book(), stakes(&[("tie", 75 * ONE)]));
    assert_eq!(book.balance(), 10_000 * ONE - 90 * ONE);
    assert_eq!(
        rule(&mut book, &place("tie", 0)),
        code("below_step", Some(ONE))
    );
    // 75 + 7 × 25 = 250 is the Tie's maximum; one more chip passes it.
    ok(&mut book, &place("tie", 7));
    assert_eq!(
        rule(&mut book, &place("tie", 1)),
        code("target_limit", Some(250 * ONE))
    );
    ok(&mut book, &chip(1_000 * ONE));
    ok(&mut book, &place("player", 2));
    assert_eq!(
        rule(&mut book, &place("player", 1)),
        code("target_limit", Some(2_000 * ONE))
    );
    assert_eq!(
        rule(&mut book, &place("banker_pair", 1)),
        code("target_limit", Some(500 * ONE))
    );

    // 1.19 cannot cover a 1.00 chip and its 0.20 fee: refused, never downgraded.
    let mut short = Book::new(7, PROFILE.rules, 119);
    assert_eq!(
        rule(&mut short, &place("banker", 1)),
        code("insufficient_balance", Some(119))
    );
    let mut exact = Book::new(7, PROFILE.rules, 120);
    ok(&mut exact, &place("banker", 1));
    assert_eq!(exact.balance(), 0);
}

#[test]
fn an_unknown_target_and_neighbours_are_refused() {
    let mut book = book(100 * ONE);
    assert_eq!(rule(&mut book, &place("dragon", 1)).0, "unknown_target");
    assert_eq!(rule(&mut book, &remove("dragon")).0, "unknown_target");
    assert_eq!(
        rule(
            &mut book,
            &GameCommand::PlaceNeighbours {
                centre: "17".into(),
                count: 2
            }
        )
        .0,
        "not_at_this_table"
    );
}

#[test]
fn remove_takes_one_chip_off_and_an_empty_target_is_refused_writing_nothing() {
    let mut book = book(100 * ONE);
    ok(&mut book, &chip(5 * ONE));
    ok(&mut book, &place("player", 2));
    ok(&mut book, &chip(2 * ONE));
    let edit = ok(&mut book, &remove("player"));
    assert_eq!(
        edit.events,
        vec![
            EventBody::BookChanged {
                command: "remove".into(),
                book: stakes(&[("player", 8 * ONE)]),
                total_bet: 8 * ONE,
                balance: 100 * ONE - 8 * ONE - 160,
                locked: std::collections::BTreeSet::new(),
                reveal_at: None,
            },
            fee_line(&book, 8 * ONE, 160),
        ]
    );
    assert_eq!(rule(&mut book, &remove("tie")).0, "nothing_on_target");
    // The removal was not an edit: undo goes back past it to the placement.
    ok(&mut book, &GameCommand::Undo);
    assert_eq!(book.public_book(), stakes(&[("player", 10 * ONE)]));
}

#[test]
fn undo_and_clear_step_back_and_refuse_when_there_is_nothing() {
    let mut book = book(100 * ONE);
    assert_eq!(rule(&mut book, &GameCommand::Undo).0, "nothing_to_undo");
    assert_eq!(rule(&mut book, &GameCommand::Clear).0, "empty_book");
    ok(&mut book, &place("player", 1));
    ok(&mut book, &place("tie", 1));
    let edit = ok(&mut book, &GameCommand::Clear);
    assert_eq!(
        edit.events,
        vec![
            EventBody::BookChanged {
                command: "clear".into(),
                book: PublicBook::new(),
                total_bet: 0,
                balance: 100 * ONE,
                locked: std::collections::BTreeSet::new(),
                reveal_at: None,
            },
            fee_line(&book, 0, 0),
        ]
    );
    ok(&mut book, &GameCommand::Undo);
    assert_eq!(book.public_book(), stakes(&[("player", ONE), ("tie", ONE)]));
    ok(&mut book, &GameCommand::Undo);
    ok(&mut book, &GameCommand::Undo);
    assert_eq!(book.public_book(), PublicBook::new());
    assert_eq!(book.balance(), 100 * ONE);
    assert_eq!(rule(&mut book, &GameCommand::Undo).0, "nothing_to_undo");
}

#[test]
fn place_deposit_undo_place_again_affords_from_the_new_spendable() {
    let mut book = book(120);
    ok(&mut book, &place("player", 1));
    assert_eq!(book.balance(), 0);
    assert_eq!(
        rule(&mut book, &place("player", 1)).0,
        "insufficient_balance"
    );
    book.observe_spendable(240);
    assert_eq!(book.balance(), 120);
    ok(&mut book, &GameCommand::Undo);
    assert_eq!(book.balance(), 240);
    // The crate's undo restored its stale 1.20; the module affords from 2.40.
    ok(&mut book, &place("player", 2));
    assert_eq!(book.total_bet(), 2 * ONE);
    assert_eq!(book.balance(), 0);
}

#[test]
fn double_is_all_or_nothing_and_names_the_first_target_in_bet_order() {
    let mut book = book(10_000 * ONE);
    assert_eq!(rule(&mut book, &GameCommand::Double).0, "empty_book");
    ok(&mut book, &chip(100 * ONE));
    ok(&mut book, &place("banker", 3));
    ok(&mut book, &place("tie", 2));
    ok(&mut book, &place("banker_pair", 3));
    // Tie 400 > 250 and Banker Pair 600 > 500; Banker 600 fits. The Tie comes first.
    assert_eq!(
        rule(&mut book, &GameCommand::Double),
        code("target_limit", Some(250 * ONE))
    );
    ok(&mut book, &GameCommand::Clear);
    ok(&mut book, &place("player", 2));
    let edit = ok(&mut book, &GameCommand::Double);
    assert_eq!(
        edit.events,
        vec![
            EventBody::BookChanged {
                command: "double".into(),
                book: stakes(&[("player", 400 * ONE)]),
                total_bet: 400 * ONE,
                balance: 10_000 * ONE - 480 * ONE,
                locked: std::collections::BTreeSet::new(),
                reveal_at: None,
            },
            fee_line(&book, 400 * ONE, 80 * ONE),
        ]
    );
    // Doubling 400 costs 480 more; 500 spendable leaves 20 after the first 480.
    book.observe_spendable(500 * ONE);
    assert_eq!(
        rule(&mut book, &GameCommand::Double),
        code("insufficient_balance", Some(20 * ONE))
    );
}

#[test]
fn rebet_restores_the_previous_book_onto_an_empty_one_only() {
    let mut book = book(10_000 * ONE);
    assert_eq!(rule(&mut book, &GameCommand::Rebet).0, "no_previous_book");
    ok(&mut book, &place("player", 1));
    ok(&mut book, &place("player_pair", 1));
    assert_eq!(rule(&mut book, &GameCommand::Rebet).0, "book_not_empty");
    book.settle_coup()
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(book.public_book(), PublicBook::new());
    let previous = stakes(&[("player", ONE), ("player_pair", ONE)]);
    assert_eq!(book.previous_book(), previous);
    let edit = ok(&mut book, &GameCommand::Rebet);
    assert_eq!(
        edit.events,
        vec![
            EventBody::BookChanged {
                command: "rebet".into(),
                book: previous,
                total_bet: 2 * ONE,
                balance: 10_000 * ONE - 240,
                locked: std::collections::BTreeSet::new(),
                reveal_at: None,
            },
            fee_line(&book, 2 * ONE, 40),
        ]
    );
    assert_eq!(rule(&mut book, &GameCommand::Rebet).0, "book_not_empty");
    // Too dear for the balance: refused whole.
    ok(&mut book, &GameCommand::Clear);
    book.observe_spendable(2 * ONE);
    assert_eq!(
        rule(&mut book, &GameCommand::Rebet),
        code("insufficient_balance", Some(2 * ONE))
    );
}

#[test]
fn a_favourite_is_one_undo_step_all_or_nothing_and_keeps_the_previous_book() {
    let favourite = |pairs: &[(&str, i64)]| GameCommand::PlaceFavourite {
        book: stakes(pairs),
    };
    let mut book = book(10_000 * ONE);
    ok(&mut book, &place("banker", 1));
    book.settle_coup()
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    let previous = book.previous_book();
    assert_eq!(previous, stakes(&[("banker", ONE)]));

    // Onto an empty book.
    let edit = ok(&mut book, &favourite(&[("player", 5 * ONE), ("tie", ONE)]));
    assert_eq!(
        edit.events,
        vec![
            EventBody::BookChanged {
                command: "place_favourite".into(),
                book: stakes(&[("player", 5 * ONE), ("tie", ONE)]),
                total_bet: 6 * ONE,
                balance: 10_000 * ONE - 720,
                locked: std::collections::BTreeSet::new(),
                reveal_at: None,
            },
            fee_line(&book, 6 * ONE, 120),
        ]
    );
    assert_eq!(book.previous_book(), previous);
    // Onto a non-empty book: added to it, and one undo takes it all off again.
    ok(
        &mut book,
        &favourite(&[("player", 5 * ONE), ("banker_pair", 2 * ONE)]),
    );
    assert_eq!(
        book.public_book(),
        stakes(&[("player", 10 * ONE), ("tie", ONE), ("banker_pair", 2 * ONE)])
    );
    ok(&mut book, &GameCommand::Undo);
    assert_eq!(
        book.public_book(),
        stakes(&[("player", 5 * ONE), ("tie", ONE)])
    );
    // All or nothing: the Tie would pass 250.
    assert_eq!(
        rule(
            &mut book,
            &favourite(&[("player", ONE), ("tie", 250 * ONE)])
        ),
        code("target_limit", Some(250 * ONE))
    );
    assert_eq!(book.previous_book(), previous);
    assert_eq!(rule(&mut book, &favourite(&[])).0, "empty_book");
    assert_eq!(rule(&mut book, &favourite(&[("tie", 50)])).0, "below_step");
    assert_eq!(
        rule(&mut book, &favourite(&[("odd", ONE)])).0,
        "unknown_target"
    );
    assert_eq!(book.previous_book(), previous);
}

#[test]
fn a_closed_book_refuses_every_edit() {
    let mut book = book(100 * ONE);
    ok(&mut book, &place("player", 1));
    let closed = book
        .close()
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(closed, stakes(&[("player", ONE)]));
    for command in [
        chip(5 * ONE),
        place("tie", 1),
        remove("player"),
        GameCommand::Undo,
        GameCommand::Clear,
        GameCommand::Double,
        GameCommand::Rebet,
    ] {
        assert_eq!(rule(&mut book, &command).0, "bets_closed", "{command:?}");
    }
    book.reopen();
    ok(&mut book, &place("tie", 1));
}

#[test]
fn favourites_are_described_in_the_fewest_chips() {
    let book = book(100 * ONE);
    // 30 = 25 + 5; 1,032 = 1,000 + 25 + 5 + 2; 1 = 1.
    let facts = book
        .describe_book(&stakes(&[
            ("player", 30 * ONE),
            ("banker", 1_032 * ONE),
            ("tie", ONE),
        ]))
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(facts.chips, 2 + 4 + 1);
    assert_eq!(facts.numbers, vec!["Player", "Banker", "Tie"]);
}

/// Whether the table takes Player 5.00 with Player Pair 2.00, over a fifth of the main book;
/// the book is left as it was.
fn takes_an_over_fifth_pair(book: &mut Book) -> bool {
    ok(book, &place("player", 5));
    let taken = book.command(&place("player_pair", 2)).is_ok();
    if taken {
        ok(book, &GameCommand::Undo);
    } else {
        assert_eq!(
            rule(book, &place("player_pair", 2)),
            code("pair_late_shoe", Some(ONE))
        );
    }
    ok(book, &GameCommand::Undo);
    taken
}

#[test]
fn late_shoe_flips_on_the_coup_the_crate_first_refuses_an_over_fifth_pair() {
    let mut book = book(10_000 * ONE);
    let mut coups = 0;
    while !book.late_shoe() {
        assert!(takes_an_over_fifth_pair(&mut book), "coup {coups}");
        book.settle_coup()
            .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        coups += 1;
        assert!(coups < 120, "an eight-deck shoe reaches its late part");
    }
    // An eight-deck shoe deals about five cards a coup; 312 cards need dozens of coups.
    assert!(coups > 40, "late after only {coups} coups");
    assert!(!takes_an_over_fifth_pair(&mut book));

    // Player 5.00 holds Player Pair 1.00 (a fifth); taking a chip off Player would break it.
    ok(&mut book, &place("player", 5));
    ok(&mut book, &place("player_pair", 1));
    assert_eq!(rule(&mut book, &remove("player")).0, "pair_dependent");
    ok(&mut book, &remove("player_pair"));
    ok(&mut book, &remove("player"));
    ok(&mut book, &GameCommand::Clear);

    // The tooltip's room names the cap: a fifth of Player 5.00.
    ok(&mut book, &place("player", 5));
    let facts = book
        .target("banker_pair")
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!((facts.room, facts.room_rule), (ONE, "pair_late_shoe"));
    ok(&mut book, &GameCommand::Clear);

    // A new shoe lifts the rule again.
    while book.late_shoe() {
        book.settle_coup()
            .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        coups += 1;
        assert!(coups < 200, "the shoe is replaced");
    }
    assert!(takes_an_over_fifth_pair(&mut book));
}

#[test]
fn target_facts_quote_the_base_ratio_the_limit_and_the_room() {
    let mut book = book(100 * ONE);
    ok(&mut book, &chip(5 * ONE));
    ok(&mut book, &place("tie", 2));
    let tie = book
        .target("tie")
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(
        (tie.name, tie.payout, tie.stake, tie.chip, tie.limit),
        ("Tie", 5, 10 * ONE, 5 * ONE, 250 * ONE)
    );
    // 88.00 left after 12.00: 73.00 with its 14.60 fee fits, 74.00 with 14.80 does not.
    assert_eq!(
        (tie.room, tie.room_rule),
        (73 * ONE, "insufficient_balance")
    );
    let payouts: Vec<u16> = ["player", "banker", "tie", "player_pair", "banker_pair"]
        .iter()
        .map(|id| book.target(id).map_or(0, |facts| facts.payout))
        .collect();
    assert_eq!(payouts, vec![1, 1, 5, 9, 9]);
    book.observe_spendable(10_000 * ONE);
    let tie = book
        .target("tie")
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!((tie.room, tie.room_rule), (240 * ONE, "target_limit"));
    assert_eq!(
        book.target("dragon").map_err(|refusal| refusal.rule),
        Err("unknown_target".to_owned())
    );
}

#[test]
fn a_favourite_over_a_targets_limit_is_refused_before_it_is_counted_in_chips() {
    let book = book(100 * ONE);
    // Tie takes at most 250.00; a stake far past it is refused by its limit, not counted
    // into chips (which would size the count by the stake).
    let refusal = book
        .describe_book(&stakes(&[("tie", 1_000_000_000 * ONE)]))
        .err()
        .unwrap_or_else(|| unreachable!("an over-limit favourite was described"));
    assert_eq!(refusal.rule, "target_limit");
    assert_eq!(refusal.live_limit, Some(250 * ONE));
}
