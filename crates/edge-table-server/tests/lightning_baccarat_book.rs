//! The book model of this table at the module (LB-01): every shared command over the
//! boosted rule crate's own `Table`, its refusal codes, the balance rule, favourites and the
//! late-shoe Pair rule. Amounts are cents of the local unit: a chip of 1.00 is 100, and every
//! stake carries a fee of a fifth of it (worked from the published rules: 1.00 + 0.20).
use craps_terminal::boosted_baccarat::rules::{Bet, Table};
use edge_table_server::games::lightning_baccarat::refusals::late_shoe;
use edge_table_server::{
    game::GameCommand,
    games::lightning_baccarat::{module::LightningBaccarat, GAME},
    protocol::{EventBody, PublicBook, Refusal},
};

const SEED: u64 = 7;

fn opened(spendable: i64) -> LightningBaccarat {
    let mut table = LightningBaccarat::new(SEED);
    table.open(spendable);
    table
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "commands read best built in place"
)]
fn ok(table: &mut LightningBaccarat, command: GameCommand) -> Vec<EventBody> {
    table
        .command(&command)
        .unwrap_or_else(|refusal| unreachable!("{command:?} refused: {refusal:?}"))
        .events
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "commands read best built in place"
)]
fn refused(table: &mut LightningBaccarat, command: GameCommand) -> Refusal {
    match table.command(&command) {
        Ok(edit) => unreachable!("{command:?} accepted: {edit:?}"),
        Err(refusal) => refusal,
    }
}

fn place(target: &str, chips: u32) -> GameCommand {
    GameCommand::Place {
        target: target.into(),
        chips,
    }
}

fn book(entries: &[(&str, i64)]) -> PublicBook {
    entries.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()
}

/// The last `book_changed` of `events`: (command, book, `total_bet`, balance).
fn changed(events: &[EventBody]) -> (String, PublicBook, i64, i64) {
    events
        .iter()
        .rev()
        .find_map(|event| match event {
            EventBody::BookChanged {
                command,
                book,
                total_bet,
                balance,
                ..
            } => Some((command.clone(), book.clone(), *total_bet, *balance)),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("no book_changed in {events:?}"))
}

#[test]
fn a_one_chip_moves_the_total_bet_by_its_stake_and_the_balance_by_stake_and_fee() {
    let mut table = opened(10_000);
    let events = ok(&mut table, place("player", 1));
    let (command, book_now, total_bet, balance) = changed(&events);
    assert_eq!(command, "place");
    assert_eq!(book_now, book(&[("player", 100)]));
    assert_eq!(total_bet, 100);
    assert_eq!(balance, 10_000 - 120);
}

fn chip(table: &mut LightningBaccarat, value: i64) {
    let events = ok(table, GameCommand::SelectChip { value });
    assert_eq!(events, vec![EventBody::ChipSelected { chip: value }]);
}

#[test]
fn every_one_of_the_seven_chips_selects_and_nothing_else_does() {
    let mut table = opened(1_000);
    for value in [100, 200, 500, 2_500, 10_000, 50_000, 100_000] {
        chip(&mut table, value);
    }
    let refusal = refused(&mut table, GameCommand::SelectChip { value: 1_000 });
    assert_eq!(refusal.rule, "chip_unavailable");
    assert_eq!(refusal.live_limit, Some(1_000));
}

#[test]
fn place_puts_n_chips_on_a_spot_as_one_edit_and_names_every_target() {
    let mut table = opened(100_000);
    chip(&mut table, 500);
    ok(&mut table, place("banker", 3));
    for target in ["player", "tie", "player_pair", "banker_pair"] {
        ok(&mut table, place(target, 1));
    }
    let (_, now, total_bet, balance) = changed(&ok(&mut table, place("banker", 1)));
    assert_eq!(
        now,
        book(&[
            ("banker", 2_000),
            ("player", 500),
            ("tie", 500),
            ("player_pair", 500),
            ("banker_pair", 500)
        ])
    );
    assert_eq!(total_bet, 4_000);
    assert_eq!(balance, 100_000 - 4_800);
    let refusal = refused(&mut table, place("straight-17", 1));
    assert_eq!(refusal.rule, "unknown_target");
    let refusal = refused(&mut table, place("player", 0));
    assert_eq!(refusal.rule, "below_step");
    assert_eq!(refusal.live_limit, Some(100));
}

#[test]
fn a_placement_over_a_spots_limit_is_refused_not_clipped() {
    // Tie's limit is 250.00; 249.00 on it, then a 5.00 chip.
    let mut table = opened(1_000_000);
    chip(&mut table, 100);
    ok(&mut table, place("tie", 249));
    chip(&mut table, 500);
    let refusal = refused(&mut table, place("tie", 1));
    assert_eq!(refusal.rule, "target_limit");
    assert_eq!(refusal.live_limit, Some(25_000));
    assert_eq!(table.public_book(), book(&[("tie", 24_900)]));
    // Player and Banker 2,000.00; each Pair 500.00.
    chip(&mut table, 100_000);
    ok(&mut table, place("player", 2));
    assert_eq!(
        refused(&mut table, place("player", 1)).live_limit,
        Some(200_000)
    );
    chip(&mut table, 50_000);
    ok(&mut table, place("banker_pair", 1));
    assert_eq!(
        refused(&mut table, place("banker_pair", 1)).live_limit,
        Some(50_000)
    );
}

#[test]
fn a_placement_the_balance_cannot_cover_with_its_fee_is_refused() {
    // 1.19 cannot pay for a 1.00 chip and its 0.20 fee; 1.20 can.
    let mut table = opened(119);
    let refusal = refused(&mut table, place("player", 1));
    assert_eq!(refusal.rule, "insufficient_balance");
    assert_eq!(refusal.live_limit, Some(119));
    assert!(table.public_book().is_empty());
    table.credited(120);
    let (_, _, _, balance) = changed(&ok(&mut table, place("player", 1)));
    assert_eq!(balance, 0);
}

#[test]
fn remove_takes_one_chip_or_what_is_left_and_refunds_its_fee() {
    let mut table = opened(10_000);
    chip(&mut table, 200);
    ok(&mut table, place("player", 2));
    chip(&mut table, 500);
    let (command, now, total_bet, balance) = changed(&ok(
        &mut table,
        GameCommand::Remove {
            target: "player".into(),
        },
    ));
    assert_eq!(command, "remove");
    assert!(now.is_empty());
    assert_eq!((total_bet, balance), (0, 10_000));
    let refusal = refused(
        &mut table,
        GameCommand::Remove {
            target: "player".into(),
        },
    );
    assert_eq!(refusal.rule, "nothing_on_target");
}

#[test]
fn undo_steps_back_one_edit_at_a_time_then_refuses() {
    let mut table = opened(10_000);
    ok(&mut table, place("player", 1));
    ok(&mut table, place("tie", 2));
    ok(&mut table, GameCommand::Clear);
    let (command, now, _, _) = changed(&ok(&mut table, GameCommand::Undo));
    assert_eq!(command, "undo");
    assert_eq!(now, book(&[("player", 100), ("tie", 200)]));
    ok(&mut table, GameCommand::Undo);
    let (_, now, total_bet, balance) = changed(&ok(&mut table, GameCommand::Undo));
    assert!(now.is_empty());
    assert_eq!((total_bet, balance), (0, 10_000));
    assert_eq!(
        refused(&mut table, GameCommand::Undo).rule,
        "nothing_to_undo"
    );
}

#[test]
fn clear_refunds_stakes_and_fees() {
    let mut table = opened(10_000);
    ok(&mut table, place("banker", 5));
    let (command, now, total_bet, balance) = changed(&ok(&mut table, GameCommand::Clear));
    assert_eq!(command, "clear");
    assert!(now.is_empty());
    assert_eq!((total_bet, balance), (0, 10_000));
}

#[test]
fn double_doubles_every_stake_as_one_edit() {
    let mut table = opened(10_000);
    assert_eq!(refused(&mut table, GameCommand::Double).rule, "empty_book");
    ok(&mut table, place("player", 2));
    ok(&mut table, place("player_pair", 1));
    let (command, now, total_bet, balance) = changed(&ok(&mut table, GameCommand::Double));
    assert_eq!(command, "double");
    assert_eq!(now, book(&[("player", 400), ("player_pair", 200)]));
    assert_eq!((total_bet, balance), (600, 10_000 - 720));
    ok(&mut table, GameCommand::Undo);
    assert_eq!(
        table.public_book(),
        book(&[("player", 200), ("player_pair", 100)])
    );
}

#[test]
fn double_past_a_limit_or_the_balance_is_refused_whole() {
    // Tie 150.00 doubled would be 300.00, over its 250.00; Player 1.00 could double.
    let mut table = opened(1_000_000);
    chip(&mut table, 2_500);
    ok(&mut table, place("tie", 6));
    chip(&mut table, 100);
    ok(&mut table, place("player", 1));
    let refusal = refused(&mut table, GameCommand::Double);
    assert_eq!(refusal.rule, "target_limit");
    assert_eq!(refusal.live_limit, Some(25_000));
    assert_eq!(
        table.public_book(),
        book(&[("player", 100), ("tie", 15_000)])
    );
    // 10.00 on Player costs 12.00 of 13.00; doubling it needs another 12.00.
    let mut table = opened(1_300);
    chip(&mut table, 500);
    ok(&mut table, place("player", 2));
    assert_eq!(
        refused(&mut table, GameCommand::Double).rule,
        "insufficient_balance"
    );
    assert_eq!(table.public_book(), book(&[("player", 1_000)]));
}

#[test]
fn rebet_needs_an_empty_book_and_a_previous_one() {
    let mut table = opened(10_000);
    assert_eq!(
        refused(&mut table, GameCommand::Rebet).rule,
        "no_previous_book"
    );
    ok(&mut table, place("player", 1));
    assert_eq!(
        refused(&mut table, GameCommand::Rebet).rule,
        "book_not_empty"
    );
}

#[test]
fn neighbours_are_not_at_this_table() {
    let mut table = opened(10_000);
    let refusal = refused(
        &mut table,
        GameCommand::PlaceNeighbours {
            centre: "17".into(),
            count: 2,
        },
    );
    assert_eq!(refusal.rule, "not_at_this_table");
}

#[test]
fn a_committed_book_closes_bets_until_released() {
    let mut table = opened(10_000);
    assert_eq!(
        table.commit().map_err(|r| r.rule),
        Err("empty_book".to_owned())
    );
    ok(&mut table, place("banker", 1));
    assert_eq!(table.commit().ok(), Some(book(&[("banker", 100)])));
    assert_eq!(
        table.commit().map_err(|r| r.rule),
        Err("bets_closed".to_owned())
    );
    for command in [
        place("player", 1),
        GameCommand::Undo,
        GameCommand::Clear,
        GameCommand::Double,
        GameCommand::Rebet,
        GameCommand::SelectChip { value: 500 },
        GameCommand::Remove {
            target: "banker".into(),
        },
        GameCommand::PlaceFavourite {
            book: book(&[("tie", 100)]),
        },
    ] {
        assert_eq!(refused(&mut table, command).rule, "bets_closed");
    }
    table.release();
    ok(&mut table, place("player", 1));
}

/// A table whose crate has settled `last` on one coup, opened for `spendable`.
fn after_a_coup(last: &[(Bet, i64)], spendable: i64) -> LightningBaccarat {
    let mut crate_table = Table::new(SEED, GAME.rules);
    crate_table.balance = 100_000_000;
    for (bet, stake) in last {
        crate_table
            .place(*bet, *stake)
            .unwrap_or_else(|e| unreachable!("{e}"));
    }
    let round = crate_table.next_round();
    crate_table
        .settle(round)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let mut table = LightningBaccarat::over(&GAME, crate_table);
    table.open(spendable);
    table
}

#[test]
fn rebet_places_the_last_book_on_an_empty_felt_as_one_edit() {
    let mut table = after_a_coup(&[(Bet::Player, 300), (Bet::Tie, 100)], 10_000);
    assert_eq!(
        table.previous_book(),
        book(&[("player", 300), ("tie", 100)])
    );
    let (command, now, total_bet, balance) = changed(&ok(&mut table, GameCommand::Rebet));
    assert_eq!(command, "rebet");
    assert_eq!(now, book(&[("player", 300), ("tie", 100)]));
    assert_eq!((total_bet, balance), (400, 10_000 - 480));
    ok(&mut table, GameCommand::Undo);
    assert!(table.public_book().is_empty());
    // 4.80 cannot be covered by 4.79.
    let mut table = after_a_coup(&[(Bet::Player, 300), (Bet::Tie, 100)], 479);
    assert_eq!(
        refused(&mut table, GameCommand::Rebet).rule,
        "insufficient_balance"
    );
}

#[test]
fn the_second_placement_after_a_deposit_and_an_undo_uses_the_new_spendable() {
    // Place 1.00 of 1.20; deposit 3.60 more; undo; 4.00 on Player costs 4.80 of 4.80.
    let mut table = opened(120);
    ok(&mut table, place("player", 1));
    table.credited(480);
    let (_, _, _, balance) = changed(&ok(&mut table, GameCommand::Undo));
    assert_eq!(balance, 480);
    let (_, now, _, balance) = changed(&ok(&mut table, place("player", 4)));
    assert_eq!(now, book(&[("player", 400)]));
    assert_eq!(balance, 0);
    // And the next one is refused on the same spendable.
    assert_eq!(
        refused(&mut table, place("player", 1)).rule,
        "insufficient_balance"
    );
}

fn favourite(entries: &[(&str, i64)]) -> GameCommand {
    GameCommand::PlaceFavourite {
        book: book(entries),
    }
}

#[test]
fn a_favourite_onto_an_empty_book_is_one_undo_step() {
    let mut table = after_a_coup(&[(Bet::Banker, 100)], 10_000);
    let (command, now, total_bet, balance) = changed(&ok(
        &mut table,
        favourite(&[("player", 500), ("player_pair", 100)]),
    ));
    assert_eq!(command, "place_favourite");
    assert_eq!(now, book(&[("player", 500), ("player_pair", 100)]));
    assert_eq!((total_bet, balance), (600, 10_000 - 720));
    // The real last book is kept for rebet.
    assert_eq!(table.previous_book(), book(&[("banker", 100)]));
    ok(&mut table, GameCommand::Undo);
    assert!(table.public_book().is_empty());
}

#[test]
fn a_favourite_onto_a_non_empty_book_adds_to_it_as_one_undo_step() {
    let mut table = opened(10_000);
    ok(&mut table, place("player", 2));
    let (_, now, _, _) = changed(&ok(&mut table, favourite(&[("player", 100), ("tie", 100)])));
    assert_eq!(now, book(&[("player", 300), ("tie", 100)]));
    ok(&mut table, GameCommand::Undo);
    assert_eq!(table.public_book(), book(&[("player", 200)]));
}

#[test]
fn a_favourite_that_would_pass_a_limit_changes_nothing() {
    let mut table = opened(1_000_000);
    chip(&mut table, 10_000);
    ok(&mut table, place("tie", 2));
    let refusal = refused(&mut table, favourite(&[("player", 100), ("tie", 10_000)]));
    assert_eq!(refusal.rule, "target_limit");
    assert_eq!(refusal.live_limit, Some(25_000));
    assert_eq!(table.public_book(), book(&[("tie", 20_000)]));
    // A favourite the balance cannot cover, an empty one, a stake off the step or an
    // unknown spot change nothing either.
    let mut poor = opened(1_000);
    let cases = [
        (favourite(&[("player", 1_000)]), "insufficient_balance"),
        (favourite(&[]), "empty_book"),
        (favourite(&[("player", 150)]), "below_step"),
        (favourite(&[("player", 300_000)]), "target_limit"),
        (favourite(&[("red", 100)]), "unknown_target"),
    ];
    for (command, rule) in cases {
        assert_eq!(refused(&mut poor, command).rule, rule);
        assert!(poor.public_book().is_empty());
    }
}

/// Deals empty coups on a fresh crate table, asking before each whether the crate takes a
/// 2.00 Player Pair over a 5.00 Player (more than a fifth), until it first refuses. Returns
/// the table at that coup and the late-shoe flag before each earlier coup.
fn crate_table_at_the_first_over_fifth_refusal() -> (Table, Vec<bool>) {
    let mut crate_table = Table::new(SEED, GAME.rules);
    crate_table.balance = 100_000_000;
    let mut flags = Vec::new();
    for _ in 0..200 {
        crate_table
            .place(Bet::Player, 500)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let refused = crate_table.place(Bet::PlayerPair, 200).is_err();
        crate_table.clear();
        if refused {
            return (crate_table, flags);
        }
        flags.push(late_shoe(&crate_table));
        crate_table.reshuffle_if_short();
        let round = crate_table.next_round();
        crate_table
            .settle(round)
            .unwrap_or_else(|e| unreachable!("{e}"));
    }
    unreachable!("no late shoe in 200 coups")
}

#[test]
fn late_shoe_flips_on_the_coup_the_crate_first_refuses_an_over_fifth_pair() {
    let (crate_table, flags) = crate_table_at_the_first_over_fifth_refusal();
    assert!(
        !flags.is_empty() && flags.iter().all(|late| !late),
        "{flags:?}"
    );
    assert!(late_shoe(&crate_table));
    let table = LightningBaccarat::over(&GAME, crate_table);
    assert!(table.late_shoe());
}

/// The module at the first late coup, opened for `spendable`.
fn late(spendable: i64) -> LightningBaccarat {
    let (crate_table, _) = crate_table_at_the_first_over_fifth_refusal();
    let mut table = LightningBaccarat::over(&GAME, crate_table);
    table.open(spendable);
    table
}

#[test]
fn late_in_the_shoe_a_pair_holds_at_most_a_fifth_of_the_main_bets() {
    let mut table = late(100_000);
    let refusal = refused(&mut table, place("banker_pair", 1));
    assert_eq!(refusal.rule, "pair_late_shoe");
    assert_eq!(refusal.live_limit, Some(0));
    chip(&mut table, 500);
    ok(&mut table, place("player", 1));
    ok(&mut table, place("tie", 1));
    // Main 10.00: a Pair may hold 2.00.
    chip(&mut table, 100);
    ok(&mut table, place("player_pair", 2));
    let refusal = refused(&mut table, place("player_pair", 1));
    assert_eq!(refusal.rule, "pair_late_shoe");
    assert_eq!(refusal.live_limit, Some(200));
    let quote = table
        .target_quote("player_pair")
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        (quote.limit, quote.live_max, quote.stake),
        (50_000, 200, 200)
    );
    // Removing main stake under the Pair's fifth is refused until the Pair goes.
    chip(&mut table, 500);
    let refusal = refused(
        &mut table,
        GameCommand::Remove {
            target: "tie".into(),
        },
    );
    assert_eq!(refusal.rule, "pair_dependent");
    assert_eq!(
        table.public_book(),
        book(&[("player", 500), ("player_pair", 200), ("tie", 500)])
    );
    // A favourite that would put a Pair over its fifth is refused whole.
    let refusal = refused(&mut table, favourite(&[("banker_pair", 300)]));
    assert_eq!(refusal.rule, "pair_late_shoe");
}

#[test]
fn early_in_the_shoe_a_pair_needs_no_main_bet() {
    let mut table = opened(10_000);
    assert!(!table.late_shoe());
    ok(&mut table, place("banker_pair", 3));
    let quote = table
        .target_quote("banker_pair")
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!((quote.limit, quote.live_max), (50_000, 50_000));
}
