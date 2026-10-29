//! The Tie's house capacity gate is the ledger's (GW-04; grill Q41, Q122, Q173): on the local
//! ledger at genesis the Tie's target quote has a live maximum below one chip with the ledger's
//! rule and text, and the book holding it is refused at the commit with that rule; on a ledger
//! whose house has been given capacity above the gate the Tie is admitted. The module never
//! copies the gate: it is the economy's, read through the target path. Played in process through
//! [`TableServer::execute`].
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const GENESIS: i64 = 1_792_000_000;
const ONE: i64 = 100;
const DAY: i64 = 86_400;

fn server(donation: Option<i64>) -> (TableServer, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let mut ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    if let Some(amount) = donation {
        ledger = ledger
            .with_house_donation(Cents(amount))
            .unwrap_or_else(|e| unreachable!("donation: {e}"));
    }
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    (server, clock)
}

fn opened(server: &mut TableServer) {
    let open = server
        .execute(
            "test",
            Command::OpenTable {
                game: "golden-wealth-baccarat".into(),
            },
        )
        .to_json();
    assert!(open["ok"].is_object(), "{open}");
    let chip = server
        .execute("test", Command::SelectChip { value: ONE })
        .to_json();
    assert!(chip["ok"].is_object(), "{chip}");
}

fn tie_quote(server: &mut TableServer) -> Value {
    let reply = server
        .execute(
            "test",
            Command::QuoteTarget {
                target: "tie".into(),
            },
        )
        .to_json();
    reply["ok"]["target"].clone()
}

#[test]
fn at_genesis_the_tie_is_gated_by_the_ledger_and_its_book_is_refused_with_the_ledgers_rule() {
    let (mut server, _clock) = server(None);
    opened(&mut server);
    let tie = tie_quote(&mut server);
    let live = tie["live_maximum"]
        .as_i64()
        .expect("a numeric live maximum");
    assert!(
        live < ONE,
        "the Tie's live maximum is below one chip: {tie}"
    );
    let rule = tie["live_rule"].as_str().expect("a live rule").to_owned();
    // The ledger's rule, not one of the module's thirteen codes.
    for code in [
        "target_limit",
        "below_step",
        "insufficient_balance",
        "pair_late_shoe",
        "pair_dependent",
    ] {
        assert_ne!(rule, code, "{tie}");
    }
    let refused = &tie["admissibility"]["refused"];
    assert!(refused.is_object(), "adding a chip is not admitted: {tie}");
    // The ledger's own words travel unchanged (on the local ledger at genesis the binding
    // admission gate is the economy's single-book profit rule, A1).
    assert_eq!(refused["rule"], rule.as_str(), "{tie}");
    assert!(
        refused["reason"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "the ledger's own text: {tie}"
    );

    // The placement itself is the module's (within the static limit and the balance); the
    // book holding it is refused at the commit by the ledger, with the same rule.
    let placed = server
        .execute(
            "test",
            Command::Place {
                target: "tie".into(),
                chips: 1,
            },
        )
        .to_json();
    assert!(placed["ok"].is_object(), "{placed}");
    let committed = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    assert_eq!(
        committed["refused"]["rule"], refused["rule"],
        "the commit is refused with the ledger's rule: {committed}"
    );
    // The book stays and bets reopen.
    let state = server.execute("test", Command::State).to_json();
    assert_eq!(state["state"]["book"]["tie"], ONE, "{state}");
}

#[test]
fn with_house_capacity_above_the_gate_the_tie_is_admitted() {
    // The journeys' donation (`web/journeys/golden-wealth-baccarat/table.ts`), read after the
    // next daily close publishes the funded capital.
    let (mut server, clock) = server(Some(100_000_000_000_000));
    clock.advance(DAY + 1);
    opened(&mut server);
    let tie = tie_quote(&mut server);
    let live = tie["live_maximum"]
        .as_i64()
        .expect("a numeric live maximum");
    assert!(live >= ONE, "the Tie takes a chip: {tie}");
    assert_eq!(tie["admissibility"]["ok"], true, "{tie}");
    let placed = server
        .execute(
            "test",
            Command::Place {
                target: "tie".into(),
                chips: 1,
            },
        )
        .to_json();
    assert!(placed["ok"].is_object(), "{placed}");
    let committed = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    assert!(
        committed["ok"].is_object(),
        "the Tie's book is dealt: {committed}"
    );
}
