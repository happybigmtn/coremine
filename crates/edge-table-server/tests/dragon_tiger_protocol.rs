//! Public card convention inherited from seam S3, exercised through commands.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

#[test]
fn cards_land_concealed_then_turn_in_dragon_tiger_order() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [45; 32])
        .unwrap_or_else(|error| unreachable!("ledger: {error}"));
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
        "open",
        Command::OpenTable {
            game: "dragon-tiger".into(),
        },
    );
    server.execute(
        "place",
        Command::Place {
            target: "dragon".into(),
            chips: 1,
        },
    );
    let reply = server
        .execute("commit", Command::Commit { quote_id: None })
        .to_json();
    let events = reply["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events: {reply}"));
    let cards: Vec<&Value> = events
        .iter()
        .filter(|event| event["kind"] == "dealt" || event["kind"] == "turned")
        .collect();
    assert_eq!(
        cards.len(),
        4,
        "S3 requires face-down landings and explicit turns: {reply}"
    );
    for (event, (kind, spot)) in cards.iter().zip([
        ("dealt", "dragon"),
        ("turned", "dragon"),
        ("dealt", "tiger"),
        ("turned", "tiger"),
    ]) {
        assert_eq!(event["kind"], kind);
        assert_eq!(event["spot"], spot);
        assert_eq!(event["index"], 0);
        assert_eq!(event["card"].is_null(), kind == "dealt");
    }
    let stamps: Vec<u64> = events
        .iter()
        .filter_map(|e| e["reveal_at"].as_u64())
        .collect();
    assert!(stamps.windows(2).all(|pair| pair[0] <= pair[1]));
    let outcome = events
        .iter()
        .find(|e| e["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("no public outcome: {reply}"));
    assert_eq!(outcome["outcome"]["dragon"], cards[1]["card"]);
    assert_eq!(outcome["outcome"]["tiger"], cards[3]["card"]);
}
