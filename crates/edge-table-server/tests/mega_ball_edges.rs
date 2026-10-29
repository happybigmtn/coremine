//! S21: Mega Ball prices a book of one bet whole (its module quotes no target alone), and the
//! tag stays on every later reply.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::json;

/// A house that can back a card's profit (the stock development house cannot: A1).
const DONATION: i64 = 1_000_000_000;

#[test]
fn a_card_carries_its_price_from_the_rules_on_every_reply() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [21; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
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
            game: "mega-ball".into(),
        },
    );
    server.execute("test", Command::SelectChip { value: 1 });
    let placed = server
        .execute(
            "test",
            Command::Place {
                target: "cards".into(),
                chips: 1,
            },
        )
        .to_json();
    // The purchase books one card, `card-1` (its book key); the tag is that card's.
    let edges = placed["math"]["edges"].clone();
    let edge = edges["card-1"].as_str().unwrap_or_default();
    assert!(edge.ends_with('%') && edge != "0.00%", "{placed}");
    for reply in [
        server.execute("test", Command::State).to_json(),
        server.execute("test", Command::Quote).to_json(),
        server.execute("test", Command::State).to_json(),
    ] {
        assert_eq!(reply["math"]["edges"], edges, "{reply}");
    }
    assert_eq!(edges, json!({"card-1": edge}));
}
