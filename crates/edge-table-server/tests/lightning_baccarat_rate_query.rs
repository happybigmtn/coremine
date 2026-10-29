//! LB-CX10 (Codex e4584d6f finding 1; CR-LB13): a rate-capability query never changes the
//! table's rate. The core lists a table's supported rates by asking `has_rate` of each; the
//! rate a coup plays at is the one the core stamps on it (`play_round`), chosen only by the
//! player's `set_rate`.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const GAME: &str = "lightning-baccarat";

fn server(seed: u8) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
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

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

fn open(server: &mut TableServer) {
    let opened = run(server, Command::OpenTable { game: GAME.into() });
    assert!(opened["ok"].is_object(), "{opened}");
}

/// One coup, and the offsets after its Commit of every stamped step, with the Commit's rate.
fn coup(server: &mut TableServer) -> (Rate, Vec<u64>) {
    let placed = run(
        server,
        Command::Place {
            target: "player".into(),
            chips: 1,
        },
    );
    assert!(placed["ok"].is_object(), "{placed}");
    let reply = run(server, Command::Commit { quote_id: None });
    let events = reply["events"].as_array().cloned().unwrap_or_default();
    let committed = events
        .iter()
        .find(|e| e["kind"] == "committed")
        .unwrap_or_else(|| unreachable!("{reply}"));
    let at = committed["at"].as_u64().unwrap_or_default();
    let rate =
        serde_json::from_value(committed["rate"].clone()).unwrap_or_else(|e| unreachable!("{e}"));
    // The Result's stamp: Normal's is past 6 s, Turbo's well inside it.
    let offsets = events
        .iter()
        .filter(|e| e["kind"] == "outcome_determined")
        .filter_map(|e| e["reveal_at"].as_u64())
        .map(|r| r - at)
        .collect();
    (rate, offsets)
}

fn last_offset(server: &mut TableServer) -> (Rate, u64) {
    let (rate, offsets) = coup(server);
    (rate, offsets.into_iter().max().unwrap_or_default())
}

#[test]
fn opening_the_table_and_listing_its_rates_leaves_normal() {
    let mut s = server(5);
    open(&mut s);
    assert_eq!(s.snapshot().rate, Rate::Normal);
    let (rate, normal) = last_offset(&mut s);
    assert_eq!(rate, Rate::Normal);
    // The same seed's first coup at Turbo is shorter; the opening coup is not.
    let mut t = server(5);
    open(&mut t);
    run(&mut t, Command::SetRate { rate: Rate::Turbo });
    let (rate, turbo) = last_offset(&mut t);
    assert_eq!(rate, Rate::Turbo);
    assert!(normal > 6_000 && turbo < normal, "{turbo} < {normal}");
}

#[test]
fn no_capability_query_changes_the_rate_in_any_order_or_count() {
    // Every opening asks `has_rate` of each rate, and `set_rate` asks it again; none of them
    // moves a Normal session, however many times the table is reopened.
    let mut s = server(11);
    for _ in 0..4 {
        open(&mut s);
        assert_eq!(s.snapshot().rate, Rate::Normal);
        assert_eq!(
            run(&mut s, Command::SetRate { rate: Rate::Normal })["ok"]["rate"],
            "normal"
        );
        let refused = run(&mut s, Command::SetRate { rate: Rate::Ultra });
        assert_eq!(refused["refused"]["rule"], "rate_unavailable", "{refused}");
    }
    // The last query of the last opening was Turbo's (it lists Normal, Turbo, Ultra).
    open(&mut s);
    let (_, result) = last_offset(&mut s);
    assert!(
        result > 6_000,
        "Normal's Result stamp, not Turbo's: {result}"
    );
}

#[test]
fn a_chosen_rate_is_carried_through_queries_and_a_reopen_and_returns_to_normal() {
    let mut s = server(9);
    open(&mut s);
    let (_, normal) = last_offset(&mut s);
    assert_eq!(
        run(&mut s, Command::SetRate { rate: Rate::Turbo })["ok"]["rate"],
        "turbo"
    );
    let (rate, turbo) = last_offset(&mut s);
    assert_eq!(rate, Rate::Turbo);
    assert!(turbo < normal);
    // A capability query after the choice (the core lists rates when a table opens) keeps Turbo,
    // and so does a reopen, which carries the session's rate to the new table.
    open(&mut s);
    assert_eq!(s.snapshot().rate, Rate::Turbo);
    let (rate, again) = last_offset(&mut s);
    assert_eq!(rate, Rate::Turbo);
    assert!(again < normal, "{again}");
    // Back to Normal.
    assert_eq!(
        run(&mut s, Command::SetRate { rate: Rate::Normal })["ok"]["rate"],
        "normal"
    );
    let (rate, back) = last_offset(&mut s);
    assert_eq!(rate, Rate::Normal);
    assert!(back > turbo);
}
