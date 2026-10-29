//! The Golden Wealth module honours the seat's payable rule (GW-16; grill Q79, Q80).
//!
//! The module's coup plays through `TableSeat::play` (`boosted/coup.rs`), which accepts the
//! book, runs the module's draw and settles in one call (`Wallet::finish_play`). Unlike the
//! shared proof's fake game (`tests/table_seat.rs`, which arms its clock from inside its own
//! draw), this module has no arm, so the fault is injected from the ledger's side.
//!
//! The injected fault: the ledger's economic clock, a test-local [`FallBack`] the test owns,
//! reads three days earlier from its second read inside the one `Command::Commit`. Inside a
//! commit the economy reads the clock twice: `Economy::catch_up` at admission
//! (`src/economy/owner/boundaries.rs:90`, via `prepare_book`) and again at settlement
//! (`catch_up` via `Economy::settle_carrying`, same line). The first read is true, so the
//! book is accepted and its draw is made; the second reads three days before the economy's
//! origin (the development economy's genesis is the clock's first read, `GENESIS`, at
//! `src/economy/owner/mod.rs:480`, and its origin is 00:00 UTC of that day, so
//! `Timeline::hour_of` at `src/economy/clock.rs:94` has no hour for it). `catch_up` therefore
//! raises `EconomyError::ClockBeforeGenesis { now }` (`src/economy/owner/boundaries.rs:94`,
//! declared at `src/economy/owner/mod.rs:195`), before its `ClockRegressed` check at line 98,
//! and `Wallet::finish_play` returns `Play::Unsettled` (`src/economy/adapter.rs:281`) with the
//! gross owed. The seat then keeps the payable (`src/seat.rs`, `Played::Drawn` with only a
//! `credited` step). The next commit's `settle_owed` meets the same error and refuses
//! `payable_owed`; once the fault clears, the same call settles the owed book.
//!
//! No wall clock: the fault is armed by a read count the test owns, never by time passing.
use craps_terminal::economy::clock::{Clock, ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

const GENESIS: i64 = 1_792_000_000;
const GAME: &str = "golden-wealth-baccarat";
const ONE: i64 = 100;

/// The ledger's economic clock: true until armed, then three days behind from the read the
/// test chose, until [`FallBack::clear`].
#[derive(Clone)]
struct FallBack {
    reads: Arc<AtomicUsize>,
    /// The read index (0-based, over the clock's life) from which the clock falls back.
    from_read: Arc<AtomicUsize>,
    cleared: Arc<AtomicBool>,
}

impl FallBack {
    fn new() -> Self {
        Self {
            reads: Arc::new(AtomicUsize::new(0)),
            from_read: Arc::new(AtomicUsize::new(usize::MAX)),
            cleared: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Falls back from the second economy read of the next commit: admission reads true,
    /// the settlement reads behind.
    fn arm_for_settlement(&self) {
        self.cleared.store(false, Ordering::SeqCst);
        self.from_read
            .store(self.reads.load(Ordering::SeqCst) + 1, Ordering::SeqCst);
    }

    fn clear(&self) {
        self.cleared.store(true, Ordering::SeqCst);
    }
}

impl Clock for FallBack {
    fn now(&self) -> UnixTime {
        let read = self.reads.fetch_add(1, Ordering::SeqCst);
        let fallen =
            read >= self.from_read.load(Ordering::SeqCst) && !self.cleared.load(Ordering::SeqCst);
        UnixTime(if fallen {
            GENESIS - 3 * 86_400
        } else {
            GENESIS
        })
    }
}

fn server() -> (TableServer, FallBack) {
    let economic = FallBack::new();
    let ledger = LocalLedger::development(economic.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    // The server's own presentation clock is separate: it never feeds the economy.
    let presentation = ScriptedClock::at(UnixTime(GENESIS));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(presentation),
    );
    run(&mut server, Command::OpenTable { game: GAME.into() });
    run(&mut server, Command::SelectChip { value: ONE });
    (server, economic)
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

fn place(server: &mut TableServer, target: &str) {
    let placed = run(
        server,
        Command::Place {
            target: target.into(),
            chips: 1,
        },
    );
    assert!(placed["ok"].is_object(), "{placed}");
}

fn commit(server: &mut TableServer) -> Value {
    run(server, Command::Commit { quote_id: None })
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or("?").to_owned())
        .collect()
}

fn money(value: &Value) -> i64 {
    value
        .as_i64()
        .unwrap_or_else(|| unreachable!("a number: {value}"))
}

fn returns(event: &Value) -> i64 {
    event["returns"]
        .as_object()
        .map_or(0, |returns| returns.values().map(money).sum())
}

fn of_kind<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"].as_array().map_or_else(Vec::new, |events| {
        events
            .iter()
            .filter(|event| event["kind"] == kind)
            .collect()
    })
}

/// The module's public coup, in the order the seat emits it, with no settlement in it.
fn the_coup() -> Vec<&'static str> {
    let mut kinds = vec!["committed", "accepted", "game_state"];
    kinds.extend(["dealt"; 4]);
    kinds.extend(["turned"; 4]);
    kinds.push("outcome_determined");
    kinds
}

/// A coup the economy accepted and could not settle: drawn and shown, `credited` alone
/// (never `settled`), the balance short by the gross owed; the next commit is refused
/// `payable_owed` with the book kept; once the fault clears the next commit's reply carries the
/// recovered coup's `settled` and `credited` under its OLD intent, then the new coup under its own.
#[test]
fn an_unsettled_coup_leaves_the_gross_owed_and_the_next_commit_recovers_it() {
    let (mut server, clock) = server();
    let start = money(&run(&mut server, Command::State)["state"]["balance"]);
    place(&mut server, "player");

    // The settlement's clock read falls back inside the one commit that draws and settles.
    clock.arm_for_settlement();
    let drawn = commit(&mut server);
    assert!(
        drawn["ok"].is_object(),
        "the coup itself is accepted: {drawn}"
    );
    let mut observed = the_coup();
    // The seat's unsettled path (`Played::Drawn` with a lone `credited` step), then the
    // module's clearing state and shoe.
    observed.extend(["credited", "game_state", "shoe"]);
    assert_eq!(kinds(&drawn), observed, "{drawn}");
    assert!(
        of_kind(&drawn, "settled").is_empty(),
        "never settled: {drawn}"
    );
    let old = drawn["events"][1]["intent"].clone();
    assert_eq!(old, 1, "{drawn}");
    let accepted = of_kind(&drawn, "accepted")[0];
    let charged = money(&accepted["stake"]) + money(&accepted["fees"]);
    assert_eq!(money(&accepted["fees"]), 20, "the 20% fee rides the book");
    let owed = returns(of_kind(&drawn, "outcome_determined")[0]);
    assert!(owed > 0, "the coup the test drew pays: {drawn}");
    // The balance is short by the gross owed: the debit stands, the payout does not.
    let credited = of_kind(&drawn, "credited")[0];
    assert_eq!(credited["intent"], old);
    assert_eq!(money(&credited["balance"]), start - charged, "{drawn}");
    assert_eq!(money(&drawn["state"]["balance"]), start - charged);
    assert_eq!(drawn["state"]["phase"], "open");

    // While the clock stays behind, the next commit is refused: book kept, phase open.
    place(&mut server, "player");
    let refused = commit(&mut server);
    assert_eq!(refused["refused"]["rule"], "payable_owed", "{refused}");
    assert_eq!(kinds(&refused), ["committed", "refused"], "{refused}");
    assert!(
        refused["refused"]["reason"]
            .as_str()
            .is_some_and(|text| text.contains("Book 1") && text.contains("3.00 is owed")),
        "names the book and the gross owed: {refused}"
    );
    assert_eq!(refused["state"]["book"], serde_json::json!({"player": ONE}));
    assert_eq!(refused["state"]["phase"], "open");
    // The kept book is itself fee-bearing: the served balance holds its principal and its fee.
    let kept_fee = money(&refused["state"]["game"]["book"]["fee"]);
    assert_eq!(kept_fee, 20, "{refused}");
    assert_eq!(
        money(&refused["state"]["balance"]),
        start - charged - ONE - kept_fee
    );

    // The fault clears: the owed book settles before the next round and the commit is taken.
    clock.clear();
    let accepted_next = commit(&mut server);
    assert!(accepted_next["ok"].is_object(), "{accepted_next}");
    let mut expected = vec!["settled", "credited", "book_changed"];
    expected.extend(the_coup());
    expected.extend(["settled", "credited", "game_state", "shoe"]);
    assert_eq!(kinds(&accepted_next), expected, "{accepted_next}");
    let events = accepted_next["events"]
        .as_array()
        .unwrap_or(&Vec::new())
        .clone();
    // The recovered coup, under the OLD intent.
    assert_eq!(events[0]["intent"], old);
    assert_eq!(events[0]["book_id"], "1");
    assert_eq!(money(&events[0]["gross"]), owed);
    assert_eq!(money(&events[0]["net"]), owed - charged);
    assert_eq!(events[1]["intent"], old);
    assert_eq!(money(&events[1]["balance"]), start - charged + owed);
    assert_eq!(events[2]["command"], "carry");
    // The new coup, under its own (the refused commit used intent 2).
    let new = &events[3]["intent"];
    assert_eq!(*new, 3, "{accepted_next}");
    assert_ne!(*new, old);
    for event in &events[3..events.len() - 2] {
        if event["intent"].is_number() {
            assert_eq!(event["intent"], *new, "{event}");
        }
    }
    let settled_new = &events[events.len() - 4];
    assert_eq!(settled_new["kind"], "settled");
    assert_eq!(settled_new["intent"], *new);
    // Only a recovered settlement names its book; the in-call one does not.
    assert!(settled_new["book_id"].is_null(), "{settled_new}");
    let outcome_new = of_kind(&accepted_next, "outcome_determined")[0];
    assert_eq!(money(&settled_new["gross"]), returns(outcome_new));
    let credited_new = &events[events.len() - 3];
    assert_eq!(credited_new["kind"], "credited");
    assert_eq!(credited_new["intent"], *new);
    assert_eq!(
        money(&credited_new["balance"]),
        start - charged + owed - charged + returns(outcome_new),
        "{accepted_next}"
    );
    assert_eq!(accepted_next["state"]["phase"], "open");

    assert_actors(&server, [&drawn, &refused, &accepted_next]);
}

/// The actors, from the journal: each of the three commits is one record written by the
/// session's own caller, and the recovered coup's settlement rides the session's next commit
/// record (`recover_payables` inside `Command::Commit`), never a separate server catch-up.
fn assert_actors(server: &TableServer, replies: [&Value; 3]) {
    let commits: Vec<_> = server
        .transcript()
        .iter()
        .filter(|record| record.command == Command::Commit { quote_id: None })
        .collect();
    assert_eq!(commits.len(), 3, "unsettled, refused, recovered");
    assert!(
        server
            .transcript()
            .iter()
            .all(|record| record.caller == "test"),
        "no server-written recovery record"
    );
    for (record, reply) in commits.iter().zip(replies) {
        assert_eq!(
            (
                record.identity.as_str(),
                record.label.as_str(),
                record.session.as_str()
            ),
            ("dev", "agent", "dev")
        );
        let journal: Vec<String> = record
            .events
            .iter()
            .map(|event| serde_json::to_value(event).unwrap_or_default()["kind"].to_string())
            .map(|kind| kind.trim_matches('"').to_owned())
            .collect();
        assert_eq!(
            journal,
            kinds(reply),
            "the journal carries the reply's events"
        );
    }
    assert!(commits[0].outcome.is_ok());
    assert!(commits[1]
        .outcome
        .as_ref()
        .is_err_and(|refusal| refusal.rule == "payable_owed"));
    assert!(commits[2].outcome.is_ok());
}

/// A recovered fee-bearing book with a refused next admission: the served balance is the
/// ledger's available less the kept book's principal AND its 20% fee (`BoostedTable::reserved`),
/// in the carry event and in the folded snapshot (Codex review 1c8226d8 finding 2). The shared
/// fix (`publish_recovered` reserves `GameModule::reserved`, shared-server reconcile ca9c784)
/// is merged, so this consumer case runs rather than staying routed.
#[test]
fn a_recovery_with_a_refused_fee_bearing_book_serves_available_less_principal_and_fee() {
    let (mut server, clock) = server();
    place(&mut server, "player");
    clock.arm_for_settlement();
    let drawn = commit(&mut server);
    assert!(of_kind(&drawn, "settled").is_empty(), "{drawn}");

    // The Tie is the ledger's to refuse at genesis (rule `A1`, single-book profit), so the next
    // admission is refused after the recovery.
    place(&mut server, "tie");
    let held = run(&mut server, Command::State);
    let fee = money(&held["state"]["game"]["book"]["fee"]);
    assert!(fee > 0, "the kept book is fee-bearing: {held}");
    clock.clear();
    let reply = commit(&mut server);
    assert_eq!(
        reply["refused"]["rule"], "A1",
        "single-book profit: {reply}"
    );
    assert_eq!(
        kinds(&reply),
        [
            "settled",
            "credited",
            "book_changed",
            "committed",
            "refused"
        ],
        "{reply}"
    );
    let available = money(&of_kind(&reply, "credited")[0]["balance"]);
    let served = available - ONE - fee;
    let carry = of_kind(&reply, "book_changed")[0];
    assert_eq!(money(&carry["balance"]), served, "the event: {carry}");
    assert_eq!(money(&reply["state"]["balance"]), served, "the snapshot");
}
