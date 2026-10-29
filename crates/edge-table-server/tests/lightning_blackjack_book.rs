//! Leyden Twenty-One's book through the game module seam (LJ-01): every command's success and
//! every refusal code, the fee each Main carries, the cover split and the chip rail. Amounts
//! are cents of the local unit; the table's chips are 1, 2, 5, 25, 100 and 500, and every Main
//! costs its stake plus an equal fee. Expected values are worked by hand from the table's
//! rules (stake + 100% fee, Main 1 to 5,000, cover = min(Main, L)), never from the module.
use edge_table_server::{
    game::{Edit, GameCommand, GameModule, OpenContext},
    games::lightning_blackjack::module::LeydenTable,
    protocol::{AccountMove, EventBody, PublicBook, PublicEvent, Refusal, Snapshot, Unit},
};

const MAIN: &str = "hand-1.main";

fn unit() -> Unit {
    Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    }
}

fn local(spendable: i64) -> OpenContext {
    OpenContext {
        spendable,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    }
}

fn table(spendable: i64) -> LeydenTable {
    let mut table = LeydenTable::new(7);
    table.open(local(spendable));
    table
}

fn ok(table: &mut LeydenTable, command: &GameCommand) -> Edit {
    table
        .command(command)
        .unwrap_or_else(|refusal| unreachable!("{command:?} refused: {refusal:?}"))
}

fn refused(table: &mut LeydenTable, command: &GameCommand) -> Refusal {
    match table.command(command) {
        Ok(edit) => unreachable!("{command:?} accepted: {edit:?}"),
        Err(refusal) => refusal,
    }
}

fn select(value: i64) -> GameCommand {
    GameCommand::SelectChip { value }
}

fn place() -> GameCommand {
    GameCommand::Place {
        target: MAIN.into(),
        chips: 1,
    }
}

/// The `book_changed` of an edit, its last one (an account movement's report may precede it):
/// (command, Main, balance).
fn book_changed(edit: &Edit) -> (String, i64, i64) {
    edit.events
        .iter()
        .rev()
        .find_map(|event| match event {
            EventBody::BookChanged {
                command,
                total_bet,
                balance,
                ..
            } => Some((command.clone(), *total_bet, *balance)),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("no book_changed in {edit:?}"))
}

#[test]
fn a_five_chip_moves_the_total_bet_by_five_and_the_balance_by_ten() {
    let mut table = table(100_000);
    ok(&mut table, &select(500));
    let edit = ok(&mut table, &place());
    assert_eq!(book_changed(&edit), ("place".into(), 500, 99_000));
}

fn favourite(main: i64) -> GameCommand {
    GameCommand::PlaceFavourite {
        book: PublicBook::from([(MAIN.to_owned(), main)]),
    }
}

/// The Main the table holds now, from its game state.
fn main_of(table: &LeydenTable) -> i64 {
    table.game_state()["betting"]["main"].as_i64().unwrap_or(-1)
}

/// The values of the chips on the spot, bottom first.
fn spot(table: &LeydenTable) -> Vec<i64> {
    table.game_state()["betting"]["spot"]
        .as_array()
        .map(|chips| {
            chips
                .iter()
                .map(|chip| chip["value"].as_i64().unwrap_or(-1))
                .collect()
        })
        .unwrap_or_default()
}

/// Plays a hand's book through to credit: DEAL, the ledger accepts, the hand ends and is
/// credited.
fn play_out(table: &mut LeydenTable, spendable_after: i64) {
    table
        .commit()
        .unwrap_or_else(|refusal| unreachable!("commit refused: {refusal:?}"));
    table.accepted();
    table.finished();
    table.credited(spendable_after);
}

#[test]
fn select_chip_selects_one_of_the_six_chips() {
    let mut table = table(100_000);
    let edit = ok(&mut table, &select(2_500));
    assert_eq!(edit.events, vec![EventBody::ChipSelected { chip: 2_500 }]);
    assert_eq!(table.game_state()["selected"], 2_500);
    let chips: Vec<i64> = table.game_state()["chips"]
        .as_array()
        .map(|chips| chips.iter().filter_map(|c| c["value"].as_i64()).collect())
        .unwrap_or_default();
    assert_eq!(chips, [100, 200, 500, 2_500, 10_000, 50_000]);
}

#[test]
fn place_puts_chips_of_the_selected_value_on_the_main_as_one_edit() {
    let mut table = table(100_000);
    ok(&mut table, &select(200));
    let edit = ok(
        &mut table,
        &GameCommand::Place {
            target: MAIN.into(),
            chips: 3,
        },
    );
    assert_eq!(book_changed(&edit), ("place".into(), 600, 98_800));
    assert_eq!(spot(&table), [200, 200, 200]);
    ok(&mut table, &GameCommand::Undo);
    assert_eq!(main_of(&table), 0, "three chips were one undo step");
}

#[test]
fn remove_takes_one_chip_of_the_selected_value_off_the_main() {
    let mut table = table(100_000);
    ok(&mut table, &select(500));
    ok(&mut table, &place());
    ok(&mut table, &place());
    let edit = ok(
        &mut table,
        &GameCommand::Remove {
            target: MAIN.into(),
        },
    );
    assert_eq!(book_changed(&edit), ("remove".into(), 500, 99_000));
    // No 5 on a 25 stack: 5 comes off the top, the change of 20 goes back as four 5s.
    ok(&mut table, &GameCommand::Clear);
    ok(&mut table, &select(2_500));
    ok(&mut table, &place());
    ok(&mut table, &select(500));
    ok(
        &mut table,
        &GameCommand::Remove {
            target: MAIN.into(),
        },
    );
    assert_eq!(main_of(&table), 2_000);
    assert_eq!(spot(&table), [500, 500, 500, 500]);
    // A chip larger than the Main takes the whole Main.
    ok(&mut table, &select(10_000));
    ok(
        &mut table,
        &GameCommand::Remove {
            target: MAIN.into(),
        },
    );
    assert_eq!(main_of(&table), 0);
}

#[test]
fn undo_restores_the_book_before_the_last_edit_and_its_fee() {
    let mut table = table(100_000);
    ok(&mut table, &select(500));
    ok(&mut table, &place());
    ok(&mut table, &select(2_500));
    ok(&mut table, &place());
    let edit = ok(&mut table, &GameCommand::Undo);
    assert_eq!(book_changed(&edit), ("undo".into(), 500, 99_000));
    let edit = ok(&mut table, &GameCommand::Undo);
    assert_eq!(book_changed(&edit), ("undo".into(), 0, 100_000));
}

/// A withdrawal can leave less spendable than the book holds back (the server's guard reserves
/// the Main, not its fee). An edit that adds no money is then still accepted: undo back to a
/// smaller book and remove shrink it, and only an edit that adds money is refused (review of
/// LJ-01).
#[test]
fn remove_and_undo_shrink_a_book_a_withdrawal_left_unaffordable() {
    let mut table = table(10_000);
    ok(&mut table, &favourite(4_000));
    ok(&mut table, &select(500));
    ok(&mut table, &place());
    // Main 45.00 holds back 90.00 of 100.00; a withdrawal of 60.00 leaves 40.00.
    table.credited(4_000);
    let edit = ok(&mut table, &GameCommand::Undo);
    assert_eq!(book_changed(&edit), ("undo".into(), 4_000, -4_000));
    // No chip fits a negative balance, so the selection is the smallest chip.
    assert_eq!(selection(&table).0, 100);
    let edit = ok(
        &mut table,
        &GameCommand::Remove {
            target: MAIN.into(),
        },
    );
    assert_eq!(book_changed(&edit), ("remove".into(), 3_900, -3_800));
    // Undo back to the larger book adds money it cannot cover, as does a placement.
    let refusal = refused_unchanged(&mut table, &GameCommand::Undo, "insufficient_balance");
    assert_eq!(
        refusal.reason,
        "Main 1.00 needs 2.00 with its fee; balance -38.00"
    );
    let refusal = refused_unchanged(&mut table, &place(), "insufficient_balance");
    assert_eq!(
        refusal.reason,
        "Main 1.00 needs 2.00 with its fee; balance -38.00"
    );
    let edit = ok(&mut table, &GameCommand::Clear);
    assert_eq!(book_changed(&edit), ("clear".into(), 0, 4_000));
}

#[test]
fn clear_takes_the_main_off_and_refunds_its_fee_as_one_undo_step() {
    let mut table = table(100_000);
    ok(&mut table, &select(2_500));
    ok(&mut table, &place());
    let edit = ok(&mut table, &GameCommand::Clear);
    assert_eq!(book_changed(&edit), ("clear".into(), 0, 100_000));
    ok(&mut table, &GameCommand::Undo);
    assert_eq!(main_of(&table), 2_500);
}

#[test]
fn double_doubles_the_main_and_its_fee() {
    let mut table = table(100_000);
    ok(&mut table, &select(2_500));
    ok(&mut table, &place());
    ok(&mut table, &select(500));
    ok(&mut table, &place());
    let edit = ok(&mut table, &GameCommand::Double);
    assert_eq!(book_changed(&edit), ("double".into(), 6_000, 88_000));
    assert_eq!(spot(&table), [2_500, 500, 2_500, 500]);
}

#[test]
fn rebet_repeats_the_last_accepted_main_on_an_empty_book() {
    let mut table = table(100_000);
    ok(&mut table, &favourite(3_000));
    play_out(&mut table, 94_000);
    assert_eq!(main_of(&table), 0, "a credited hand leaves an empty book");
    let edit = ok(&mut table, &GameCommand::Rebet);
    assert_eq!(book_changed(&edit), ("rebet".into(), 3_000, 88_000));
    assert_eq!(
        table.previous_book(),
        PublicBook::from([(MAIN.to_owned(), 3_000)])
    );
}

#[test]
fn a_favourite_is_added_in_the_fewest_chips_as_one_undo_step() {
    let mut table = table(100_000);
    let edit = ok(&mut table, &favourite(3_100));
    assert_eq!(
        book_changed(&edit),
        ("place_favourite".into(), 3_100, 93_800)
    );
    assert_eq!(spot(&table), [2_500, 500, 100]);
    ok(&mut table, &select(500));
    ok(&mut table, &place());
    ok(&mut table, &favourite(3_100));
    assert_eq!(main_of(&table), 6_700, "onto a book that holds a Main");
    ok(&mut table, &GameCommand::Undo);
    assert_eq!(main_of(&table), 3_600);
    let facts = table
        .describe_book(&PublicBook::from([(MAIN.to_owned(), 3_100)]))
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(facts.chips, 3);
}

/// Asserts `command` is refused with `code` and changes neither the book nor the state.
fn refused_unchanged(table: &mut LeydenTable, command: &GameCommand, code: &str) -> Refusal {
    let before = table.game_state();
    let refusal = refused(table, command);
    assert_eq!(refusal.rule, code, "{command:?}: {refusal:?}");
    assert_eq!(table.game_state(), before, "{command:?} changed the table");
    refusal
}

#[test]
fn a_main_its_fee_does_not_fit_is_refused_naming_stake_fee_and_balance() {
    let mut table = table(1_700);
    ok(&mut table, &select(500));
    ok(&mut table, &place());
    let refusal = refused_unchanged(&mut table, &GameCommand::Double, "insufficient_balance");
    assert_eq!(
        refusal.reason,
        "Main 5.00 needs 10.00 with its fee; balance 7.00"
    );
    assert_eq!(refusal.live_limit, Some(700));
    let refusal = refused_unchanged(&mut table, &favourite(500), "insufficient_balance");
    assert_eq!(
        refusal.reason,
        "Main 5.00 needs 10.00 with its fee; balance 7.00"
    );
}

#[test]
fn a_main_past_five_thousand_is_refused_at_its_limit() {
    let mut table = table(2_000_000);
    ok(&mut table, &favourite(500_000));
    let refusal = refused_unchanged(&mut table, &place(), "target_limit");
    assert_eq!(refusal.reason, "Main limit 5,000.00");
    assert_eq!(refusal.live_limit, Some(500_000));
}

#[test]
fn every_other_refusal_has_its_code_and_changes_nothing() {
    let mut table = table(100_000);
    refused_unchanged(&mut table, &favourite(50), "below_minimum");
    refused_unchanged(
        &mut table,
        &GameCommand::Remove {
            target: MAIN.into(),
        },
        "nothing_on_target",
    );
    refused_unchanged(&mut table, &GameCommand::Undo, "nothing_to_undo");
    refused_unchanged(&mut table, &GameCommand::Clear, "empty_book");
    refused_unchanged(&mut table, &GameCommand::Double, "empty_book");
    refused_unchanged(&mut table, &GameCommand::Rebet, "no_previous_book");
    refused_unchanged(&mut table, &select(300), "chip_unavailable");
    refused_unchanged(
        &mut table,
        &GameCommand::Place {
            target: "hand-2.main".into(),
            chips: 1,
        },
        "not_at_this_table",
    );
    refused_unchanged(
        &mut table,
        &GameCommand::PlaceNeighbours {
            centre: "17".into(),
            count: 2,
        },
        "not_at_this_table",
    );
    ok(&mut table, &place());
    refused_unchanged(&mut table, &GameCommand::Rebet, "book_not_empty");
    table
        .commit()
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    for command in [
        place(),
        GameCommand::Undo,
        GameCommand::Clear,
        GameCommand::Double,
    ] {
        refused_unchanged(&mut table, &command, "bets_closed");
    }
    table.release();
    ok(&mut table, &place());
}

/// The state's selected chip and whether the last change lowered it, as (selected, from).
fn selection(table: &LeydenTable) -> (i64, Option<i64>) {
    let state = table.game_state();
    (
        state["selected"].as_i64().unwrap_or(-1),
        state["lowered"]["from"].as_i64(),
    )
}

#[test]
fn a_deposit_between_edits_is_what_the_next_placement_is_checked_against() {
    let mut table = table(1_000);
    ok(&mut table, &select(500));
    ok(&mut table, &place());
    assert_eq!(book_changed(&ok(&mut table, &GameCommand::Undo)).2, 1_000);
    ok(&mut table, &place());
    table.credited(5_000); // a deposit: spendable rises by 40.00
    let edit = ok(&mut table, &GameCommand::Undo);
    assert_eq!(book_changed(&edit), ("undo".into(), 0, 5_000));
    ok(&mut table, &select(2_500));
    let edit = ok(&mut table, &place());
    assert_eq!(
        book_changed(&edit),
        ("place".into(), 2_500, 0),
        "25.00 + 25.00 fits 50.00"
    );
}

#[test]
fn a_chip_that_no_longer_fits_is_lowered_to_the_largest_that_does() {
    let mut table = table(100_000);
    ok(&mut table, &select(50_000));
    // 500 + 500 fee fits 1,000; after it, 0 is left and no chip fits.
    let edit = ok(&mut table, &place());
    assert_eq!(book_changed(&edit), ("place".into(), 50_000, 0));
    assert!(edit.events.contains(&EventBody::ChipSelected { chip: 100 }));
    assert_eq!(
        edit.detail["chip"]["reason"],
        "Chip 500.00 needs 1,000.00 with its fee"
    );
    assert_eq!(selection(&table), (100, Some(50_000)));
    assert_eq!(table.game_state()["notice"]["kind"], "cannot_afford");
    assert_eq!(table.game_state()["notice"]["needed"], 200);
    ok(&mut table, &GameCommand::Clear);
    assert!(table.game_state().get("notice").is_none());
    // A withdrawal leaves 30.00: the 25 chip needs 50.00, the 5 chip 10.00.
    ok(&mut table, &select(2_500));
    table.credited(3_000);
    assert_eq!(selection(&table), (500, Some(2_500)));
    let chips: Vec<bool> = table.game_state()["chips"]
        .as_array()
        .map(|chips| {
            chips
                .iter()
                .filter_map(|c| c["affordable"].as_bool())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(chips, [true, true, true, false, false, false]);
    // Selecting a chip that does not fit selects the largest that does, and says so.
    let edit = ok(&mut table, &select(10_000));
    let chips: Vec<&EventBody> = edit
        .events
        .iter()
        .filter(|event| matches!(event, EventBody::ChipSelected { .. }))
        .collect();
    assert_eq!(chips, [&EventBody::ChipSelected { chip: 500 }]);
    // The withdrawal's lowering had not reached the stream yet, so it leads (LJ-16).
    assert_eq!(edit.detail["chip"]["from"], 2_500);
    assert_eq!(edit.detail["chip"]["steps"][1]["from"], 10_000);
    assert_eq!(edit.detail["state"]["selected"], 500);
}

#[test]
fn double_past_the_limit_or_the_balance_is_refused_whole() {
    let mut table = table(2_000_000);
    ok(&mut table, &favourite(300_000));
    let refusal = refused_unchanged(&mut table, &GameCommand::Double, "target_limit");
    assert_eq!(refusal.reason, "Main limit 5,000.00");
    let mut table = self::table(10_000);
    ok(&mut table, &favourite(3_000));
    let refusal = refused_unchanged(&mut table, &GameCommand::Double, "insufficient_balance");
    assert_eq!(
        refusal.reason,
        "Main 30.00 needs 60.00 with its fee; balance 40.00"
    );
    assert_eq!(main_of(&table), 3_000, "nothing of the double was placed");
}

/// Undo checked against the test's model of the book's history (the Mains undo returns to,
/// most recent last): refused only when there is none or when it adds money the balance
/// cannot cover, under exactly the predicate that holds; otherwise it restores the earlier
/// Main, however far a withdrawal left the balance below the book.
fn undo_against_model(table: &mut LeydenTable, history: &mut Vec<i64>, main: i64, balance: i64) {
    use edge_table_server::games::lightning_blackjack::book::predicates;
    let outcome = table.command(&GameCommand::Undo);
    let Some(earlier) = history.last().copied() else {
        let refusal = outcome
            .err()
            .unwrap_or_else(|| unreachable!("undo with no history"));
        assert_eq!(refusal.rule, "nothing_to_undo");
        return;
    };
    let grows = earlier - main;
    let held = predicates(main, balance, &[grows.max(0)]);
    if grows > 0 && !held.is_empty() {
        let refusal = outcome
            .err()
            .unwrap_or_else(|| unreachable!("undo to {earlier} accepted with {held:?}"));
        assert_eq!(refusal.rule, held[0].code());
        assert_eq!(main_of(table), main);
    } else {
        if let Err(refusal) = outcome {
            unreachable!("undo {main} -> {earlier} refused: {refusal:?}");
        }
        history.pop();
        assert_eq!(main_of(table), earlier);
    }
}

/// An edit that adds no money (clear, remove) checked against the model: refused only on an
/// empty Main, otherwise accepted whatever the balance, taking `taken` off the Main.
fn shrink_against_model(
    table: &mut LeydenTable,
    history: &mut Vec<i64>,
    main: i64,
    command: &GameCommand,
    taken: i64,
) {
    match table.command(command) {
        Ok(_) if main > 0 => history.push(main),
        Err(refusal) if main == 0 => {
            let empty = match command {
                GameCommand::Clear => "empty_book",
                _ => "nothing_on_target",
            };
            assert_eq!(refusal.rule, empty, "{command:?}");
        }
        outcome => unreachable!("{command:?} of {main}: {outcome:?}"),
    }
    assert_eq!(main_of(table), main - taken);
}

#[test]
fn every_crate_refusal_has_exactly_one_named_predicate_and_no_acceptance_has_one() {
    use edge_table_server::games::lightning_blackjack::book::predicates;
    use rand::{rngs::StdRng, Rng, SeedableRng};
    let chips = [100, 200, 500, 2_500, 10_000, 50_000];
    let mut rng = StdRng::seed_from_u64(0x4c4a_0134);
    let (mut refusals, mut acceptances) = (0, 0);
    for _ in 0..200 {
        let mut spendable = rng.random_range(0..3_000_000);
        let mut table = table(spendable);
        // The Mains undo returns to, most recent last.
        let mut history: Vec<i64> = Vec::new();
        for _ in 0..40 {
            let state = table.game_state();
            let main = state["betting"]["main"].as_i64().unwrap_or(0);
            let balance = spendable - state["betting"]["cost"].as_i64().unwrap_or(0);
            let previous = table.previous_book().values().sum::<i64>();
            let chip = state["selected"].as_i64().unwrap_or(0);
            // An edit that places money, and the amount it adds; edits that add no money and
            // undo are checked against the test's own model of the book's history.
            let (command, added) = match rng.random_range(0..11) {
                0 | 1 => {
                    let value = chips[rng.random_range(0..6)];
                    ok(&mut table, &select(value));
                    let chip = table.game_state()["selected"].as_i64().unwrap_or(0);
                    let n = rng.random_range(1..=3);
                    let place = GameCommand::Place {
                        target: MAIN.into(),
                        chips: n,
                    };
                    (place, chip * i64::from(n))
                }
                2 if main > 0 => (GameCommand::Double, main),
                3 if main == 0 && previous > 0 => (GameCommand::Rebet, previous),
                4 => {
                    let amount = rng.random_range(0..6_000) * 50;
                    (favourite(amount), amount)
                }
                5 => {
                    undo_against_model(&mut table, &mut history, main, balance);
                    continue;
                }
                6 => {
                    shrink_against_model(&mut table, &mut history, main, &GameCommand::Clear, main);
                    continue;
                }
                7 if main > 0 => {
                    play_out(&mut table, spendable);
                    history.clear();
                    continue;
                }
                8 | 9 => {
                    let remove = GameCommand::Remove {
                        target: MAIN.into(),
                    };
                    shrink_against_model(&mut table, &mut history, main, &remove, chip.min(main));
                    continue;
                }
                _ => {
                    spendable = rng.random_range(0..3_000_000);
                    table.credited(spendable);
                    continue;
                }
            };
            let held = predicates(main, balance, &[added]);
            match table.command(&command) {
                Ok(_) => {
                    acceptances += 1;
                    assert!(held.is_empty(), "{command:?} accepted with {held:?}");
                    history.push(main);
                }
                Err(refusal) => {
                    refusals += 1;
                    assert_eq!(
                        held.len(),
                        1,
                        "{command:?} refused {refusal:?}, held {held:?}"
                    );
                    assert_eq!(refusal.rule, held[0].code(), "{command:?}");
                }
            }
        }
    }
    assert!(
        refusals > 200 && acceptances > 200,
        "{refusals} refusals, {acceptances} acceptances"
    );
}

/// A wire count or a favourite far past the limit is refused at the limit before the book
/// allocates a chip list for it (review of LJ-01): `chips: u32::MAX` of the largest chip would
/// otherwise ask for some 34 GB, and a hand-edited favourite of 10^16 for some 10^11 chips.
#[test]
fn a_count_or_favourite_far_past_the_limit_is_refused_without_allocating_it() {
    let mut table = table(2_000_000);
    ok(&mut table, &select(50_000));
    let refusal = refused_unchanged(
        &mut table,
        &GameCommand::Place {
            target: MAIN.into(),
            chips: u32::MAX,
        },
        "target_limit",
    );
    assert_eq!(refusal.reason, "Main limit 5,000.00");
    ok(&mut table, &select(100));
    refused_unchanged(
        &mut table,
        &GameCommand::Place {
            target: MAIN.into(),
            chips: u32::MAX,
        },
        "target_limit",
    );
    refused_unchanged(
        &mut table,
        &favourite(10_000_000_000_000_000),
        "target_limit",
    );
    refused_unchanged(&mut table, &favourite(i64::MAX - 7), "target_limit");
    ok(&mut table, &favourite(300_000));
    refused_unchanged(&mut table, &favourite(i64::MAX - 7), "target_limit");
    let facts = table
        .describe_book(&PublicBook::from([(
            MAIN.to_owned(),
            10_000_000_000_000_000,
        )]))
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(facts.chips, u32::MAX, "2 * 10^11 chips saturate the count");
    let facts = table
        .describe_book(&PublicBook::from([(MAIN.to_owned(), 3_101)]))
        .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
    assert_eq!(facts.chips, 4, "an odd remainder counts as one placement");
}

/// The public events of `bodies`, numbered from `seq`.
fn numbered(seq: &mut u64, bodies: Vec<EventBody>) -> Vec<PublicEvent> {
    bodies
        .into_iter()
        .map(|body| {
            *seq += 1;
            PublicEvent {
                v: 1,
                seq: *seq,
                body,
            }
        })
        .collect()
}

fn movement(available: i64) -> AccountMove {
    AccountMove {
        amount: 0,
        available,
        wallet: 0,
        claimable: 0,
    }
}

/// LJ-16 (Codex eccc181c B1): after a deposit, a withdrawal or a claim the module's next reply
/// opens with the authoritative `book_changed` (spendable − Main − fee, `total_bet` the Main
/// alone, Q95), so the snapshot folded from the stream shows the book's balance again.
#[test]
fn an_account_movement_is_followed_by_the_book_balance_with_its_fee() {
    type Movement = fn(AccountMove) -> EventBody;
    let movements: [(&str, i64, Movement); 3] = [
        ("deposit", 11_000, EventBody::Deposited),
        ("withdrawal", 4_000, EventBody::Withdrawn),
        ("claim", 12_500, EventBody::Claimed),
    ];
    let mut table = LeydenTable::new(7);
    let info = table.open(local(10_000));
    let mut seq = 0;
    let mut stream = numbered(
        &mut seq,
        vec![EventBody::TableOpened {
            table: info,
            balance: 10_000,
            printed: None,
        }],
    );
    stream.extend(numbered(&mut seq, ok(&mut table, &select(500)).events));
    stream.extend(numbered(&mut seq, ok(&mut table, &place()).events));
    assert_eq!(
        Snapshot::fold(&stream).balance,
        9_000,
        "Main 5.00 + fee 5.00"
    );
    for (name, available, moved) in movements {
        table.credited(available);
        stream.extend(numbered(&mut seq, vec![moved(movement(available))]));
        // The next reply: a selection that changes no book.
        let edit = ok(&mut table, &select(500));
        let expected = available - 500 - 500;
        match edit.events.first() {
            Some(EventBody::BookChanged {
                total_bet,
                balance,
                book,
                ..
            }) => {
                assert_eq!(
                    (*total_bet, *balance),
                    (500, expected),
                    "{name}: the Main alone and the balance less Main and fee"
                );
                assert_eq!(book.get(MAIN), Some(&500), "{name}");
            }
            other => unreachable!("{name}: the reply opens with {other:?}"),
        }
        stream.extend(numbered(&mut seq, edit.events));
        let snapshot = Snapshot::fold(&stream);
        assert_eq!(snapshot.balance, expected, "{name}: the folded balance");
        assert_eq!(snapshot.total_bet, 500, "{name}: the folded total bet");
        // Reported once: the reply after it carries no stale book.
        let again = ok(&mut table, &select(500));
        assert!(
            !again
                .events
                .iter()
                .any(|event| matches!(event, EventBody::BookChanged { .. })),
            "{name}: {again:?}"
        );
        stream.extend(numbered(&mut seq, again.events));
    }
}

/// The chip lowerings a reply's detail reports, as (from, to, reason) in order.
fn lowering_steps(edit: &Edit) -> Vec<(i64, i64, String)> {
    edit.detail["chip"]["steps"]
        .as_array()
        .map(|steps| {
            steps
                .iter()
                .map(|step| {
                    (
                        step["from"].as_i64().unwrap_or(-1),
                        step["to"].as_i64().unwrap_or(-1),
                        step["reason"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The chip the stream leaves selected, folded from a table opened at `spendable`.
fn folded_chip(table_info: edge_table_server::protocol::TableInfo, edits: &[&Edit]) -> Option<i64> {
    let mut seq = 0;
    let mut stream = numbered(
        &mut seq,
        vec![EventBody::TableOpened {
            table: table_info,
            balance: 0,
            printed: None,
        }],
    );
    for edit in edits {
        stream.extend(numbered(&mut seq, edit.events.clone()));
    }
    Snapshot::fold(&stream).chip
}

/// LJ-16 (Codex eccc181c B2): a chip an account movement lowered reaches the event stream with
/// the next reply, and its detail keeps the lowering and its reason.
#[test]
fn a_chip_lowered_by_an_account_movement_is_reported_by_the_next_reply() {
    let mut table = LeydenTable::new(7);
    let info = table.open(local(100_000));
    let chosen = ok(&mut table, &select(2_500));
    // A withdrawal leaves 30.00: the 25 chip needs 50.00 with its fee; the 5 chip fits.
    table.credited(3_000);
    let edit = ok(&mut table, &place());
    assert!(
        edit.events.contains(&EventBody::ChipSelected { chip: 500 }),
        "{edit:?}"
    );
    assert_eq!(edit.detail["chip"]["from"], 2_500);
    assert_eq!(edit.detail["chip"]["to"], 500);
    assert_eq!(
        edit.detail["chip"]["reason"],
        "Chip 25.00 needs 50.00 with its fee"
    );
    assert_eq!(book_changed(&edit), ("place".into(), 500, 2_000));
    assert_eq!(folded_chip(info, &[&chosen, &edit]), Some(500));
    assert_eq!(edit.detail["state"]["selected"], 500);
    assert_eq!(edit.detail["state"]["betting"]["main"], 500);
    assert_eq!(table.game_state()["selected"], 500);
}

/// A movement lowers the chip, then the next edit lowers it again: the reply reports both
/// lowerings in order, each with its reason, and the stream ends on the last chip.
#[test]
fn a_movement_lowering_and_an_edit_lowering_both_survive_in_order() {
    let mut table = LeydenTable::new(7);
    let info = table.open(local(100_000));
    let chosen = ok(&mut table, &select(2_500));
    table.credited(3_000); // 25 → 5: the 25 chip needs 50.00
                           // Three 5 chips cost 15.00 + 15.00 = 30.00: nothing is left, so the 5 chip (10.00) no
                           // longer fits and the table lowers it to the smallest chip.
    let edit = ok(
        &mut table,
        &GameCommand::Place {
            target: MAIN.into(),
            chips: 3,
        },
    );
    assert_eq!(book_changed(&edit), ("place".into(), 1_500, 0));
    assert_eq!(
        lowering_steps(&edit),
        [
            (2_500, 500, "Chip 25.00 needs 50.00 with its fee".to_owned()),
            (500, 100, "Chip 5.00 needs 10.00 with its fee".to_owned()),
        ]
    );
    assert_eq!(edit.detail["chip"]["from"], 2_500, "the original lowering");
    assert_eq!(edit.detail["chip"]["to"], 100);
    assert_eq!(
        edit.detail["chip"]["reason"],
        "Chip 25.00 needs 50.00 with its fee"
    );
    assert_eq!(folded_chip(info, &[&chosen, &edit]), Some(100));
    assert_eq!(edit.detail["state"]["selected"], 100);
    assert_eq!(edit.detail["state"]["lowered"]["steps"][0]["from"], 2_500);
}

/// LJ-19 (Codex 333dcad2 B1): a movement lowers the chip, then the player explicitly selects a
/// smaller chip that fits. The reply's lowering keeps the movement's step and reason, and its
/// aggregate `to` is the chip selected now, as are `game_state.lowered.to` and the folded chip.
#[test]
fn an_explicit_selection_after_a_movement_lowering_reports_the_chip_selected_now() {
    let mut table = LeydenTable::new(7);
    let info = table.open(local(100_000));
    let chosen = ok(&mut table, &select(2_500));
    table.credited(3_000); // 25 → 5: the 25 chip needs 50.00
    let edit = ok(&mut table, &select(100));
    assert!(
        edit.events.contains(&EventBody::ChipSelected { chip: 100 }),
        "{edit:?}"
    );
    assert_eq!(
        lowering_steps(&edit),
        [(2_500, 500, "Chip 25.00 needs 50.00 with its fee".to_owned())],
        "the historical step is kept"
    );
    assert_eq!(edit.detail["chip"]["from"], 2_500);
    assert_eq!(edit.detail["chip"]["to"], 100);
    assert_eq!(
        edit.detail["chip"]["reason"],
        "Chip 25.00 needs 50.00 with its fee"
    );
    assert_eq!(edit.detail["state"]["selected"], 100);
    assert_eq!(edit.detail["state"]["lowered"]["to"], 100);
    assert_eq!(table.game_state()["lowered"]["to"], 100);
    assert_eq!(folded_chip(info, &[&chosen, &edit]), Some(100));
}
