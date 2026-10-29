//! S21: Baccarat prices each bet from its own rules (its module quotes targets alone), and the tooltip's tag is the same price.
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
            game: "baccarat".into(),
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
    let tip = server
        .execute(
            "test",
            Command::QuoteTarget {
                target: target.into(),
            },
        )
        .to_json();
    // The tooltip's tag (where the table answers it) is the same price as the bet's.
    if let (Some(edge), true) = (
        placed["math"]["edges"][target].as_str(),
        tip["ok"].is_object(),
    ) {
        assert_eq!(tip["ok"]["target"]["edge"], edge, "{tip}");
    }
    placed["math"]["edges"].clone()
}

#[test]
fn each_bet_carries_its_price_from_the_rules() {
    // The banker keeps 1.06% after its 5% commission, the player 1.24%.
    assert_eq!(edges_at("banker"), json!({"banker": "1.06%"}));
    assert_eq!(edges_at("player"), json!({"player": "1.24%"}));
}
