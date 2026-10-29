//! Craps' contract target IDs: fresh bets keep their roster ID, an established Pass keeps
//! `craps.pass`, a travelled Come is named by its number, identical contracts on one number
//! take an ordinal, and every contract's odds are `<contract>.odds`.
use craps_terminal::craps::demo::{Bet, DemoTable, Wager};
use edge_table_server::games::craps::contracts::{self, TargetRef};

fn wager(id: u64, bet: Bet, stake: i64, point: Option<u8>) -> Wager {
    Wager {
        id,
        bet,
        stake,
        odds: 0,
        point,
    }
}

fn table() -> DemoTable {
    let mut table = DemoTable::from_captured_state(
        10_000,
        Some(6),
        3,
        vec![
            wager(1, Bet::Pass, 500, Some(6)),
            wager(2, Bet::Come, 500, Some(9)),
            wager(4, Bet::Come, 200, Some(9)),
            wager(5, Bet::DontCome, 300, Some(9)),
            wager(7, Bet::Win(8), 600, None),
        ],
    )
    .unwrap_or_else(|e| unreachable!("{e:?}"));
    // A fresh Come is placed as a bet, never captured: it takes the next wager ID, 8.
    table
        .place(Bet::Come, 100)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table
}

#[test]
fn every_wager_on_the_layout_has_a_target_id() {
    let ids = contracts::target_ids(&table());
    let named: Vec<(u64, &str)> = ids.iter().map(|(id, t)| (*id, t.as_str())).collect();
    assert_eq!(
        named,
        vec![
            (1, "craps.pass"),
            (2, "craps.come.9"),
            (4, "craps.come.9.2"),
            (5, "craps.dont-come.9"),
            (7, "craps.win.8"),
            (8, "craps.come"),
        ]
    );
}

#[test]
fn targets_resolve_to_wagers_odds_or_fresh_bets() {
    let table = table();
    assert_eq!(
        contracts::resolve(&table, "craps.pass"),
        Some(TargetRef::Wager(1))
    );
    assert_eq!(
        contracts::resolve(&table, "craps.come.9.2"),
        Some(TargetRef::Wager(4))
    );
    assert_eq!(
        contracts::resolve(&table, "craps.come.9.2.odds"),
        Some(TargetRef::Odds(4))
    );
    assert_eq!(
        contracts::resolve(&table, "craps.pass.odds"),
        Some(TargetRef::Odds(1))
    );
    assert_eq!(
        contracts::resolve(&table, "craps.win.8"),
        Some(TargetRef::Wager(7))
    );
    assert_eq!(
        contracts::resolve(&table, "craps.win.6"),
        Some(TargetRef::Bet(Bet::Win(6)))
    );
    assert_eq!(
        contracts::resolve(&table, "craps.come"),
        Some(TargetRef::Wager(8))
    );
    // Odds only stand behind an established contract.
    assert_eq!(contracts::resolve(&table, "craps.come.odds"), None);
    assert_eq!(contracts::resolve(&table, "craps.win.8.odds"), None);
    assert_eq!(contracts::resolve(&table, "craps.come.5"), None);
    assert_eq!(contracts::resolve(&table, "craps.nope"), None);
}

#[test]
fn a_fresh_pass_before_the_point_is_the_same_target_as_after() {
    let mut table = DemoTable::default();
    table
        .place(Bet::Pass, 500)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(contracts::target_ids(&table)[&1], "craps.pass");
    table.roll([2, 4]).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(table.point, Some(6));
    assert_eq!(contracts::target_ids(&table)[&1], "craps.pass");
    assert_eq!(contracts::odds_target("craps.pass"), "craps.pass.odds");
}

#[test]
fn a_come_bet_is_renamed_by_the_number_it_travels_to() {
    let mut table = DemoTable::default();
    table
        .place(Bet::Pass, 500)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    table.roll([2, 4]).unwrap_or_else(|e| unreachable!("{e:?}"));
    table
        .place(Bet::Come, 500)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(contracts::target_ids(&table)[&2], "craps.come");
    table.roll([4, 5]).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(contracts::target_ids(&table)[&2], "craps.come.9");
}
