//! The commit path of this table (LB-02 with LB-CX, Codex 8a12379a), through the Table
//! Server's own interface on the local ledger:
//! - (a) a coup the economy accepts and then cannot settle (forced with ticket DT-02's
//!   `Trip` clock) reports its cards and outcome and a `credited` with no `settled`; its round
//!   enters the history once; the next commit settles the owed return first, or is refused
//!   `payable_owed` with the book kept while it cannot; balances match the economy's;
//! - (b) after a commit the served snapshot clears the charges and the newest history outcome
//!   holds the whole coup (charged, arcs, charges): what a reload can see (ADR LB-0001);
//! - (c) the four opening cards land face down P1, B1, P2, B2, then turn P1, P2, B1, B2, a third
//!   card lands and then turns, each sequence non-decreasing, no face before its `turned`.
use craps_terminal::economy::clock::{Clock, UnixTime};
use craps_terminal::economy::journal::events::EconomicEvent;
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

const GAME: &str = "lightning-baccarat";
const NOW: i64 = 1_792_000_000;
const SEED: [u8; 32] = [0x2b; 32];

/// Economic time that, once armed, reads three days earlier after `after` further reads, so
/// the economy accepts a book and then cannot settle it (a forced `Unsettled`, after DT-02).
#[derive(Clone)]
struct Trip {
    armed: Arc<AtomicBool>,
    reads: Arc<AtomicUsize>,
    after: Arc<AtomicUsize>,
}

impl Trip {
    fn new() -> Self {
        Self {
            armed: Arc::new(AtomicBool::new(false)),
            reads: Arc::new(AtomicUsize::new(0)),
            after: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn arm(&self, after: usize) {
        self.reads.store(0, Ordering::SeqCst);
        self.after.store(after, Ordering::SeqCst);
        self.armed.store(true, Ordering::SeqCst);
    }

    fn disarm(&self) {
        self.armed.store(false, Ordering::SeqCst);
    }
}

impl Clock for Trip {
    fn now(&self) -> UnixTime {
        if self.armed.load(Ordering::SeqCst)
            && self.reads.fetch_add(1, Ordering::SeqCst) >= self.after.load(Ordering::SeqCst)
        {
            UnixTime(NOW - 3 * 86_400)
        } else {
            UnixTime(NOW)
        }
    }
}

struct Fixture {
    server: TableServer,
    journal: JournalHandle,
    clock: Trip,
}

fn fixture() -> Fixture {
    let clock = Trip::new();
    let ledger = LocalLedger::development(clock.clone(), SEED)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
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
    Fixture {
        server,
        journal,
        clock,
    }
}

/// Runs `command` and checks the fold of the whole stream against the served snapshot.
fn run(t: &mut Fixture, command: Command) -> Value {
    let reply = t.server.execute("test", command).to_json();
    let all = t
        .server
        .execute("test", Command::Events { since: Some(0) })
        .to_json();
    let events: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
        .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        serde_json::to_value(t.server.snapshot()).unwrap_or_default(),
        "the fold equals the served snapshot"
    );
    reply
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// How many books the economy has accepted.
fn accepted(t: &Fixture) -> usize {
    t.journal
        .envelopes()
        .iter()
        .filter(|envelope| matches!(envelope.event, EconomicEvent::Accepted(_)))
        .count()
}

fn available(t: &mut Fixture) -> i64 {
    let reply = t.server.execute("test", Command::Account).to_json();
    reply["ok"]["account"]["available"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("account: {reply}"))
}

/// Opens the table and places Player and Player Pair at 1.00.
fn book(t: &mut Fixture) {
    run(t, Command::OpenTable { game: GAME.into() });
    place(t);
}

fn place(t: &mut Fixture) {
    for target in ["player", "player_pair"] {
        let placed = run(
            t,
            Command::Place {
                target: target.into(),
                chips: 1,
            },
        );
        assert!(placed["ok"].is_object(), "{placed}");
    }
}

fn commit(t: &mut Fixture) -> Value {
    run(t, Command::Commit { quote_id: None })
}

/// Locates the clock boundary from what is observable (accepted, dealt, not settled), so the
/// fault stays at the same economic seam if unrelated reads are added.
fn unsettled() -> (Fixture, Value) {
    for reads in 0..40 {
        let mut t = fixture();
        book(&mut t);
        t.clock.arm(reads);
        let drawn = commit(&mut t);
        let kinds = kinds(&drawn);
        if kinds.iter().any(|k| k == "accepted")
            && kinds.iter().any(|k| k == "outcome_determined")
            && !kinds.iter().any(|k| k == "settled")
        {
            return (t, drawn);
        }
    }
    unreachable!("no clock boundary produced an accepted, dealt, unsettled coup")
}

#[test]
fn an_unsettled_coup_reveals_its_cards_but_claims_no_settlement_and_the_owed_return_is_paid_first()
{
    let (mut t, drawn) = unsettled();
    let kinds = kinds(&drawn);
    for kind in [
        "committed",
        "accepted",
        "game_state",
        "dealt",
        "turned",
        "outcome_determined",
        "credited",
    ] {
        assert!(kinds.iter().any(|k| k == kind), "{kind}: {drawn}");
    }
    assert!(!kinds.iter().any(|k| k == "settled"), "{drawn}");
    let accepted_books = accepted(&t);
    t.clock.disarm();
    let balance = available(&mut t);
    assert_eq!(
        drawn["state"]["balance"], balance,
        "the balance is the economy's"
    );
    let history = drawn["state"]["history"].as_array().map_or(0, Vec::len);
    assert_eq!(history, 1, "the round enters the history once");

    // While the economy still cannot settle it, the next commit is refused and keeps the book.
    place(&mut t);
    let book = t.server.snapshot().book.clone();
    t.clock.arm(0);
    let before = t.journal.envelopes().len();
    let refused = commit(&mut t);
    t.clock.disarm();
    assert_eq!(refused["refused"]["rule"], "payable_owed", "{refused}");
    assert_eq!(t.server.snapshot().book, book, "the book stays");
    assert_eq!(t.journal.envelopes().len(), before, "nothing is journaled");

    // Once it can, the owed return is settled before the next book is accepted.
    let next = commit(&mut t);
    assert!(next["ok"].is_object(), "{next}");
    assert_eq!(accepted(&t), accepted_books + 1);
    let balance = available(&mut t);
    assert_eq!(
        next["state"]["balance"], balance,
        "balances match after the retry"
    );
    assert_eq!(next["state"]["history"].as_array().map_or(0, Vec::len), 2);
}

#[test]
fn after_a_commit_the_snapshot_clears_the_charges_and_the_history_holds_the_whole_coup() {
    let mut t = fixture();
    book(&mut t);
    let committed = commit(&mut t);
    assert!(committed["ok"].is_object(), "{committed}");
    let state = &committed["state"];
    assert_eq!(state["game"]["charged"], json!([]), "{state}");
    let newest = &state["history"][0];
    let charged = newest["charged"].as_array().map_or(0, Vec::len);
    assert!((1..=5).contains(&charged), "{newest}");
    assert!(newest["arcs"].is_array(), "{newest}");
    assert_eq!(
        newest["charges"].as_object().map(serde_json::Map::len),
        Some(5),
        "{newest}"
    );
    let outcome = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "outcome_determined")
        .map_or(Value::Null, |event| event["outcome"].clone());
    assert_eq!(*newest, outcome, "the history is the outcome");
}

/// The (spot, index) of each `kind` event with its `reveal_at`.
fn places(events: &[Value], kind: &str) -> Vec<(String, u64, u64)> {
    events
        .iter()
        .filter(|event| event["kind"] == kind)
        .map(|event| {
            (
                event["spot"].as_str().unwrap_or_default().to_owned(),
                event["index"].as_u64().unwrap_or(9),
                event["reveal_at"].as_u64().unwrap_or_default(),
            )
        })
        .collect()
}

fn order(places: &[(String, u64, u64)]) -> Vec<(&str, u64)> {
    places.iter().map(|(s, i, _)| (s.as_str(), *i)).collect()
}

fn non_decreasing(places: &[(String, u64, u64)]) -> bool {
    places.windows(2).all(|w| w[0].2 <= w[1].2)
}

#[test]
fn the_opening_cards_land_player_banker_player_banker_and_turn_player_first() {
    let mut t = fixture();
    run(&mut t, Command::OpenTable { game: GAME.into() });
    let mut thirds = 0;
    for _ in 0..12 {
        place(&mut t);
        let committed = commit(&mut t);
        assert!(committed["ok"].is_object(), "{committed}");
        let events: Vec<Value> = committed["events"].as_array().cloned().unwrap_or_default();
        let dealt = places(&events, "dealt");
        let turned = places(&events, "turned");
        assert_eq!(
            order(&dealt[..4]),
            [("player", 0), ("banker", 0), ("player", 1), ("banker", 1)]
        );
        assert_eq!(
            order(&turned[..4]),
            [("player", 0), ("player", 1), ("banker", 0), ("banker", 1)]
        );
        assert!(non_decreasing(&dealt[..4]) && non_decreasing(&turned[..4]));
        assert!(
            dealt[3].2 <= turned[0].2,
            "the four land before the first turn"
        );
        // No face before its turn: every landing is face down, and a third card lands, then
        // turns, after the four are turned.
        assert!(events
            .iter()
            .filter(|e| e["kind"] == "dealt")
            .all(|e| e["card"].is_null()));
        for (land, turn) in dealt[4..].iter().zip(&turned[4..]) {
            thirds += 1;
            assert_eq!((land.0.as_str(), land.1), (turn.0.as_str(), turn.1));
            assert_eq!(land.1, 2);
            assert!(turned[3].2 <= land.2 && land.2 <= turn.2);
        }
        let kinds: Vec<&str> = events.iter().filter_map(|e| e["kind"].as_str()).collect();
        let first_turn = kinds.iter().position(|k| *k == "turned").unwrap_or(0);
        let outcome = kinds
            .iter()
            .position(|k| *k == "outcome_determined")
            .unwrap_or(0);
        assert!(first_turn < outcome, "{kinds:?}");
    }
    assert!(thirds > 0, "twelve coups draw a third card");
}
