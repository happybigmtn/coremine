//! The paging regressions' table (MB-47): a Table Server on the development ledger with the
//! journeys' house donation, a caller's pages read to the head, and the seqs a command emitted.
#![allow(dead_code)]
use craps_terminal::economy::{clock::ScriptedClock, clock::UnixTime, units::Cents};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const T0: u64 = 1_792_000_000_000;

pub fn table(game: &str) -> TableServer {
    let economy = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(economy.clone(), [47; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(1_000_000_000)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "human".into(),
        },
        Box::new(economy),
    )
    .with_presentation_clock(Box::new(|| T0));
    let opened = call(
        &mut server,
        "test",
        Command::OpenTable { game: game.into() },
    );
    assert!(opened.get("ok").is_some(), "{opened}");
    server
}

pub fn call(server: &mut TableServer, caller: &str, command: Command) -> Value {
    server.execute(caller, command).to_json()
}

pub fn kinds(page: &[Value]) -> Vec<String> {
    page.iter()
        .map(|e| e["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The pages `caller` reads from its cursor until it reaches the head.
pub fn pages(server: &mut TableServer, caller: &str) -> Vec<Vec<Value>> {
    let mut read = Vec::new();
    for _ in 0..100 {
        let reply = call(server, caller, Command::Events { since: None });
        let page = reply["events"].as_array().cloned().unwrap_or_default();
        let done =
            page.last().and_then(|e| e["seq"].as_u64()) == reply["seq"].as_u64() || page.is_empty();
        read.push(page);
        if done {
            return read;
        }
    }
    unreachable!("the pages never reached the head")
}

/// The seqs a command emitted, from the reply to it read by a caller at the head.
pub fn emitted(server: &mut TableServer, command: Command) -> Vec<u64> {
    call(server, "test", Command::Events { since: None });
    let reply = call(server, "test", command);
    assert!(reply.get("ok").is_some(), "{reply}");
    reply["events"]
        .as_array()
        .map(|page| page.iter().filter_map(|e| e["seq"].as_u64()).collect())
        .unwrap_or_default()
}
