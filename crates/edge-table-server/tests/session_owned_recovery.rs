//! S43: the core is the one publisher of a book the economy's catch-up settled, and a book a
//! session accepted is that session's to publish. Whichever session's economy read settles a
//! held hand, the hand is published once: by its own session's round, under its intent, with
//! its net against everything it was charged. No other session on the account takes it (no
//! invented round), and no read, refused edit, table switch or held round drops its record
//! unpublished. A book whose session has ended is recovered once by the next session.
//!
//! The tables are the stubs of `opening_tail.rs`: a ledger-drawn one (`plain`) and a
//! table-drawn one that holds a native round the economy accepted and could not settle
//! (`held`). The economy's clock is armed to fail the settlement that follows an acceptance.
use craps_terminal::{
    american_roulette::{
        economy,
        rules::{Bet, Round},
    },
    economy::{
        adapter::Wallet,
        clock::{Clock, ScriptedClock, UnixTime},
        journal::events::{EconomicEvent, Envelope},
        quote::{types::QuoteRequest, validate::ValidateBook},
        run_draw::{NativeInputs, NativeRound},
    },
};
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        IdentityId, LedgerBackend,
    },
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote,
    },
    protocol::{EventBody, PublicBook, PublicEvent, Refusal, RosterSummary, Snapshot},
    protocol::{TableInfo, TableLimits},
    seat::{refusal_text, NativePlayed, Step, TableSeat},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
};

const NOW: i64 = 1_792_000_000;

/// Economic time that, once armed, falls three days back after `after` more reads: the
/// settlement that follows an acceptance fails, leaving the book accepted with its draw
/// frozen.
#[derive(Clone, Default)]
struct FailingSettlement {
    armed: Arc<AtomicBool>,
    reads: Arc<AtomicUsize>,
    after: Arc<AtomicUsize>,
}

impl FailingSettlement {
    fn arm_after(&self, reads: usize) {
        self.reads.store(0, Ordering::SeqCst);
        self.after.store(reads, Ordering::SeqCst);
        self.armed.store(true, Ordering::SeqCst);
    }

    fn disarm(&self) {
        self.armed.store(false, Ordering::SeqCst);
    }
}

impl Clock for FailingSettlement {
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

fn table_info(game: &str, context: OpenContext) -> TableInfo {
    TableInfo {
        game: game.into(),
        name: game.into(),
        backend: context.backend,
        unit: context.unit,
        chips: vec![100],
        limits: TableLimits {
            stake_quantum: 100,
            table_limit: 1_000,
        },
        roster: RosterSummary {
            artifact: "none".into(),
            schema: 0,
            targets: 1,
        },
        cadence: json!({}),
        actions: Vec::new(),
        runs: None,
    }
}

/// One red bet, in 1.00 chips: the book both stubs stake.
struct Red {
    stake: i64,
    spendable: i64,
    rules: Box<dyn ValidateBook>,
}

impl Red {
    fn new() -> Self {
        Self {
            stake: 0,
            spendable: 0,
            rules: Box::new(economy::rules()),
        }
    }

    fn book(&self) -> PublicBook {
        if self.stake == 0 {
            PublicBook::new()
        } else {
            PublicBook::from([("red".to_owned(), self.stake)])
        }
    }

    fn place(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::Place { target, chips } if target == "red" => {
                self.stake += 100 * i64::from(*chips);
                Ok(Edit::events(vec![EventBody::BookChanged {
                    command: "place".into(),
                    book: self.book(),
                    locked: std::collections::BTreeSet::new(),
                    total_bet: self.stake,
                    balance: self.spendable - self.stake,
                    reveal_at: None,
                }]))
            }
            _ => Err(Refusal::new("stub", "Only red", None)),
        }
    }

    fn request(&self) -> QuoteRequest {
        economy::request(&BTreeMap::from([(Bet::Red, self.stake)]))
    }
}

/// A ledger-drawn red-only table.
struct Plain(Red);

impl GameModule for Plain {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.0.spendable = context.spendable;
        table_info("plain", context)
    }

    fn target_quote(&self, _target: &str) -> Result<TargetQuote, Refusal> {
        Err(Refusal::new("stub", "No tooltips here", None))
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        self.0.place(command)
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(self.0.request())
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.0.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        Ok(self.0.book())
    }

    fn release(&mut self) {}

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::American(Round { number }) = outcome else {
            return Err(Refusal::new("foreign_outcome", "not a wheel", None));
        };
        let round = Round { number: *number };
        let gross = self.0.stake * i64::from(round.return_multiple(Bet::Red));
        self.0.stake = 0;
        Ok((
            json!({"pocket": number.label()}),
            PublicBook::from([("red".to_owned(), gross)]),
        ))
    }

    fn credited(&mut self, available: i64) {
        self.0.spendable = available;
    }
}

/// A table-drawn red-only table that plays the economy's own native wheel through its seat:
/// a book accepted and not settled is held until its catch-up.
struct Held {
    red: Red,
    seat: Option<TableSeat>,
}

impl Held {
    fn seat(&self) -> Result<&TableSeat, Refusal> {
        self.seat
            .as_ref()
            .ok_or_else(|| Refusal::new("table_unavailable", "no seat", None))
    }
}

impl GameModule for Held {
    fn open(&mut self, mut context: OpenContext) -> TableInfo {
        self.red.spendable = context.spendable;
        self.seat = context.seat.take();
        table_info("held", context)
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        let request = self.red.request();
        let played = self
            .seat()?
            .play_native(request, NativeInputs::FreshIndependent)?;
        self.red.stake = 0;
        Ok(match played {
            NativePlayed::Refused(reason) => vec![Step::refused(reason, refusal_text(reason))],
            NativePlayed::Drawn(drawn) => drawn.steps(Vec::new()),
            NativePlayed::Unsettled(accepted) => vec![accepted],
        })
    }

    fn catch_up(&mut self) -> Option<Result<Vec<Step>, Refusal>> {
        match self.seat().and_then(TableSeat::resume_native) {
            Ok(Some(drawn)) => Some(Ok(drawn.steps(Vec::new()))),
            Ok(None) => None,
            Err(refusal) => Some(Err(refusal)),
        }
    }

    fn target_quote(&self, _target: &str) -> Result<TargetQuote, Refusal> {
        Err(Refusal::new("stub", "No tooltips here", None))
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        self.red.place(command)
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(self.red.request())
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.red.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        Ok(self.red.book())
    }

    fn release(&mut self) {}

    fn outcome(&mut self, _outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(Refusal::new("table_drawn", "the seat draws", None))
    }

    fn credited(&mut self, available: i64) {
        self.red.spendable = available;
    }
}

fn listing(game: &str, draws: Draws) -> TableListing {
    TableListing {
        game: game.into(),
        name: game.into(),
        round: "One spin, red only".into(),
        available: true,
        reason: None,
        projection: Availability::unavailable("a stub"),
        runs: Availability::unavailable("a stub"),
        targets: Vec::new(),
        commands: Vec::new(),
        price: None,
        draws,
    }
}

fn games() -> GameRegistry {
    let mut games = GameRegistry::new();
    games.register(listing("plain", Draws::Ledger), || {
        Box::new(Plain(Red::new()))
    });
    games.register(listing("held", Draws::Table), || {
        Box::new(Held {
            red: Red::new(),
            seat: None,
        })
    });
    games
}

/// A session of `identity` on `backend`; its own clock never fails, only the economy's is
/// armed.
fn session(backend: LocalLedger, identity: IdentityId, name: &str) -> TableServer {
    TableServer::new(
        Box::new(backend),
        games(),
        Identity {
            id: identity,
            name: name.into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    )
}

/// One economy and its journal, with the development account's wallet, and the handles
/// further sessions open on: another handle on the development account (`sibling`) and
/// another identity's own account (`other`).
struct Ledger {
    root: Option<LocalLedger>,
    sibling: Option<LocalLedger>,
    other: Option<LocalLedger>,
    wallet: Wallet,
    journal: JournalHandle,
    clock: FailingSettlement,
}

impl Ledger {
    fn new() -> Self {
        let clock = FailingSettlement::default();
        let mut root = LocalLedger::development(clock.clone(), [14; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let journal = root.journal_handle();
        let wallet = root
            .seat(DEVELOPMENT)
            .unwrap_or_else(|| unreachable!("development seat"))
            .wallet()
            .clone();
        let sibling = root.sibling();
        // The first seat a ledger issues is the genesis account the development identity
        // already holds; the next is an account of its own.
        root.seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("genesis seat: {e}"));
        let other = root
            .seat_for(IdentityId(2))
            .unwrap_or_else(|e| unreachable!("second seat: {e}"));
        assert_ne!(
            other.account_of(IdentityId(2)),
            root.account_of(DEVELOPMENT),
            "another identity has its own account"
        );
        Self {
            root: Some(root),
            sibling: Some(sibling),
            other: Some(other),
            wallet,
            journal,
            clock,
        }
    }

    /// The development identity's first session.
    fn first(&mut self) -> TableServer {
        let root = self
            .root
            .take()
            .unwrap_or_else(|| unreachable!("one first"));
        session(root, DEVELOPMENT, "dev")
    }

    /// A second session of the development identity, on the same account.
    fn second(&mut self) -> TableServer {
        let sibling = self
            .sibling
            .take()
            .unwrap_or_else(|| unreachable!("one second"));
        session(sibling, DEVELOPMENT, "dev-2")
    }

    /// The session of another identity, on its own account.
    fn stranger(&mut self) -> TableServer {
        let other = self
            .other
            .take()
            .unwrap_or_else(|| unreachable!("one stranger"));
        session(other, IdentityId(2), "other")
    }

    /// The economy journal's `settled` envelopes of `book`, with the gross of the last.
    fn economy_settled(&self, book: &str) -> (usize, i64) {
        let settled: Vec<i64> = self
            .journal
            .envelopes()
            .iter()
            .filter_map(|envelope: &Envelope| match &envelope.event {
                EconomicEvent::Settled(settled) if settled.book.0.to_string() == book => {
                    Some(settled.gross.0)
                }
                _ => None,
            })
            .collect();
        (settled.len(), settled.last().copied().unwrap_or(-1))
    }

    /// What `book` was charged at acceptance: its stake and fees.
    fn charge(&self, book: &str) -> i64 {
        self.journal
            .envelopes()
            .iter()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::Accepted(accepted) if accepted.book.0.to_string() == book => {
                    Some(accepted.quote.terms.stake.0 + accepted.quote.terms.fees.0)
                }
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("the acceptance of {book} is journaled"))
    }

    /// An earlier holder of the development seat stakes 1.00 on red on the economy's native
    /// wheel and its settlement fails: the book stays accepted with its draw frozen.
    fn leave_an_accepted_book(&self) -> String {
        let request = economy::request(&BTreeMap::from([(Bet::Red, 100)]));
        self.clock.arm_after(1);
        let played = self.wallet.play_recoverable_american(request);
        self.clock.disarm();
        assert!(played.is_err(), "the settlement after acceptance fails");
        self.journal
            .envelopes()
            .iter()
            .rev()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::Accepted(accepted) => Some(accepted.book.0.to_string()),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("the book is accepted"))
    }
}

/// `reply` with its `events` replaced by the events its command emitted (the reply's page
/// can also carry the caller's earlier backlog).
fn own_events(server: &TableServer, before: usize, reply: Value) -> Value {
    let mut reply = reply;
    reply["events"] = server.events()[before..]
        .iter()
        .map(|event| serde_json::to_value(event).unwrap_or_default())
        .collect();
    reply
}

/// Runs `command` for `caller` on `server`, then checks its stream folds to the served
/// snapshot. The reply's `events` are the command's own.
fn run(server: &mut TableServer, caller: &str, command: Command) -> Value {
    let before = server.events().len();
    let reply = server.execute(caller, command).to_json();
    let reply = own_events(server, before, reply);
    let stream = server
        .execute("fold", Command::Events { since: Some(0) })
        .to_json();
    let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
        .unwrap_or_else(|error| unreachable!("public stream: {error}"));
    assert_eq!(
        Snapshot::fold(&events),
        *server.snapshot(),
        "the folded snapshot is the served one after {reply}"
    );
    reply
}

fn open(server: &mut TableServer, game: &str) -> Value {
    run(server, "player", Command::OpenTable { game: game.into() })
}

fn place_red(server: &mut TableServer) -> Value {
    run(
        server,
        "player",
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    )
}

/// Commits a red bet at `server`'s held table with the settlement after acceptance failing:
/// the round is held. Returns its intent and book. Sent without the fold read, whose own
/// `events` read would catch the round up (MB-51).
fn hold_a_round(ledger: &Ledger, server: &mut TableServer) -> (u64, String) {
    place_red(server);
    ledger.clock.arm_after(1);
    let before = server.events().len();
    let committed = server
        .execute("player", Command::Commit { quote_id: None })
        .to_json();
    let committed = own_events(server, before, committed);
    ledger.clock.disarm();
    assert_eq!(kinds(&committed), ["committed", "accepted"], "{committed}");
    let book = event(&committed, "accepted")["book_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let intent = committed["ok"]["intent"].as_u64().unwrap_or(0);
    (intent, book)
}

fn kinds(reply: &Value) -> Vec<&str> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| event["kind"].as_str())
        .collect()
}

fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == kind)
        .unwrap_or_else(|| unreachable!("no {kind} in {reply}"))
}

/// The session's public events of `kind`.
fn published(server: &TableServer, kind: &str) -> Vec<Value> {
    server
        .events()
        .iter()
        .map(|event| serde_json::to_value(event).unwrap_or_default())
        .filter(|event| event["kind"] == kind)
        .collect()
}

/// The financial events of `reply`, `settled` and `credited`, in order.
fn financial(reply: &Value) -> Vec<&str> {
    kinds(reply)
        .into_iter()
        .filter(|kind| matches!(*kind, "settled" | "credited"))
        .collect()
}

/// Reads, a watcher's reads, a refused edit and a table switch publish nothing at `server`.
/// (Not the writer's own `state` or `events` read, which catches a held round up, MB-51.)
fn nothing_published_by_reads(server: &mut TableServer, during: &str) {
    for (caller, command) in [
        ("player", Command::Account),
        ("player", Command::Limits),
        ("viewer", Command::State),
        ("viewer", Command::Account),
        (
            "player",
            Command::Place {
                target: "blue".into(),
                chips: 1,
            },
        ),
        (
            "player",
            Command::OpenTable {
                game: "plain".into(),
            },
        ),
    ] {
        let before = server.events().len();
        let reply = if caller == "viewer" {
            let watcher = Identity {
                id: IdentityId(99),
                name: "watcher".into(),
                label: "watcher".into(),
            };
            server.execute_as(&watcher, caller, command, None)
        } else {
            server.execute(caller, command)
        }
        .to_json();
        let reply = own_events(server, before, reply);
        assert!(financial(&reply).is_empty(), "{during}: {reply}");
    }
}

/// Another session on the same account reads it, and so settles the first session's held
/// hand in the economy: the hand is still the first session's. The second session publishes
/// nothing (no invented round), and the first session's round publishes it once, under its
/// own intent, with its net against what it was charged.
#[test]
fn a_second_session_on_the_account_never_takes_the_first_sessions_held_hand() {
    let mut ledger = Ledger::new();
    let mut first = ledger.first();
    let mut second = ledger.second();
    open(&mut first, "held");
    let (intent, book) = hold_a_round(&ledger, &mut first);

    // The second session's table opening reads the account; its catch-up settles the hand.
    let opened = open(&mut second, "plain");
    assert!(opened["ok"].is_object(), "{opened}");
    assert_eq!(ledger.economy_settled(&book).0, 1, "settled in the economy");
    assert!(
        financial(&opened).is_empty(),
        "the second session takes no hand of the first: {opened}"
    );
    nothing_published_by_reads(&mut second, "the second session");
    // The first session's own reads, a watcher, a refused edit and a refused table switch
    // leave it held and publish nothing.
    nothing_published_by_reads(&mut first, "the held session");
    assert_eq!(first.snapshot().intent, Some(intent));

    // The round's own catch-up publishes it, once, under its intent.
    let caught = run(&mut first, "player", Command::Commit { quote_id: None });
    assert_eq!(financial(&caught), ["settled", "credited"], "{caught}");
    let settled = event(&caught, "settled");
    assert_eq!(settled["intent"], intent, "{caught}");
    let (_, gross) = ledger.economy_settled(&book);
    assert_eq!(settled["gross"], gross, "{caught}");
    assert_eq!(settled["net"], gross - ledger.charge(&book), "{caught}");
    assert_eq!(event(&caught, "credited")["intent"], intent, "{caught}");
    assert_eq!(caught["state"]["phase"], "open", "{caught}");

    // Nothing publishes it again, in either session.
    for server in [&mut first, &mut second] {
        nothing_published_by_reads(server, "after the hand is published");
        let reopened = open(server, "plain");
        assert!(financial(&reopened).is_empty(), "{reopened}");
    }
    assert_eq!(published(&first, "settled").len(), 1);
    assert_eq!(published(&first, "credited").len(), 1);
    assert!(published(&second, "settled").is_empty());
    assert!(published(&second, "credited").is_empty());
    assert_eq!(ledger.economy_settled(&book).0, 1, "one ledger settlement");
    let after = run(&mut first, "player", Command::Account);
    assert_eq!(after["state"]["balance"], ledger.wallet.available().0);
}

/// Another identity's read ticks the shared economy and settles the hand held on this
/// identity's account: that session takes nothing, and the hand's own round publishes it.
#[test]
fn another_identitys_read_settles_the_held_hand_and_its_own_round_publishes_it() {
    let mut ledger = Ledger::new();
    let mut first = ledger.first();
    let mut stranger = ledger.stranger();
    open(&mut first, "held");
    let (intent, book) = hold_a_round(&ledger, &mut first);

    let opened = open(&mut stranger, "plain");
    assert_eq!(ledger.economy_settled(&book).0, 1, "settled in the economy");
    assert!(financial(&opened).is_empty(), "{opened}");
    nothing_published_by_reads(&mut stranger, "another identity");
    nothing_published_by_reads(&mut first, "the held session");

    let caught = run(&mut first, "player", Command::Commit { quote_id: None });
    assert_eq!(financial(&caught), ["settled", "credited"], "{caught}");
    assert_eq!(event(&caught, "settled")["intent"], intent, "{caught}");
    nothing_published_by_reads(&mut first, "after the hand is published");
    assert_eq!(published(&first, "settled").len(), 1);
    assert!(published(&stranger, "settled").is_empty());
}

/// A hand whose session ended is no live session's: the next session on the account
/// recovers it once, under an intent of its own, with its net against its charge.
#[test]
fn a_hand_whose_session_ended_is_recovered_once_by_the_next_session() {
    let mut ledger = Ledger::new();
    let mut first = ledger.first();
    open(&mut first, "held");
    let (_, book) = hold_a_round(&ledger, &mut first);
    drop(first);

    let mut second = ledger.second();
    let opened = open(&mut second, "plain");
    assert_eq!(ledger.economy_settled(&book).0, 1);
    assert_eq!(financial(&opened), ["settled", "credited"], "{opened}");
    let settled = event(&opened, "settled");
    assert_eq!(settled["book_id"], book, "{opened}");
    let (_, gross) = ledger.economy_settled(&book);
    assert_eq!(settled["net"], gross - ledger.charge(&book), "{opened}");
    assert_eq!(
        event(&opened, "credited")["balance"],
        ledger.wallet.available().0
    );
    nothing_published_by_reads(&mut second, "after the recovery");
    let reopened = open(&mut second, "plain");
    assert!(financial(&reopened).is_empty(), "{reopened}");
    assert_eq!(published(&second, "settled").len(), 1);
}

/// A recovery that arrives while the session's round is held waits: reads and a refused
/// edit publish nothing, the held round's Result and credit come first, then the recovery,
/// and the next round's acceptance follows both. Each is published once.
#[test]
fn a_recovery_held_back_by_a_round_follows_its_result_and_precedes_the_next_acceptance() {
    let mut ledger = Ledger::new();
    let mut first = ledger.first();
    open(&mut first, "held");
    let (intent, held) = hold_a_round(&ledger, &mut first);
    let earlier = ledger.leave_an_accepted_book();
    assert_ne!(earlier, held);

    // The account read settles both books in the economy; neither is published mid-round.
    let before = first.events().len();
    let read = first.execute("player", Command::Account).to_json();
    let read = own_events(&first, before, read);
    assert_eq!(ledger.economy_settled(&held).0, 1);
    assert_eq!(ledger.economy_settled(&earlier).0, 1);
    assert!(financial(&read).is_empty(), "{read}");
    nothing_published_by_reads(&mut first, "while the round is held");

    let caught = run(&mut first, "player", Command::Commit { quote_id: None });
    assert_eq!(
        financial(&caught),
        ["settled", "credited", "settled", "credited"],
        "the round's own credit first, then the recovery: {caught}"
    );
    let settled: Vec<&Value> = caught["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "settled")
        .collect();
    assert_eq!(settled[0]["intent"], intent, "{caught}");
    assert_eq!(settled[1]["book_id"], earlier, "{caught}");
    assert!(
        settled[1]["intent"].as_u64().unwrap_or(0) > intent,
        "the recovery takes an intent of its own: {caught}"
    );
    let (_, gross) = ledger.economy_settled(&earlier);
    assert_eq!(settled[1]["net"], gross - ledger.charge(&earlier));

    // The next round settles in its own reply; nothing recovered follows its acceptance.
    place_red(&mut first);
    let next = run(&mut first, "player", Command::Commit { quote_id: None });
    let kinds = kinds(&next);
    let accepted = kinds.iter().position(|kind| *kind == "accepted");
    assert!(accepted.is_some(), "{next}");
    assert_eq!(financial(&next), ["settled", "credited"], "{next}");
    assert!(
        !kinds.contains(&"book_changed")
            || kinds.iter().rposition(|kind| *kind == "book_changed") < accepted,
        "no carry after the acceptance: {next}"
    );
    nothing_published_by_reads(&mut first, "after both");
    assert_eq!(
        published(&first, "settled").len(),
        3,
        "held, recovery, next"
    );
    assert_eq!(published(&first, "credited").len(), 3);
}
