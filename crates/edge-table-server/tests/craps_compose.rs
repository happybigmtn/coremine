//! CR-03: composing any Craps book at the book model: the total bundles of My Numbers (one
//! edit, one undo, all or nothing), the roster artifact's own `bundles` section, the game
//! state's `bundles` and `numbers`, and the odds and take-down edits around them.
use craps_terminal::{
    craps::demo::{Bet, DemoTable},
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
    games::craps::{book::CrapsTable, roll::Rolled, roster},
};
use serde_json::json;

fn table() -> CrapsTable {
    let mut economy =
        Economy::genesis(ScriptedClock::at(UnixTime(0))).unwrap_or_else(|e| unreachable!("{e:?}"));
    let player = economy.player();
    economy
        .deposit(player, Cents(1_000_000), TransferSource::External)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    CrapsTable::new(Wallet::new(economy))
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
fn ok(table: &mut CrapsTable, command: &GameCommand) {
    table
        .command(command)
        .unwrap_or_else(|e| unreachable!("{command:?}: {e:?}"));
}

#[test]
fn the_roster_declares_a_bundle_per_total_apart_from_the_wagers() {
    let artifact = roster::artifact();
    assert_eq!(artifact.targets.len(), 28);
    let ids: Vec<&str> = artifact.bundles.iter().map(|b| b.id.as_str()).collect();
    let expected: Vec<String> = (2..=12).map(|n| format!("craps.total.{n}")).collect();
    assert_eq!(ids, expected.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(
        artifact.targets.iter().all(|t| !t.id.starts_with("craps.total.")),
        "a bundle is not a wager"
    );
    assert_eq!(roster::bundle("craps.total.9"), Some(9));
    assert_eq!(roster::bundle("craps.total.13"), None);
    assert_eq!(roster::bundle("craps.pass"), None);
}

#[test]
fn the_state_bundles_each_total_as_number_bets_does_for_the_phase() {
    let mut t = table();
    let state = serde_json::to_value(t.game_state()).unwrap_or_default();
    assert_eq!(state["bundles"]["6"], json!(["craps.win.6", "craps.hardway.6"]));
    assert_eq!(state["bundles"]["5"], json!(["craps.win.5"]));
    assert_eq!(
        state["bundles"]["2"],
        json!(["craps.field", "craps.two", "craps.craps", "craps.ce", "craps.dont-pass"])
    );
    assert_eq!(state["bundles"].as_object().map(|o| o.len()), Some(11));
    // With a point on, the line spots a total touches are the Come and Don't Come bars.
    ok(&mut t, &chip(500));
    ok(&mut t, &place("craps.pass", 1));
    assert!(matches!(t.roll(|| [3, 3]), Rolled::Drawn(_)));
    let state = serde_json::to_value(t.game_state()).unwrap_or_default();
    let two = state["bundles"]["2"].as_array().cloned().unwrap_or_default();
    assert!(two.contains(&json!("craps.dont-come")), "{two:?}");
    assert!(!two.contains(&json!("craps.dont-pass")), "{two:?}");
}

#[test]
fn a_total_bundle_is_one_edit_that_one_undo_removes() {
    let mut t = table();
    ok(&mut t, &chip(500));
    ok(&mut t, &place("craps.total.6", 1));
    let book = t.book();
    assert_eq!(book.get("craps.win.6"), Some(&500));
    assert_eq!(book.get("craps.hardway.6"), Some(&500));
    assert_eq!(book.len(), 2);
    ok(&mut t, &GameCommand::Undo);
    assert!(t.book().is_empty(), "{:?}", t.book());
}

#[test]
fn a_bundle_one_spot_cannot_take_is_refused_whole_and_changes_nothing() {
    let mut t = table();
    ok(&mut t, &chip(500));
    // 250 chips of 5.00 fit Place to Win 6 (limit 5000.00) but not the 6 Hard Way (1000.00):
    // the first spot's placement is rolled back with the second's refusal.
    let refusal = t
        .command(&place("craps.total.6", 250))
        .expect_err("the hardway limit refuses the whole bundle");
    assert_eq!(refusal.rule, "target_limit", "{refusal:?}");
    assert!(t.book().is_empty(), "nothing changed: {:?}", t.book());
    // And no undo step was left behind.
    let nothing = t.command(&GameCommand::Undo).expect_err("nothing to undo");
    assert_eq!(nothing.rule, "nothing_to_undo", "{nothing:?}");
}

#[test]
fn a_bundle_is_not_removable_as_a_wager() {
    let mut t = table();
    ok(&mut t, &chip(500));
    ok(&mut t, &place("craps.total.5", 1));
    let refusal = t
        .command(&GameCommand::Remove {
            target: "craps.total.5".into(),
        })
        .expect_err("a bundle is not a wager");
    assert_eq!(refusal.rule, "nothing_on_target", "{refusal:?}");
    assert_eq!(t.book().get("craps.win.5"), Some(&500));
}

#[test]
fn bundles_use_the_rule_crates_spots() {
    // The bundle equals `number_bets` for every total, so the browser and agents never
    // restate the rule.
    let demo = DemoTable::default();
    let t = table();
    let state = serde_json::to_value(t.game_state()).unwrap_or_default();
    for n in 2..=12_u8 {
        let want: Vec<String> = craps_terminal::craps::app::number_bets(n, demo.point, false)
            .into_iter()
            .map(Bet::target_id)
            .collect();
        assert_eq!(state["bundles"][n.to_string()], json!(want), "total {n}");
    }
}
