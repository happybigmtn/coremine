//! S14-B2: a book the economy's catch-up settled is published once, by the core, for every
//! game. An earlier session left a book accepted with its draw frozen and its settlement
//! failed; the next economy tick (the account read before `table_opened`) settles it. No
//! round of this session settled it, so the core publishes it as a recovery after
//! `table_opened`: `settled` naming the book (its net against what the book was charged),
//! then `credited` with the balance after, through the session's settlement bookkeeping. A
//! book the session's own rounds settle (a round in its reply, a held round by its
//! catch-up) is never published again.
//!
//! The tables are stubs: a ledger-drawn one (`plain`) and a table-drawn one that holds a
//! native round the economy accepted and could not settle (`held`). The economy's clock is
//! armed to fail the settlement that follows an acceptance.
use craps_terminal::{
    american_roulette::{
        economy,
        rules::{Bet, Round},
    },
    economy::{
        adapter::{NativeRecovery, NativeRecoveryStage, Wallet},
        clock::{Clock, ScriptedClock, UnixTime},
        journal::events::{EconomicEvent, Envelope},
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::{NativeInputs, NativeRound},
    },
};
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        LedgerBackend,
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
const START: i64 = 100_000;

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

struct Harness {
    server: TableServer,
    wallet: Wallet,
    journal: JournalHandle,
    clock: FailingSettlement,
}

impl Harness {
    fn new() -> Self {
        let clock = FailingSettlement::default();
        let ledger = LocalLedger::development(clock.clone(), [14; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let journal = ledger.journal_handle();
        let wallet = ledger
            .seat(DEVELOPMENT)
            .unwrap_or_else(|| unreachable!("development seat"))
            .wallet()
            .clone();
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
        let server = TableServer::new(
            Box::new(ledger),
            games,
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            // The session's own clock never fails; only the economy's is armed.
            Box::new(ScriptedClock::at(UnixTime(NOW))),
        );
        Self {
            server,
            wallet,
            journal,
            clock,
        }
    }

    /// Runs `command` as `viewer`, then checks the stream folds to the served snapshot.
    fn run(&mut self, viewer: &str, command: Command) -> Value {
        let reply = self.server.execute(viewer, command).to_json();
        let stream = self
            .server
            .execute("fold", Command::Events { since: Some(0) })
            .to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(stream["events"].clone())
            .unwrap_or_else(|error| unreachable!("public stream: {error}"));
        assert_eq!(
            Snapshot::fold(&events),
            *self.server.snapshot(),
            "the folded snapshot is the served one after {reply}"
        );
        reply
    }

    fn open(&mut self, game: &str) -> Value {
        self.run("player", Command::OpenTable { game: game.into() })
    }

    fn place_red(&mut self) -> Value {
        self.run(
            "player",
            Command::Place {
                target: "red".into(),
                chips: 1,
            },
        )
    }

    /// An earlier holder of this identity's seat stakes 1.00 on red on the economy's native
    /// wheel; the settlement that follows the acceptance fails, so the book stays accepted
    /// with its draw frozen. Returns the book and what it was charged.
    fn leave_an_accepted_book(&self) -> (String, i64) {
        let request = economy::request(&BTreeMap::from([(Bet::Red, 100)]));
        self.clock.arm_after(1);
        let played = self.wallet.play_recoverable_american(request);
        self.clock.disarm();
        assert!(played.is_err(), "the settlement after acceptance fails");
        let recovery = self
            .wallet
            .native_recovery(GameId::AmericanRoulette)
            .unwrap_or_else(|e| unreachable!("recovery: {e}"));
        let NativeRecovery::Recoverable {
            book,
            stage: NativeRecoveryStage::Accepted,
            ..
        } = recovery
        else {
            unreachable!("the book is accepted and unsettled: {recovery:?}")
        };
        let charge = self
            .journal
            .envelopes()
            .iter()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::Accepted(accepted) if accepted.book == book => {
                    Some(accepted.quote.terms.stake.0 + accepted.quote.terms.fees.0)
                }
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("the acceptance is journaled"));
        (book.0.to_string(), charge)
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

    /// The public stream's `settled` events naming or settling `book`.
    fn published_settled(&self) -> Vec<Value> {
        self.server
            .events()
            .iter()
            .map(|event| serde_json::to_value(event).unwrap_or_default())
            .filter(|event| event["kind"] == "settled")
            .collect()
    }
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

#[test]
fn a_book_the_account_read_settles_is_published_after_table_opened() {
    let mut table = Harness::new();
    let (book, charge) = table.leave_an_accepted_book();
    assert_eq!(table.economy_settled(&book).0, 0, "not settled yet");
    let opened = table.open("plain");
    assert!(opened["ok"].is_object(), "{opened}");
    let (settlements, gross) = table.economy_settled(&book);
    assert_eq!(
        settlements, 1,
        "the account read's catch-up settled it once"
    );

    let kinds = kinds(&opened);
    assert_eq!(kinds[0], "table_opened", "{opened}");
    let financial: Vec<_> = kinds
        .iter()
        .filter(|kind| matches!(**kind, "settled" | "credited"))
        .collect();
    assert_eq!(financial, [&"settled", &"credited"], "{opened}");
    let settled = event(&opened, "settled");
    assert_eq!(settled["book_id"], book, "it names its book: {opened}");
    assert_eq!(settled["gross"], gross);
    assert_eq!(
        settled["net"],
        gross - charge,
        "the net counts what the earlier holder was charged: {opened}"
    );
    let credited = event(&opened, "credited");
    assert_eq!(credited["intent"], settled["intent"], "{opened}");
    assert_eq!(credited["balance"], table.wallet.available().0);
    assert_eq!(opened["state"]["balance"], table.wallet.available().0);
    assert_eq!(opened["state"]["phase"], "open", "bets are open: {opened}");
    assert_eq!(opened["state"]["last_net"], gross - charge, "{opened}");
    assert_eq!(opened["math"]["session"]["net"], gross - charge, "{opened}");
    assert_eq!(
        opened["math"]["session"]["rounds"], 0,
        "an earlier holder's book is no round of this session: {opened}"
    );
    let limits = table.run("player", Command::Limits);
    assert_eq!(
        limits["ok"]["limits"]["session"]["net"],
        gross - charge,
        "{limits}"
    );
}

#[test]
fn the_recovery_is_published_once_across_reads_a_viewer_and_a_reopen() {
    let mut table = Harness::new();
    let (book, _) = table.leave_an_accepted_book();
    table.open("plain");
    for command in [
        Command::Account,
        Command::State,
        Command::Events { since: None },
    ] {
        let read = table.run("player", command);
        assert!(
            !kinds(&read).contains(&"settled"),
            "a read publishes it no more: {read}"
        );
    }
    let joined = table.run("viewer", Command::Events { since: Some(0) });
    assert_eq!(
        kinds(&joined).iter().filter(|k| **k == "settled").count(),
        1,
        "a joining viewer reads the one recovery: {joined}"
    );
    let reopened = table.open("plain");
    assert!(reopened["ok"].is_object(), "{reopened}");
    assert!(!kinds(&reopened).contains(&"settled"), "{reopened}");
    let published = table.published_settled();
    assert_eq!(published.len(), 1, "{published:?}");
    assert_eq!(published[0]["book_id"], book);
}

/// The recovery takes an intent no round of the session reuses, and a later round settles
/// in its own reply only, through the same session net.
#[test]
fn a_round_of_the_session_is_settled_in_its_own_reply_only() {
    let mut table = Harness::new();
    let (_, _) = table.leave_an_accepted_book();
    let opened = table.open("plain");
    let recovered = event(&opened, "settled").clone();
    table.place_red();
    let spun = table.run("player", Command::Commit { quote_id: None });
    assert_eq!(
        kinds(&spun),
        [
            "committed",
            "accepted",
            "outcome_determined",
            "settled",
            "credited"
        ],
        "{spun}"
    );
    let round = event(&spun, "committed")["intent"].as_u64().unwrap_or(0);
    assert!(
        round > recovered["intent"].as_u64().unwrap_or(u64::MAX),
        "{spun}"
    );
    for command in [Command::Account, Command::State] {
        let read = table.run("player", command);
        assert!(!kinds(&read).contains(&"settled"), "{read}");
    }
    table.open("plain");
    assert_eq!(
        table.published_settled().len(),
        2,
        "one recovery, one round"
    );
    let net = event(&spun, "settled")["net"].as_i64().unwrap_or(0);
    let recovered_net = recovered["net"].as_i64().unwrap_or(0);
    assert_eq!(
        spun["math"]["session"]["net"],
        recovered_net + net,
        "{spun}"
    );
    assert_eq!(spun["math"]["session"]["rounds"], 1, "{spun}");
}

/// A held round's book is the session's own: the account read that settles it in the
/// economy publishes nothing, and the round's catch-up publishes it once.
#[test]
fn a_held_round_settled_by_the_catch_up_is_published_by_its_round_only() {
    let mut table = Harness::new();
    table.open("held");
    table.place_red();
    table.clock.arm_after(1);
    let committed = table.run("player", Command::Commit { quote_id: None });
    table.clock.disarm();
    assert_eq!(kinds(&committed), ["committed", "accepted"], "{committed}");
    let book = event(&committed, "accepted")["book_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let intent = committed["ok"]["intent"].clone();

    // The account read ticks the economy, whose catch-up settles the held book. (Sent
    // without the harness's fold read: the session's own `events` read would catch the held
    // round up, MB-51.)
    let read = table.server.execute("player", Command::Account).to_json();
    assert_eq!(table.economy_settled(&book).0, 1, "settled in the economy");
    assert!(!kinds(&read).contains(&"settled"), "{read}");
    assert_eq!(read["state"]["phase"], "committed", "still held: {read}");

    // The round's own catch-up publishes it, under its intent, once.
    let caught = table.run("player", Command::Commit { quote_id: None });
    assert!(caught["ok"].is_object(), "{caught}");
    let financial: Vec<_> = kinds(&caught)
        .into_iter()
        .filter(|kind| matches!(*kind, "settled" | "credited"))
        .collect();
    assert_eq!(financial, ["settled", "credited"], "{caught}");
    assert_eq!(event(&caught, "settled")["intent"], intent, "{caught}");
    assert_eq!(caught["state"]["phase"], "open", "{caught}");
    for command in [Command::Account, Command::State] {
        let read = table.run("player", command);
        assert!(!kinds(&read).contains(&"settled"), "{read}");
    }
    table.open("plain");
    assert_eq!(table.published_settled().len(), 1, "published once");
    assert_eq!(caught["state"]["balance"], table.wallet.available().0);
}

/// Without a book to recover, a table opens as before.
#[test]
fn an_opening_without_a_recovery_is_unchanged() {
    let mut table = Harness::new();
    let opened = table.open("plain");
    assert_eq!(kinds(&opened), ["table_opened"], "{opened}");
    assert_eq!(opened["state"]["balance"], START);
    assert!(opened["state"]["last_net"].is_null(), "{opened}");
}
