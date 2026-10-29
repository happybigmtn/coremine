//! A Craps roll at a wallet seat reported as plain steps (ADR 0006, craps grill Q44–Q50):
//! each admitted book's `accepted`, the dice outcome, each settled book with its own book
//! ID, the credit, the game state and the carried layout. `Seat::roll` decides everything;
//! these tests script the dice.
use craps_terminal::{
    craps::app::{LOCKED_CONTRACT, LOCKED_ODDS},
    economy::{
        adapter::Wallet,
        clock::{ScriptedClock, UnixTime},
        journal::events::TransferSource,
        owner::Economy,
        units::Cents,
    },
};
use edge_table_server::{
    game::GameCommand,
    games::craps::{
        book::CrapsTable,
        roll::{RollKind, Rolled, Step},
    },
};
use std::collections::BTreeSet;

const START: i64 = 100_000;

fn wallet() -> Wallet {
    let mut economy =
        Economy::genesis(ScriptedClock::at(UnixTime(0))).unwrap_or_else(|e| unreachable!("{e:?}"));
    let player = economy.player();
    economy
        .deposit(player, Cents(START), TransferSource::External)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    Wallet::new(economy)
}
fn cmd(table: &mut CrapsTable, command: &GameCommand) {
    table
        .command(command)
        .unwrap_or_else(|r| unreachable!("{command:?} refused: {r:?}"));
}
fn chip(table: &mut CrapsTable, value: i64) {
    cmd(table, &GameCommand::SelectChip { value });
}
fn place(table: &mut CrapsTable, target: &str, chips: u32) {
    cmd(
        table,
        &GameCommand::Place {
            target: target.into(),
            chips,
        },
    );
}
fn roll(table: &mut CrapsTable, dice: [u8; 2]) -> Vec<Step> {
    match table.roll(|| dice) {
        Rolled::Drawn(report) => report.steps,
        other => unreachable!("roll {dice:?} not drawn: {other:?}"),
    }
}
fn kinds(steps: &[Step]) -> Vec<&'static str> {
    steps.iter().map(Step::kind).collect()
}
fn outcome_of(steps: &[Step]) -> (RollKind, Option<u8>) {
    steps
        .iter()
        .find_map(|s| match s {
            Step::Outcome { kind, point, .. } => Some((*kind, *point)),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("no outcome step"))
}
fn refused_remove(table: &mut CrapsTable, target: &str) -> (String, String) {
    let refusal = table
        .command(&GameCommand::Remove {
            target: target.into(),
        })
        .err()
        .unwrap_or_else(|| unreachable!("{target} came down"));
    (refusal.rule, refusal.reason)
}
fn locked(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_string()).collect()
}

#[test]
fn a_come_out_admitting_three_books_settles_each_with_its_own_book_id() {
    let mut table = CrapsTable::new(wallet());
    chip(&mut table, 500);
    place(&mut table, "craps.pass", 1);
    place(&mut table, "craps.dont-pass", 1);
    chip(&mut table, 100);
    place(&mut table, "craps.field", 1);
    let steps = roll(&mut table, [6, 5]);
    assert_eq!(
        kinds(&steps),
        vec![
            "accepted",
            "accepted",
            "accepted",
            "outcome",
            "settled",
            "settled",
            "settled",
            "credited",
            "game_state",
            "carried"
        ]
    );
    let accepted: Vec<(u64, Vec<String>)> = steps
        .iter()
        .filter_map(|s| match s {
            Step::Accepted {
                book_id, targets, ..
            } => Some((*book_id, targets.clone())),
            _ => None,
        })
        .collect();
    let targets: Vec<Vec<String>> = accepted.iter().map(|(_, t)| t.clone()).collect();
    assert_eq!(
        targets,
        vec![
            vec!["craps.field".to_string()],
            vec!["craps.pass".into()],
            vec!["craps.dont-pass".into()]
        ]
    );
    let settled: Vec<(u64, i64)> = steps
        .iter()
        .filter_map(|s| match s {
            Step::Settled { book_id, net, .. } => Some((*book_id, *net)),
            _ => None,
        })
        .collect();
    let mut accepted_ids: Vec<u64> = accepted.iter().map(|(id, _)| *id).collect();
    let mut settled_ids: Vec<u64> = settled.iter().map(|(id, _)| *id).collect();
    accepted_ids.sort_unstable();
    settled_ids.sort_unstable();
    assert_eq!(
        accepted_ids, settled_ids,
        "every book settles under its own ID"
    );
    // 11 on the come-out: Field wins 1:1, Pass wins 1:1, Don't Pass loses.
    let mut nets: Vec<i64> = settled.iter().map(|(_, n)| *n).collect();
    nets.sort_unstable();
    assert_eq!(nets, vec![-500, 100, 500]);
    let report_net: i64 = nets.iter().sum();
    match steps
        .iter()
        .find(|s| s.kind() == "outcome")
        .unwrap_or_else(|| unreachable!())
    {
        Step::Outcome {
            dice, total, kind, ..
        } => {
            assert_eq!((*dice, *total, *kind), ([6, 5], 11, RollKind::Natural));
        }
        _ => unreachable!(),
    }
    assert_eq!(table.last_net(), report_net);
    assert_eq!(table.last_net(), 100);
    match steps.last().unwrap_or_else(|| unreachable!()) {
        Step::Carried {
            book,
            locked,
            total_bet,
            ..
        } => {
            assert!(book.is_empty());
            assert!(locked.is_empty());
            assert_eq!(*total_bet, 0);
        }
        _ => unreachable!(),
    }
}

#[test]
fn a_pass_line_journey_through_a_point() {
    let wallet = wallet();
    let mut table = CrapsTable::new(wallet.clone());
    let opening = table.balance();
    assert_eq!(
        opening,
        100_000 + START,
        "genesis funds the player 1000.00; the test adds 1000.00"
    );
    chip(&mut table, 500);
    place(&mut table, "craps.pass", 1);
    chip(&mut table, 100);
    place(&mut table, "craps.field", 1);

    // Come-out 6: the point is set, the Pass is a locked contract, the Field lost.
    let steps = roll(&mut table, [2, 4]);
    assert_eq!(outcome_of(&steps), (RollKind::PointSet, Some(6)));
    assert_eq!(table.last_net(), -100);
    match steps.last().unwrap_or_else(|| unreachable!()) {
        Step::Carried {
            book,
            locked: l,
            total_bet,
            balance,
        } => {
            assert_eq!(book.get("craps.pass"), Some(&500));
            assert_eq!(*l, locked(&["craps.pass"]));
            assert_eq!(*total_bet, 500);
            assert_eq!(*balance, table.balance());
        }
        _ => unreachable!(),
    }
    assert_eq!(table.locked(), locked(&["craps.pass"]));

    // The contract cannot come down; clear keeps it.
    assert_eq!(
        refused_remove(&mut table, "craps.pass"),
        ("contract_locked".into(), LOCKED_CONTRACT.into())
    );
    cmd(&mut table, &GameCommand::Clear);
    assert_eq!(table.book().get("craps.pass"), Some(&500));
    assert_eq!(
        table.obligation().as_deref(),
        Some("Pass Line working on 6 — roll until it resolves")
    );

    // A deposit between rolls: the locked stake stays out of the balance.
    let before = table.balance();
    assert_eq!(before, opening - 100 - 500);
    wallet
        .economy_mut()
        .deposit(wallet.account(), Cents(2_000), TransferSource::External)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(table.balance(), before + 2_000);

    // Odds behind it; place 6 placed, pressed, then taken down; place 8 rides.
    chip(&mut table, 500);
    place(&mut table, "craps.pass.odds", 1);
    place(&mut table, "craps.win.6", 1);
    chip(&mut table, 100);
    place(&mut table, "craps.win.6", 1);
    assert_eq!(table.book().get("craps.win.6"), Some(&600));
    cmd(
        &mut table,
        &GameCommand::Remove {
            target: "craps.win.6".into(),
        },
    );
    assert_eq!(table.book().get("craps.win.6"), None);
    chip(&mut table, 500);
    place(&mut table, "craps.win.8", 1);
    chip(&mut table, 100);
    place(&mut table, "craps.win.8", 1);

    // 9: neutral. The odds book and the one-roll book are admitted; the place 8 leg is
    // undecided and settles at its stake.
    let steps = roll(&mut table, [4, 5]);
    assert_eq!(
        kinds(&steps).iter().filter(|k| **k == "accepted").count(),
        2
    );
    assert_eq!(outcome_of(&steps), (RollKind::Neutral, Some(6)));
    assert_eq!(table.last_net(), 0);
    assert_eq!(table.locked(), locked(&["craps.pass", "craps.pass.odds"]));
    assert_eq!(
        refused_remove(&mut table, "craps.pass.odds"),
        ("contract_locked".into(), LOCKED_ODDS.into())
    );
    assert_eq!(table.book().get("craps.win.8"), Some(&600));

    // 6 the hard way: the point is made; Pass and its odds settle under their own books.
    let steps = roll(&mut table, [3, 3]);
    assert_eq!(outcome_of(&steps), (RollKind::PointMade, None));
    let settled: Vec<(Vec<String>, i64)> = steps
        .iter()
        .filter_map(|s| match s {
            Step::Settled { targets, net, .. } => Some((targets.clone(), *net)),
            _ => None,
        })
        .collect();
    assert!(settled.contains(&(vec!["craps.pass".to_string()], 500)));
    // Take odds on 6 pay 6:5.
    assert!(settled.contains(&(vec!["craps.pass.odds".to_string()], 600)));
    assert_eq!(table.last_net(), 1100);
    assert!(table.locked().is_empty());
    assert_eq!(table.obligation(), None);
    // Place 8 rides on; nothing else is on the layout.
    assert_eq!(
        table.book().keys().cloned().collect::<Vec<_>>(),
        vec!["craps.win.8".to_string()]
    );
    assert_eq!(table.balance(), wallet.available().0 - 600);
    // Worked by hand: 2000.00 + 20.00 deposit - 1.00 Field + 5.00 Pass + 6.00 odds; the
    // place 8 rides as a reservation.
    assert_eq!(wallet.available().0, opening + 2_000 - 100 + 1_100);
    assert_eq!(table.balance(), 202_400);
}

#[test]
fn a_dark_contract_with_a_point_is_locked_too() {
    let mut table = CrapsTable::new(wallet());
    chip(&mut table, 500);
    place(&mut table, "craps.dont-pass", 1);
    roll(&mut table, [4, 4]);
    assert_eq!(table.locked(), locked(&["craps.dont-pass"]));
    let refused = table
        .command(&GameCommand::Remove {
            target: "craps.dont-pass".into(),
        })
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(refused.rule, "contract_locked");
    assert_eq!(
        table.obligation().as_deref(),
        Some("Don't Pass working on 8 — roll until it resolves")
    );
}

#[test]
fn a_travelled_come_is_carried_under_its_number() {
    let mut table = CrapsTable::new(wallet());
    chip(&mut table, 500);
    place(&mut table, "craps.pass", 1);
    roll(&mut table, [2, 2]);
    place(&mut table, "craps.come", 1);
    let steps = roll(&mut table, [5, 5]);
    let returns = match steps
        .iter()
        .find(|s| s.kind() == "outcome")
        .unwrap_or_else(|| unreachable!())
    {
        Step::Outcome { returns, .. } => returns.clone(),
        _ => unreachable!(),
    };
    let come = returns
        .iter()
        .find(|r| r.target == "craps.come")
        .unwrap_or_else(|| unreachable!());
    assert_eq!(come.kind, "travel");
    assert_eq!(come.travelled_to.as_deref(), Some("craps.come.10"));
    assert_eq!(table.locked(), locked(&["craps.pass", "craps.come.10"]));
    assert_eq!(
        table.obligation().as_deref(),
        Some("Pass Line on 4, Come on 10 — roll until they resolve")
    );
}

#[test]
fn a_roll_with_nothing_on_the_layout_is_refused() {
    let mut table = CrapsTable::new(wallet());
    match table.roll(|| [1, 1]) {
        Rolled::Refused(refusal) => assert_eq!(refusal.rule, "empty_book"),
        other => unreachable!("{other:?}"),
    }
}
