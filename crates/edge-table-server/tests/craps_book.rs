//! Craps' book model at a wallet seat: the shared command grammar over `DemoTable` and
//! `craps::economy::Seat`, with refusals as values and the locked set exactly
//! `Seat::is_locked ∪ Seat::odds_locked`.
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
use edge_table_server::{game::GameCommand, games::craps::book::CrapsTable};
use std::collections::{BTreeMap, BTreeSet};

fn wallet(cents: i64) -> Wallet {
    let mut economy =
        Economy::genesis(ScriptedClock::at(UnixTime(0))).unwrap_or_else(|e| unreachable!("{e:?}"));
    let player = economy.player();
    economy
        .deposit(player, Cents(cents), TransferSource::External)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    Wallet::new(economy)
}

fn chip(value: i64) -> GameCommand {
    GameCommand::SelectChip { value }
}
fn place(target: &str, chips: u32) -> GameCommand {
    GameCommand::Place {
        target: target.into(),
        chips,
    }
}
fn remove(target: &str) -> GameCommand {
    GameCommand::Remove {
        target: target.into(),
    }
}
fn book(pairs: &[(&str, i64)]) -> BTreeMap<String, i64> {
    pairs.iter().map(|(t, s)| ((*t).to_string(), *s)).collect()
}

#[test]
fn placing_pressing_and_taking_down_move_the_balance_view() {
    let mut table = CrapsTable::new(wallet(100_000));
    let start = table.balance();
    table
        .command(&chip(500))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table
        .command(&place("craps.pass", 1))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table
        .command(&place("craps.win.6", 2))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(
        table.book(),
        book(&[("craps.pass", 500), ("craps.win.6", 1000)])
    );
    assert_eq!(table.total_bet(), 1500);
    assert_eq!(table.balance(), start - 1500);
    // Press: place on the riding bet.
    table
        .command(&place("craps.win.6", 1))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(table.book()["craps.win.6"], 1500);
    // Take down: the whole removable wager.
    table
        .command(&remove("craps.win.6"))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(table.book(), book(&[("craps.pass", 500)]));
    assert_eq!(table.balance(), start - 500);
}

#[test]
fn table_rules_refuse_as_values() {
    let mut table = CrapsTable::new(wallet(100_000));
    let refused = table
        .command(&chip(300))
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(refused.rule, "chip_unavailable");
    let refused = table
        .command(&place("craps.come", 1))
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(refused.rule, "unavailable");
    assert_eq!(refused.reason, "Wait until a table point is on");
    let refused = table
        .command(&place("craps.nope", 1))
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(refused.rule, "unknown_target");
    let refused = table
        .command(&remove("craps.field"))
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(refused.rule, "nothing_on_target");
    let refused = table
        .command(&place("craps.pass.odds", 1))
        .err()
        .unwrap_or_else(|| unreachable!());
    assert_eq!(refused.rule, "unknown_target");
    assert!(table.book().is_empty());
    assert!(table.locked().is_empty());
}

#[test]
fn undo_double_clear_and_rebet_follow_the_rule_crate() {
    let mut table = CrapsTable::new(wallet(100_000));
    table
        .command(&chip(100))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table
        .command(&place("craps.field", 1))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table
        .command(&place("craps.win.8", 6))
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table
        .command(&GameCommand::Double)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(
        table.book(),
        book(&[("craps.field", 200), ("craps.win.8", 1200)])
    );
    table
        .command(&GameCommand::Undo)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(
        table.book(),
        book(&[("craps.field", 100), ("craps.win.8", 600)])
    );
    table
        .command(&GameCommand::Clear)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(table.book().is_empty());
    assert_eq!(
        table
            .command(&GameCommand::Rebet)
            .err()
            .unwrap_or_else(|| unreachable!())
            .rule,
        "nothing_to_repeat"
    );
    let _: BTreeSet<String> = table.locked();
}

#[test]
fn locked_refusal_texts_are_the_terminal_ones() {
    assert!(LOCKED_CONTRACT.contains("locked until it resolves"));
    assert!(LOCKED_ODDS.contains("locked with their contract"));
}
