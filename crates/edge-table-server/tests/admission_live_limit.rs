//! An admission refusal keeps the economy's numeric live limit end to end (CM-41 review,
//! Codex finding P2 #2, taken into seam S4): the quote's admissibility, the `commit` reply,
//! the `refused` event and the economy journal's `Refused` envelope carry the same
//! `live_limit`. Played in process through [`TableServer::execute`] on the local ledger.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::events::EconomicEvent,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const GENESIS: i64 = 1_792_000_000;

#[test]
fn a_numeric_admission_refusal_carries_the_journals_live_limit_in_quote_reply_and_event() {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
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
    let mut run = |command: Command| server.execute("test", command).to_json();
    assert!(run(Command::OpenTable {
        game: "american-roulette".into()
    })["ok"]
        .is_object());
    // One 500.00 chip on a straight: within the balance and the table's limit, beyond the
    // house's single-bet limit at genesis (A1).
    assert!(run(Command::SelectChip { value: 50_000 })["ok"].is_object());
    let placed = run(Command::Place {
        target: "straight-17".into(),
        chips: 1,
    });
    assert!(placed["ok"].is_object(), "{placed}");

    let quoted = run(Command::Quote);
    let quote = &quoted["ok"]["quote"]["admissibility"]["refused"];
    let limit = quote["live_limit"].clone();
    assert!(limit.is_i64(), "the quote names a numeric limit: {quoted}");

    let committed = run(Command::Commit { quote_id: None });
    assert_eq!(committed["refused"]["rule"], quote["rule"], "{committed}");
    assert_eq!(committed["refused"]["live_limit"], limit, "{committed}");
    let refused: Vec<&Value> = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "refused")
        .collect();
    assert_eq!(refused.len(), 1, "{committed}");
    assert_eq!(refused[0]["live_limit"], limit, "{committed}");

    let journaled = journal
        .envelopes()
        .into_iter()
        .rev()
        .find_map(|envelope| match envelope.event {
            EconomicEvent::Refused(refused) => Some(refused),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("the economy journaled the refusal"));
    assert_eq!(
        journaled.live_limit.map(|cents| Value::from(cents.0)),
        Some(limit),
        "the journal's live limit"
    );
}
