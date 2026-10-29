//! The Blackjack Main's quote reasons (CR-BJ6 §3, grill F24), moved from the shared
//! `quote_reasons.rs` into the game's slot (BJ-23) so that file names no game: the quote
//! reply carries the economy's own eligibility and unpriced codes rather than wording owned
//! by the shell.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Identity, TableServer},
    tools,
};
use serde_json::{json, Value};

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    )
}

fn call(server: &mut TableServer, tool: &str, args: &Value) -> Value {
    let command = tools::command(tool, args).unwrap_or_else(|e| unreachable!("{tool}: {e}"));
    server.execute("test", command).to_json()
}

fn quote_of(game: &str, target: &str) -> Value {
    let mut server = server();
    call(&mut server, "open_table", &json!({"game": game}));
    call(&mut server, "select_chip", &json!({"value": 100}));
    let placed = call(&mut server, "place", &json!({"target": target, "chips": 1}));
    assert!(placed.get("ok").is_some(), "{placed}");
    let reply = call(&mut server, "quote", &json!({}));
    reply["ok"]["quote"].clone()
}

/// Blackjack's Main is a policy estimate (ECONOMY §3.11, D25): no exact C, and the economy
/// names the unqualified decision policy as why it earns nothing.
#[test]
fn a_blackjack_main_quotes_the_economys_codes() {
    let quote = quote_of("blackjack", "hand-1.main");
    assert_eq!(quote["expected_cost"], "unpriced", "{quote}");
    assert_eq!(quote["unpriced"], "policy_estimate", "{quote}");
    assert_eq!(
        quote["eligibility"]["reason"], "decision_policy_unqualified",
        "{quote}"
    );
}
