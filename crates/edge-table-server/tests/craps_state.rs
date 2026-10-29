//! Craps' public game state and the JSON form of a roll's steps.
use craps_terminal::economy::{
    adapter::Wallet,
    clock::{ScriptedClock, UnixTime},
    owner::Economy,
};
use edge_table_server::{
    game::GameCommand,
    games::craps::{book::CrapsTable, roll::Rolled},
};
use serde_json::json;

fn table() -> CrapsTable {
    CrapsTable::new(Wallet::new(
        Economy::genesis(ScriptedClock::at(UnixTime(0))).unwrap_or_else(|e| unreachable!("{e:?}")),
    ))
}
fn run(table: &mut CrapsTable, commands: &[GameCommand]) {
    for c in commands {
        table.command(c).unwrap_or_else(|e| unreachable!("{e:?}"));
    }
}
fn place(target: &str) -> GameCommand {
    GameCommand::Place {
        target: target.into(),
        chips: 1,
    }
}

#[test]
fn the_come_out_state_dims_come_and_shows_no_contracts() {
    let mut t = table();
    run(
        &mut t,
        &[GameCommand::SelectChip { value: 500 }, place("craps.pass")],
    );
    let state = serde_json::to_value(t.game_state()).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(state["point"], json!(null));
    assert_eq!(state["contracts"], json!([]));
    assert_eq!(
        state["unavailable"]["craps.come"],
        json!("Wait until a table point is on")
    );
    assert_eq!(
        state["unavailable"]["craps.dont-come"],
        json!("Wait until a table point is on")
    );
    assert!(state["unavailable"].get("craps.pass").is_none());
    // Pass 5.00 on the come-out: 7 and 11 win 5.00, 2, 3 and 12 lose it, points travel.
    assert_eq!(state["numbers"]["7"], json!(500));
    assert_eq!(state["numbers"]["11"], json!(500));
    assert_eq!(state["numbers"]["3"], json!(-500));
    assert_eq!(state["numbers"]["6"], json!(0));
    assert_eq!(
        state["toggles"],
        json!({"off_next_roll": false, "off_come_out": false, "keep_winners": false})
    );
}

#[test]
fn a_point_on_state_lists_the_contract_and_its_odds() {
    let mut t = table();
    run(
        &mut t,
        &[GameCommand::SelectChip { value: 500 }, place("craps.pass")],
    );
    assert!(matches!(t.roll(|| [6, 4]), Rolled::Drawn(_)));
    run(
        &mut t,
        &[
            GameCommand::SelectChip { value: 200 },
            place("craps.pass.odds"),
        ],
    );
    let state = serde_json::to_value(t.game_state()).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(state["point"], json!(10));
    assert_eq!(state["rolls"], json!(1));
    assert_eq!(state["history"], json!([[6, 4]]));
    assert_eq!(
        state["unavailable"]["craps.pass"],
        json!("Wait for the come-out roll")
    );
    assert_eq!(
        state["contracts"],
        json!([{
            "target": "craps.pass", "bet": "craps.pass", "stake": 500, "point": 10,
            "working": true, "locked": true,
            "odds": {"target": "craps.pass.odds", "placed": 200, "max": 500, "ratio": "2:1", "locked": false}
        }])
    );
    // Odds not yet accepted can come down; the contract cannot.
    t.command(&GameCommand::Remove {
        target: "craps.pass.odds".into(),
    })
    .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(
        t.locked().into_iter().collect::<Vec<_>>(),
        vec!["craps.pass".to_string()]
    );
}

#[test]
fn steps_serialize_as_tagged_plain_data() {
    let mut t = table();
    run(
        &mut t,
        &[GameCommand::SelectChip { value: 100 }, place("craps.field")],
    );
    let Rolled::Drawn(report) = t.roll(|| [1, 1]) else {
        unreachable!("not drawn")
    };
    let steps = serde_json::to_value(&report.steps).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(steps[0]["step"], json!("accepted"));
    assert_eq!(steps[0]["targets"], json!(["craps.field"]));
    assert_eq!(steps[1]["step"], json!("outcome"));
    assert_eq!(steps[1]["kind"], json!("craps"));
    // Field pays double on 2.
    assert_eq!(
        steps[1]["returns"][0],
        json!({
            "target": "craps.field", "kind": "win", "stake": 100, "odds": 0, "gross_return": 300, "net": 200
        })
    );
    assert_eq!(steps[2]["step"], json!("settled"));
    assert_eq!(steps[2]["net"], json!(200));
    assert_eq!(
        steps
            .as_array()
            .unwrap_or_else(|| unreachable!())
            .last()
            .unwrap_or_else(|| unreachable!())["step"],
        json!("carried")
    );
    assert_eq!(report.last_net, 200);
}

#[test]
fn the_state_names_the_obligation_while_a_contract_is_on() {
    let mut t = table();
    run(
        &mut t,
        &[GameCommand::SelectChip { value: 500 }, place("craps.pass")],
    );
    let come_out = serde_json::to_value(t.game_state()).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(come_out["obligation"], json!(null));
    assert!(matches!(t.roll(|| [6, 4]), Rolled::Drawn(_)));
    let point_on = serde_json::to_value(t.game_state()).unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(
        point_on["obligation"],
        json!("Pass Line working on 10 — roll until it resolves")
    );
    assert_eq!(point_on["obligation"], json!(t.obligation()));
}
