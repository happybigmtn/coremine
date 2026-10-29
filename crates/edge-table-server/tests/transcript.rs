//! The JSONL transcript through the core's interface: a local-ledger session replays to the
//! identical snapshot and journal, and the canonical journal keeps what happened while
//! dropping who, which transport and when.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{seed_digest, JournalHandle, LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
    transcript::{self, canonical_journal, Header, TranscriptError},
};
use serde_json::Value;

const GENESIS: i64 = 1_792_000_000;
const SEED: [u8; 32] = [7; 32];

struct Table {
    server: TableServer,
    clock: ScriptedClock,
    journal: JournalHandle,
}

fn table(seed: [u8; 32], genesis: i64, name: &str, label: &str) -> Table {
    let clock = ScriptedClock::at(UnixTime(genesis));
    let ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: name.into(),
            label: label.into(),
        },
        Box::new(clock.clone()),
    );
    Table {
        server,
        clock,
        journal,
    }
}

fn place(target: &str, chips: u32) -> Command {
    Command::Place {
        target: target.into(),
        chips,
    }
}

/// Five spins with a refusal among them, a few seconds apart, with reads in between.
fn play(table: &mut Table, caller: &str, chips_on_red: u32, reads: bool) {
    let step = |table: &mut Table, command: Command| {
        table.clock.advance(3);
        table.server.execute(caller, command);
        if reads {
            table.clock.advance(1);
            table.server.execute(caller, Command::State);
            table.server.execute(caller, Command::Quote);
        }
    };
    step(table, Command::ListTables);
    step(
        table,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    step(table, Command::SelectChip { value: 100 });
    for _ in 0..5 {
        step(table, place("straight-17", 1));
        step(table, place("red", chips_on_red));
        step(table, place("no-such-target", 1));
        step(table, Command::Commit { quote_id: None });
    }
}

fn jsonl(table: &Table) -> String {
    let header = Header::local(GENESIS, seed_digest(&SEED));
    let mut text = transcript::line(&header).unwrap_or_default();
    for record in table.server.transcript() {
        text.push_str(&transcript::line(record).unwrap_or_default());
    }
    text
}

#[test]
fn a_transcript_replays_to_an_identical_snapshot_and_journal() {
    let mut original = table(SEED, GENESIS, "dev", "agent");
    play(&mut original, "mcp-1", 2, true);
    let (header, records) =
        transcript::parse(&jsonl(&original)).unwrap_or_else(|e| unreachable!("parse: {e}"));
    assert_eq!(header.seed_digest, seed_digest(&SEED));
    assert!(records.len() > 60, "{} records", records.len());

    let mut replayed = table(SEED, header.genesis, "dev", "agent");
    transcript::replay(&records, &mut replayed.server, &replayed.clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(replayed.server.snapshot(), original.server.snapshot());
    assert_eq!(replayed.journal.envelopes(), original.journal.envelopes());
    assert_eq!(replayed.server.snapshot().history.len(), 5);
}

#[test]
fn a_replay_on_another_seed_diverges() {
    let mut original = table(SEED, GENESIS, "dev", "agent");
    play(&mut original, "mcp-1", 1, false);
    let (_, records) =
        transcript::parse(&jsonl(&original)).unwrap_or_else(|e| unreachable!("parse: {e}"));
    let mut other = table([8; 32], GENESIS, "dev", "agent");
    let diverged = transcript::replay(&records, &mut other.server, &other.clock);
    assert!(
        matches!(diverged, Err(TranscriptError::Diverged { .. })),
        "{diverged:?}"
    );
}

#[test]
fn a_foreign_header_is_refused() {
    let parsed = transcript::parse("{\"format\":\"edge-economy-log\",\"version\":2}\n");
    assert!(
        matches!(parsed, Err(TranscriptError::Malformed { line: 1, .. })),
        "{parsed:?}"
    );
}

fn keys(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, field) in map {
                out.push(key.clone());
                keys(field, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys(item, out)),
        _ => {}
    }
}

#[test]
fn canonicalisation_drops_identity_transport_and_time_and_keeps_what_happened() {
    let mut agent = table(SEED, GENESIS, "dev", "agent");
    play(&mut agent, "mcp-1", 1, true);
    let mut human = table(SEED, GENESIS + 600, "alice", "human");
    play(&mut human, "browser-7", 1, false);
    assert_ne!(agent.server.transcript(), human.server.transcript());
    let canonical = canonical_journal(agent.server.transcript());
    assert_eq!(canonical, canonical_journal(human.server.transcript()));

    let mut found = Vec::new();
    keys(&Value::Array(canonical.clone()), &mut found);
    for dropped in ["identity", "label", "caller", "time", "token", "session"] {
        assert!(!found.iter().any(|key| key == dropped), "{dropped} kept");
    }
    for kept in [
        "seq", "command", "kind", "book", "stake", "pocket", "returns", "net",
    ] {
        assert!(found.iter().any(|key| key == kept), "{kept} dropped");
    }
    let text = Value::Array(canonical).to_string();
    assert!(text.contains("straight-17"), "targets kept");
    assert!(!text.contains("\"quote\""), "reads are left out");
}

#[test]
fn canonicalisation_still_tells_a_different_amount_or_pocket_apart() {
    let mut one = table(SEED, GENESIS, "dev", "agent");
    play(&mut one, "mcp-1", 1, false);
    let mut more = table(SEED, GENESIS, "dev", "agent");
    play(&mut more, "mcp-1", 2, false);
    assert_ne!(
        canonical_journal(one.server.transcript()),
        canonical_journal(more.server.transcript())
    );
    let mut reseeded = table([9; 32], GENESIS, "dev", "agent");
    play(&mut reseeded, "mcp-1", 1, false);
    assert_ne!(
        canonical_journal(one.server.transcript()),
        canonical_journal(reseeded.server.transcript())
    );
}

#[test]
fn canonicalisation_renumbers_intents_by_order() {
    let mut table = table(SEED, GENESIS, "dev", "agent");
    play(&mut table, "mcp-1", 1, false);
    let canonical = canonical_journal(table.server.transcript());
    let intents: Vec<i64> = canonical
        .iter()
        .flat_map(|entry| entry["events"].as_array().cloned().unwrap_or_default())
        .filter(|event| event["kind"] == "committed")
        .filter_map(|event| event["intent"].as_i64())
        .collect();
    assert_eq!(intents, [1, 2, 3, 4, 5]);
}

#[test]
fn favourites_and_statistics_replay_with_the_session() {
    let mut original = table(SEED, GENESIS, "dev", "human");
    play(&mut original, "ws-1", 1, false);
    let run = |table: &mut Table, command: Command| {
        table.clock.advance(2);
        table.server.execute("ws-1", command)
    };
    run(&mut original, place("dozen-3", 2));
    run(
        &mut original,
        Command::SaveFavourite {
            name: Some("Third dozen".into()),
        },
    );
    run(&mut original, Command::Clear);
    run(&mut original, Command::SaveFavourite { name: None });
    run(&mut original, Command::PlaceFavourite { id: "f1".into() });
    run(&mut original, Command::DeleteFavourite { id: "f2".into() });
    run(&mut original, Command::Statistics { window: 50 });
    let listed = run(&mut original, Command::Favourites);
    let (_, records) =
        transcript::parse(&jsonl(&original)).unwrap_or_else(|e| unreachable!("parse: {e}"));

    let mut replayed = table(SEED, GENESIS, "dev", "human");
    transcript::replay(&records, &mut replayed.server, &replayed.clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(replayed.server.snapshot(), original.server.snapshot());
    let relisted = replayed.server.execute("ws-1", Command::Favourites);
    assert_eq!(relisted.outcome, listed.outcome);
    let journal = canonical_journal(&records);
    assert!(
        journal
            .iter()
            .any(|entry| entry["command"]["save_favourite"].is_object()),
        "saving is in the canonical journal"
    );
    assert!(
        !journal
            .iter()
            .any(|entry| entry["command"].get("statistics").is_some()),
        "reads are not"
    );
}

// MB-61 (codex-0b139d6d #3): a fault-hook run's acceptance/settlement split depends on a
// journey's out-of-band fault file, which a transcript does not record, so such a transcript
// is not replayable. Replaying it through its header is refused by name instead of diverging.
#[test]
fn a_fault_hook_transcript_is_refused_by_name_not_replayed_into_a_divergence() {
    let mut original = table(SEED, GENESIS, "dev", "agent");
    play(&mut original, "mcp-1", 1, false);
    let header = Header {
        fault_hook: true,
        ..Header::local(GENESIS, seed_digest(&SEED))
    };
    let mut text = transcript::line(&header).unwrap_or_default();
    for record in original.server.transcript() {
        text.push_str(&transcript::line(record).unwrap_or_default());
    }
    let (header, records) = transcript::parse(&text).unwrap_or_else(|e| unreachable!("{e}"));
    let mut fresh = table(SEED, header.genesis, "dev", "agent");
    let refused = transcript::replay_transcript(&header, &records, &mut fresh.server, &fresh.clock);
    assert_eq!(
        refused,
        Err(TranscriptError::NotReplayable {
            reason: "fault hook".into()
        })
    );
    assert!(fresh.server.transcript().is_empty(), "nothing is executed");
}

#[test]
fn a_plain_transcript_replays_through_its_header() {
    let mut original = table(SEED, GENESIS, "dev", "agent");
    play(&mut original, "mcp-1", 1, false);
    let (header, records) =
        transcript::parse(&jsonl(&original)).unwrap_or_else(|e| unreachable!("{e}"));
    let mut fresh = table(SEED, header.genesis, "dev", "agent");
    assert_eq!(
        transcript::replay_transcript(&header, &records, &mut fresh.server, &fresh.clock),
        Ok(())
    );
    assert_eq!(fresh.server.snapshot(), original.server.snapshot());
}

/// MB-68 (Codex 44de6fc5): a recovery's `recovered_book_id` is a backend handle like `book_id`,
/// renumbered through the same map, so equivalent held/recovered journals compare equal.
#[expect(
    clippy::expect_used,
    reason = "a test fixture: a malformed literal record should fail loudly"
)]
fn recovery_journal(accepted: &str, recovered: &str) -> Vec<Value> {
    let base = |n: u64, command: Value, events: Value| {
        serde_json::json!({
            "n": n, "time": 0, "identity": "i", "label": "human", "session": "i", "caller": "c",
            "command": command, "outcome": {"ok": {}}, "events": events,
        })
    };
    let records: Vec<transcript::Record> = [
        base(
            1,
            serde_json::json!({"commit": {"quote_id": null}}),
            serde_json::json!([{ "v": 2, "seq": 1, "kind": "accepted", "intent": 1, "book_id": accepted,
                "quote_id": "q", "stake": 50, "fees": 0, "expected_cost": "0", "credit": "0", "run": null }]),
        ),
        base(
            2,
            serde_json::json!({"open_table": {"game": "american-roulette"}}),
            serde_json::json!([{ "v": 2, "seq": 2, "kind": "outcome_determined", "intent": 1,
                "outcome": {}, "returns": {}, "reveal_at": 5, "reveal_from": 1,
                "recovered_rate": "turbo", "recovered_book_id": recovered }]),
        ),
    ]
    .into_iter()
    .map(|record| serde_json::from_value(record).expect("a record"))
    .collect();
    canonical_journal(&records)
}

#[test]
fn recovery_book_handles_are_canonical_and_still_name_the_accepted_book() {
    assert_eq!(
        recovery_journal("book-a", "book-a"),
        recovery_journal("book-z", "book-z")
    );
    assert_ne!(
        recovery_journal("book-a", "book-a"),
        recovery_journal("book-a", "book-other")
    );
}
