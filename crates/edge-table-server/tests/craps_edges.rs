//! S21: Craps prices a book of one bet whole (its module quotes no target alone).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

/// One chip on `target` at a fresh table: the reply's served edges.
fn edges_at(target: &str) -> Value {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [21; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    server.execute(
        "test",
        Command::OpenTable {
            game: "craps".into(),
        },
    );
    let placed = server
        .execute(
            "test",
            Command::Place {
                target: target.into(),
                chips: 1,
            },
        )
        .to_json();
    // The tag stays on every later reply: a read, the book's quote, a tooltip.
    let read = server.execute("test", Command::State).to_json();
    assert_eq!(read["math"]["edges"], placed["math"]["edges"], "{read}");
    let quote = server.execute("test", Command::Quote).to_json();
    assert_eq!(quote["math"]["edges"], placed["math"]["edges"], "{quote}");
    let tip = server
        .execute(
            "test",
            Command::QuoteTarget {
                target: target.into(),
            },
        )
        .to_json();
    // The tooltip's tag, where the table answers a target alone, is the bet's price; a table
    // that does not still serves the tag beside the reply.
    if tip["ok"].is_object() {
        assert_eq!(
            tip["ok"]["target"]["edge"], placed["math"]["edges"][target],
            "{tip}"
        );
    }
    assert_eq!(tip["math"]["edges"], placed["math"]["edges"], "{tip}");
    placed["math"]["edges"].clone()
}

#[test]
fn each_bet_carries_its_price_from_the_rules() {
    // The module quotes no target alone: a book of one bet is priced whole; the pass line keeps
    // 7/495. A book of several carries no per-bet tag until the module quotes targets alone,
    // and none is guessed.
    assert_eq!(edges_at("craps.pass"), json!({"craps.pass": "1.41%"}));
}
