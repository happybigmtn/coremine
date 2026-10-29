//! LJ-02 decision eligibility comes from the Rust table, with the wallet's balance and room.
use craps_terminal::blackjack::rules::{Bet, Decision, Phase, Table};
use edge_table_server::games::lightning_blackjack::{
    book::configured,
    offers::{self, Action},
};

fn deciding(wanted: impl Fn(&Table) -> bool) -> Table {
    for seed in 0..10_000 {
        let (mut table, _) = configured(seed);
        table.balance = 1_000_000;
        table
            .place(0, Bet::Main, 100)
            .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
        table
            .deal()
            .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
        table
            .reveal_opening()
            .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
        if wanted(&table) {
            return table;
        }
    }
    unreachable!("no seed supplied the requested decision");
}

#[test]
fn six_actions_are_the_native_decisions_and_keys() {
    let rows = [
        ("hit", 'h', Decision::Hit),
        ("stand", 's', Decision::Stand),
        ("double", 'd', Decision::Double),
        ("split", 'p', Decision::Split),
        ("insurance", 'y', Decision::Insure),
        ("no_insurance", 'n', Decision::DeclineInsurance),
    ];
    let actions = Action::table_actions();
    assert_eq!(actions.len(), rows.len());
    for (row, (word, key, decision)) in actions.iter().zip(rows) {
        assert_eq!(row.id, word);
        assert_eq!(row.key, key);
        let action =
            Action::from_word(word).unwrap_or_else(|| unreachable!("required fixture field"));
        assert_eq!(action.word(), word);
        assert_eq!(action.decision(), decision);
    }
    assert!(Action::from_word("cash_out").is_none());
}

#[test]
fn wallet_balance_and_priced_room_disable_paid_decisions_without_changing_table() {
    let mut table = deciding(|table| table.phase == Phase::Player);
    let funded = offers::offers(&mut table, 1_000);
    assert!(funded
        .iter()
        .any(|offer| offer.action == "double" && offer.unavailable.is_none()));
    let balance = table.balance;
    let limited = offers::offers(&mut table, 99);
    let double = limited
        .iter()
        .find(|offer| offer.action == "double")
        .unwrap_or_else(|| unreachable!("required fixture field"));
    assert_eq!(double.stake, Some(100));
    assert_eq!(double.room, Some(99));
    assert!(double.unavailable.is_some());
    assert_eq!(table.balance, balance);
    table.balance = 99;
    let poor = offers::offers(&mut table, 1_000);
    assert!(poor
        .iter()
        .find(|offer| offer.action == "double")
        .unwrap_or_else(|| unreachable!("required fixture field"))
        .unavailable
        .is_some());
    assert!(poor
        .iter()
        .find(|offer| offer.action == "hit")
        .unwrap_or_else(|| unreachable!("required fixture field"))
        .unavailable
        .is_none());
    assert_eq!(table.balance, 99);
    // A mid-hand deposit funds the generic economy fallback's next revision.
    table.balance = 100;
    assert!(offers::offers(&mut table, 1_000)
        .iter()
        .find(|offer| offer.action == "double")
        .unwrap_or_else(|| unreachable!("required fixture field"))
        .unavailable
        .is_none());
}

#[test]
fn split_targets_keep_creation_numbers_and_rule_refusals_are_published() {
    let mut table = deciding(|table| {
        table.phase == Phase::Player
            && table.can_decide(Decision::Split).is_ok()
            && (2..=9).contains(&table.seats[0].hands[0].cards[0].rank)
    });
    let initial = offers::offers(&mut table, 1_000);
    assert!(initial
        .iter()
        .all(|offer| offer.target.as_deref() == Some("hand-1/1")));
    table
        .decide(Decision::Split)
        .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
    assert_eq!(table.phase, Phase::Player);
    let offered = offers::offers(&mut table, 1_000);
    assert!(!offered
        .iter()
        .any(|offer| offer.action == "double" || offer.action == "split"));
    let unavailable = offers::unavailable(&mut table, 1_000);
    assert!(unavailable["double"].is_string());
    assert!(unavailable["split"].is_string());
    table
        .decide(Decision::Stand)
        .unwrap_or_else(|error| unreachable!("fixture rule call: {error}"));
    assert_eq!(table.phase, Phase::Player);
    assert!(offers::offers(&mut table, 1_000)
        .iter()
        .all(|offer| offer.target.as_deref() == Some("hand-1/2")));
}

#[test]
fn insurance_is_table_wide_and_no_other_actions_are_offered() {
    let mut table = deciding(|table| table.phase == Phase::Insurance);
    let offered = offers::offers(&mut table, 1_000);
    assert_eq!(
        offered
            .iter()
            .map(|offer| offer.action.as_str())
            .collect::<Vec<_>>(),
        ["insurance", "no_insurance"]
    );
    assert!(offered.iter().all(|offer| offer.target.is_none()));
    assert_eq!(offered[0].stake, Some(50));
    assert_eq!(offered[0].room, Some(1_000));
    table.balance = 49;
    assert!(offers::offers(&mut table, 1_000)[0].unavailable.is_some());
}
