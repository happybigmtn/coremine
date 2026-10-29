//! The table seat (seam S2; ADRs 0002, 0003) through the core's interface, with a test-only
//! table-drawn game: an American wheel's red bet, its pocket drawn from table chance and its
//! book played with `TableSeat::play`. It names no game of the lobby.
use craps_terminal::{
    american_roulette::{
        economy,
        rules::{Bet, Pocket, Round},
    },
    economy::{
        clock::{Clock, ScriptedClock, UnixTime},
        journal::{events::EconomicEvent, ledger::Genesis, Journal},
        quote::policy::Profile,
        quote::{types::QuoteRequest, validate::ValidateBook},
        run_draw::NativeRound,
        units::{AtomicPerChip, Cents},
    },
};
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        AccountOp, AccountResult, BackendError, IdentityId, Intent, LedgerBackend, Lifecycle,
        LiveLimit, QuoteView,
    },
    care::LimitKind,
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote, NOT_ON_THIS_NETWORK,
    },
    protocol::{
        EventBody, PublicBook, PublicEvent, Refusal, RosterSummary, Snapshot, TableInfo,
        TableLimits, Unit,
    },
    seat::{table_seed, ChanceRoot, Played, Step, TableSeat},
    server::{Command, Identity, TableServer},
    transcript::{canonical_journal, replay},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const GAME: &str = "seat-red";
const NOW: i64 = 1_792_000_000;

#[test]
fn table_seed_is_the_published_derivation() {
    // Known-good values computed outside this crate (Python hashlib) from the ADR 0003
    // formula: SHA-256("edge-table-server-table-chance-v1" ‖ seed ‖ i (4 bytes BE) ‖
    // len(g) (8 bytes BE) ‖ g ‖ n (8 bytes BE)), first eight bytes big-endian.
    assert_eq!(
        table_seed(&[1; 32], DEVELOPMENT, "stub", 0),
        16_878_335_157_628_843_784
    );
    assert_eq!(
        table_seed(&[1; 32], DEVELOPMENT, "stub", 1),
        4_546_043_069_279_959_760
    );
    // Every input separates the stream.
    let base = table_seed(&[1; 32], DEVELOPMENT, "stub", 0);
    assert_ne!(table_seed(&[2; 32], DEVELOPMENT, "stub", 0), base);
    assert_ne!(table_seed(&[1; 32], IdentityId(2), "stub", 0), base);
    assert_ne!(table_seed(&[1; 32], DEVELOPMENT, "stuc", 0), base);
}

#[test]
fn the_chance_root_redacts_itself() {
    let root = ChanceRoot::new([0xab; 32]);
    let shown = format!("{root:?}");
    assert_eq!(shown, "ChanceRoot(<redacted>)");
    assert!(!shown.contains("ab"));
}

/// Arms a fall-back of economic time: once armed, the clock reads three days earlier, so the
/// economy cannot settle a book it has just accepted (as `economy_native_mega_recovery` does).
#[derive(Clone)]
struct FallBack(Arc<AtomicBool>);

impl Clock for FallBack {
    fn now(&self) -> UnixTime {
        if self.0.load(Ordering::SeqCst) {
            UnixTime(NOW - 3 * 86_400)
        } else {
            UnixTime(NOW)
        }
    }
}

/// A one-target table-drawn game: chips on red, the pocket drawn from table chance.
struct SeatRed {
    seat: Option<TableSeat>,
    stake: i64,
    spendable: i64,
    committed: bool,
    rules: Box<dyn ValidateBook>,
    /// Arms the clock inside the next draw, after the economy accepted the book.
    arm_on_draw: Option<Arc<AtomicBool>>,
}

impl SeatRed {
    fn new(arm_on_draw: Option<Arc<AtomicBool>>) -> Self {
        Self {
            seat: None,
            stake: 0,
            spendable: 0,
            committed: false,
            rules: Box::new(economy::rules()),
            arm_on_draw,
        }
    }

    fn book(&self) -> PublicBook {
        if self.stake == 0 {
            PublicBook::new()
        } else {
            PublicBook::from([("red".to_owned(), self.stake)])
        }
    }
}

impl GameModule for SeatRed {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        self.seat = context.seat;
        TableInfo {
            game: GAME.into(),
            name: "Seat Red".into(),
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

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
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
            _ => Err(Refusal::new("seat_red", "Only red", None)),
        }
    }

    fn target_quote(&self, _target: &str) -> Result<TargetQuote, Refusal> {
        Err(Refusal::new("seat_red", "No tooltips here", None))
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(economy::request(&BTreeMap::from([(Bet::Red, self.stake)])))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        self.committed = true;
        Ok(self.book())
    }

    fn release(&mut self) {
        self.committed = false;
    }

    fn outcome(&mut self, _outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(Refusal::new("seat_red", "table-drawn", None))
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        let stake = self.stake;
        let request = economy::request(&BTreeMap::from([(Bet::Red, stake)]));
        let arm = self.arm_on_draw.take();
        let seat = self
            .seat
            .as_mut()
            .ok_or_else(|| Refusal::new("no_seat", "", None))?;
        let seed = seat.chance().next_seed();
        let draw = move || {
            if let Some(arm) = arm {
                arm.store(true, Ordering::SeqCst);
            }
            let round = Round {
                number: Pocket::from_index(u8::try_from(seed % 38).unwrap_or(0)),
            };
            let gross = stake * i64::from(round.return_multiple(Bet::Red));
            (round, Cents(gross))
        };
        match seat.play(request, &economy::rules(), draw)? {
            Played::Refused(reason) => Ok(vec![Step::refused(reason, format!("{reason:?}"))]),
            Played::Drawn(drawn) => {
                let gross = drawn.outcome.return_multiple(Bet::Red);
                let pocket = drawn.outcome.number.label();
                self.stake = 0;
                self.committed = false;
                Ok(drawn.steps(vec![
                    Step::GameState {
                        state: json!({ "ball": "dropping" }),
                        offset_ms: Some(250),
                    },
                    Step::Outcome {
                        outcome: json!({ "pocket": pocket }),
                        returns: PublicBook::from([("red".to_owned(), stake * i64::from(gross))]),
                        offset_ms: 500,
                    },
                ]))
            }
        }
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }
}

fn listing() -> TableListing {
    TableListing {
        game: GAME.into(),
        name: "Seat Red".into(),
        round: "One spin, red only, drawn at the table".into(),
        available: true,
        reason: None,
        projection: Availability::unavailable("a stub"),
        runs: Availability::unavailable("a stub"),
        targets: Vec::new(),
        commands: Vec::new(),
        price: None,
        draws: Draws::Ledger,
    }
    .table_drawn()
}

fn registry(arm_on_draw: Option<Arc<AtomicBool>>) -> GameRegistry {
    let mut games = GameRegistry::new();
    games.register(listing(), move || {
        Box::new(SeatRed::new(arm_on_draw.clone())) as Box<dyn GameModule>
    });
    games
}

fn identity() -> Identity {
    Identity {
        id: DEVELOPMENT,
        name: "dev".into(),
        label: "agent".into(),
    }
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

fn place_red(server: &mut TableServer) -> Value {
    run(
        server,
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    )
}

#[test]
fn a_table_drawn_game_plays_its_round_through_the_seat() {
    let armed = Arc::new(AtomicBool::new(false));
    let clock = FallBack(Arc::clone(&armed));
    let ledger = LocalLedger::development(clock.clone(), [9; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let mut server = TableServer::new(
        Box::new(ledger),
        registry(None),
        identity(),
        Box::new(clock),
    );
    let tables = run(&mut server, Command::ListTables);
    assert_eq!(tables["ok"]["tables"][0]["available"], true, "{tables}");
    run(&mut server, Command::OpenTable { game: GAME.into() });
    place_red(&mut server);
    let before = journal.envelopes().len();
    let committed = run(&mut server, Command::Commit { quote_id: None });
    assert!(committed["ok"].is_object(), "{committed}");
    assert_eq!(
        kinds(&committed),
        [
            "committed",
            "accepted",
            "game_state",
            "outcome_determined",
            "settled",
            "credited"
        ]
    );
    let events = &committed["events"];
    let at = events[0]["at"].as_u64().unwrap_or_default();
    assert_eq!(
        events[2]["reveal_at"],
        at + 250,
        "a step's offset from the Commit"
    );
    assert_eq!(events[3]["reveal_at"], at + 500);
    assert_eq!(committed["state"]["game"], json!({"ball": "dropping"}));

    // The pocket is table chance's generation 0 of this game.
    let seed = table_seed(&[9; 32], DEVELOPMENT, GAME, 0);
    let pocket = Pocket::from_index(u8::try_from(seed % 38).unwrap_or(0)).label();
    assert_eq!(events[3]["outcome"]["pocket"], pocket.as_str());
    let gross = events[4]["gross"].as_i64().unwrap_or(-1);
    assert_eq!(events[3]["returns"]["red"], gross);
    assert_eq!(events[4]["net"], gross - 100);
    // Accepted, settled and finalized: the round is in the economy's journal once.
    assert!(journal.envelopes().len() > before);
    let accepted = &events[1];
    assert_eq!(accepted["stake"], 100);
    assert_eq!(accepted["quote_id"].as_str().map(str::len), Some(64));
}

/// The local ledger behind a backend that has no local economy to seat a game on.
struct Seatless(LocalLedger);

impl LedgerBackend for Seatless {
    fn name(&self) -> &'static str {
        "seatless"
    }
    fn quote(
        &self,
        identity: IdentityId,
        book: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<QuoteView, BackendError> {
        self.0.quote(identity, book, rules)
    }
    fn live_limit(
        &self,
        identity: IdentityId,
        leg: &QuoteRequest,
        rules: &dyn ValidateBook,
    ) -> Result<LiveLimit, BackendError> {
        self.0.live_limit(identity, leg, rules)
    }
    fn admit(&mut self, identity: IdentityId, book: &QuoteRequest) -> Result<Intent, BackendError> {
        self.0.admit(identity, book)
    }
    fn lifecycle(&mut self, intent: Intent) -> Vec<Lifecycle> {
        self.0.lifecycle(intent)
    }
    fn currency(&self) -> Unit {
        self.0.currency()
    }
    fn account(
        &mut self,
        identity: IdentityId,
        op: AccountOp,
    ) -> Result<AccountResult, BackendError> {
        self.0.account(identity, op)
    }
}

#[test]
fn without_a_seat_a_table_drawn_game_is_not_on_the_network() {
    let clock = FallBack(Arc::new(AtomicBool::new(false)));
    let ledger = LocalLedger::development(clock.clone(), [9; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(Seatless(ledger)),
        registry(None),
        identity(),
        Box::new(clock),
    );
    let tables = run(&mut server, Command::ListTables);
    let table = &tables["ok"]["tables"][0];
    assert_eq!(table["available"], false, "{table}");
    assert_eq!(table["reason"], NOT_ON_THIS_NETWORK);
    let refused = run(&mut server, Command::OpenTable { game: GAME.into() });
    assert_eq!(refused["refused"]["rule"], "table_unavailable", "{refused}");
    assert_eq!(refused["refused"]["reason"], NOT_ON_THIS_NETWORK);
    assert!(refused["state"]["table"].is_null());
}

#[test]
fn an_owed_payable_is_settled_before_the_next_commit_else_payable_owed() {
    let armed = Arc::new(AtomicBool::new(false));
    let clock = FallBack(Arc::clone(&armed));
    let ledger = LocalLedger::development(clock.clone(), [9; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        registry(Some(Arc::clone(&armed))),
        identity(),
        Box::new(clock),
    );
    run(&mut server, Command::OpenTable { game: GAME.into() });
    let start = server.snapshot().balance;
    place_red(&mut server);

    // The clock falls back inside the draw: accepted and drawn, but not settled.
    let drawn = run(&mut server, Command::Commit { quote_id: None });
    assert_eq!(
        kinds(&drawn),
        [
            "committed",
            "accepted",
            "game_state",
            "outcome_determined",
            "credited"
        ],
        "{drawn}"
    );
    let gross = drawn["events"][3]["returns"]["red"].as_i64().unwrap_or(-1);
    assert_eq!(drawn["state"]["balance"], start - 100, "the gross is owed");

    // While the economy still cannot settle it, the next commit is refused.
    place_red(&mut server);
    let refused = run(&mut server, Command::Commit { quote_id: None });
    assert_eq!(refused["refused"]["rule"], "payable_owed", "{refused}");
    assert_eq!(kinds(&refused), ["committed", "refused"]);
    assert_eq!(
        refused["state"]["book"],
        json!({"red": 100}),
        "the book stays"
    );
    assert_eq!(refused["state"]["phase"], "open");

    // Once it can, the owed book is settled first, then the round plays.
    armed.store(false, Ordering::SeqCst);
    let played = run(&mut server, Command::Commit { quote_id: None });
    assert!(played["ok"].is_object(), "{played}");
    let events = played["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    let second = events
        .iter()
        .rev()
        .find(|e| e["kind"] == "settled")
        .unwrap_or_else(|| unreachable!("expected fixture value"))["gross"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    let credited = events
        .iter()
        .rev()
        .find(|e| e["kind"] == "credited")
        .unwrap_or_else(|| unreachable!("expected fixture value"))["balance"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    assert_eq!(credited, start - 100 + gross - 100 + second);
}

/// Fault injection tied to recorded command time, so transcript replay reproduces it.
#[derive(Clone)]
struct RecoveryClock {
    time: ScriptedClock,
    armed: Arc<AtomicBool>,
}

impl Clock for RecoveryClock {
    fn now(&self) -> UnixTime {
        let now = self.time.now();
        if self.armed.load(Ordering::SeqCst) && now == UnixTime(NOW) {
            UnixTime(NOW - 3 * 86_400)
        } else {
            now
        }
    }
}

fn recovery_table(label: &str) -> (TableServer, ScriptedClock, JournalHandle) {
    let time = ScriptedClock::at(UnixTime(NOW));
    let armed = Arc::new(AtomicBool::new(false));
    let ledger = LocalLedger::development(
        RecoveryClock {
            time: time.clone(),
            armed: Arc::clone(&armed),
        },
        [9; 32],
    )
    .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let mut actor = identity();
    actor.label = label.into();
    let server = TableServer::new(
        Box::new(ledger),
        registry(Some(armed)),
        actor,
        Box::new(time.clone()),
    );
    (server, time, journal)
}

fn assert_recovery_fold(server: &mut TableServer) {
    let reply = run(server, Command::Events { since: Some(0) });
    let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
        .unwrap_or_else(|e| unreachable!("event decode: {e}"));
    assert_eq!(&Snapshot::fold(&events), server.snapshot());
}

fn journal_balance(journal: &JournalHandle) -> i64 {
    let rows = journal.envelopes();
    let genesis = Genesis::recorded(&rows, Profile::Testnet, AtomicPerChip::CENTS)
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    let folded = Journal::replay(genesis, &rows);
    assert!(folded.quarantine().is_empty());
    let account = rows
        .iter()
        .find_map(|row| match &row.event {
            EconomicEvent::Deposited(transfer) => Some(transfer.account),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    folded.state().accounts[&account].available.0
}

fn assert_recovered(
    next: &Value,
    drawn: &Value,
    next_book: &Value,
    journal: &JournalHandle,
    accept_next: bool,
) {
    let original = drawn["ok"]["intent"].clone();
    let gross = drawn["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("expected fixture value"))
        .iter()
        .find(|e| e["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("expected fixture value"))["returns"]["red"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    let events = next["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    let recovered = events
        .iter()
        .find(|e| e["kind"] == "settled" && e["intent"] == original)
        .unwrap_or_else(|| unreachable!("original payable must settle in public: {next}"));
    assert_eq!(recovered["gross"], gross);
    assert_eq!(recovered["net"], gross - 100);
    let credited = events
        .iter()
        .position(|e| e["kind"] == "credited" && e["intent"] == original)
        .unwrap_or_else(|| unreachable!("original payable must credit in public: {next}"));
    assert!(
        events
            .iter()
            .position(|e| e == recovered)
            .unwrap_or_else(|| unreachable!("expected fixture value"))
            < credited
    );
    let commitment = events
        .iter()
        .position(|e| e["kind"] == "committed")
        .unwrap_or_else(|| unreachable!("expected fixture value"));
    assert!(
        credited < commitment,
        "recovery completes before the next round: {next}"
    );
    assert_ne!(events[commitment]["intent"], original);
    assert_eq!(
        events[commitment]["book"], *next_book,
        "recovery preserves the new commitment"
    );
    assert_eq!(
        events[credited]["balance"].as_i64(),
        drawn["state"]["balance"]
            .as_i64()
            .map(|balance| balance + gross)
    );
    if accept_next {
        assert!(next["ok"].is_object(), "{next}");
        assert_eq!(events.iter().filter(|e| e["kind"] == "settled").count(), 2);
        assert_eq!(next["state"]["book"], json!({}));
        assert_eq!(
            next["state"]["balance"].as_i64().unwrap_or_default(),
            journal_balance(journal)
        );
    } else {
        assert!(next["refused"].is_object(), "{next}");
        assert_eq!(
            next["state"]["book"], *next_book,
            "the new book stays intact"
        );
        assert_eq!(next["state"]["phase"], "open");
        assert_eq!(
            next["state"]["balance"].as_i64().unwrap_or_default()
                + next["state"]["total_bet"].as_i64().unwrap_or_default(),
            journal_balance(journal)
        );
        assert_eq!(events.iter().filter(|e| e["kind"] == "settled").count(), 1);
        assert!(!kinds(next).contains(&"accepted".into()));
    }
}

fn recovered_payable_journey(next_chips: u32, label: &str) -> (TableServer, JournalHandle) {
    let (mut server, clock, journal) = recovery_table(label);
    run(&mut server, Command::OpenTable { game: GAME.into() });
    place_red(&mut server);
    let drawn = run(&mut server, Command::Commit { quote_id: None });
    let original = drawn["ok"]["intent"].clone();
    assert!(!kinds(&drawn).contains(&"settled".into()), "{drawn}");
    // Invalid and unaffordable books exercise both Result::Err and Step::Refused.
    let accept_next = next_chips == 1;
    let placed = run(
        &mut server,
        Command::Place {
            target: "red".into(),
            chips: next_chips,
        },
    );
    let next_book = placed["state"]["book"].clone();
    assert_recovery_fold(&mut server);
    clock.advance(1);
    let next = run(&mut server, Command::Commit { quote_id: None });
    assert_recovered(&next, &drawn, &next_book, &journal, accept_next);
    // A later edit proves the module's spendable was refreshed too, without paying twice.
    let edited = place_red(&mut server);
    assert_eq!(
        server.snapshot().balance + server.snapshot().total_bet,
        journal_balance(&journal)
    );
    assert!(!kinds(&edited).contains(&"settled".into()));
    assert_recovery_fold(&mut server);
    let again = run(&mut server, Command::Commit { quote_id: None });
    assert!(
        again["events"]
            .as_array()
            .into_iter()
            .flatten()
            .all(
                |event| !matches!(event["kind"].as_str(), Some("settled" | "credited"))
                    || event["intent"] != original
            ),
        "a recovered payable is published only once: {again}"
    );
    assert_eq!(
        server.snapshot().balance + server.snapshot().total_bet,
        journal_balance(&journal)
    );
    assert_recovery_fold(&mut server);

    let (mut replayed, replay_clock, replay_journal) = recovery_table(label);
    replay(server.transcript(), &mut replayed, &replay_clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(replayed.snapshot(), server.snapshot());
    assert_eq!(replay_journal.envelopes(), journal.envelopes());
    assert_eq!(
        canonical_journal(replayed.transcript()),
        canonical_journal(server.transcript())
    );
    (server, journal)
}

#[test]
fn recovered_payable_is_public_when_the_next_round_is_refused() {
    let (browser, _) = recovered_payable_journey(250_001, "human");
    let (mcp, _) = recovered_payable_journey(250_001, "agent");
    assert_eq!(
        canonical_journal(browser.transcript()),
        canonical_journal(mcp.transcript())
    );
}

#[test]
fn recovered_payable_is_public_when_the_next_round_is_accepted() {
    let (browser, _) = recovered_payable_journey(1, "human");
    let (mcp, _) = recovered_payable_journey(1, "agent");
    assert_eq!(
        canonical_journal(browser.transcript()),
        canonical_journal(mcp.transcript())
    );
}

#[test]
fn recovered_payable_is_public_when_admission_refuses_a_valid_book() {
    let (browser, _) = recovered_payable_journey(2_000, "human");
    let (mcp, _) = recovered_payable_journey(2_000, "agent");
    assert_eq!(
        canonical_journal(browser.transcript()),
        canonical_journal(mcp.transcript())
    );
}

/// CR-29 (codex-6909acd8 blocking 1): a payable owed from an earlier intent is collected by
/// the next commit even while a voluntary limit holds; the new exposure that commit carries
/// is refused as before, with no commitment, acceptance or draw.
#[test]
fn an_owed_payable_is_collected_under_a_limit_and_new_exposure_refused() {
    let (mut server, clock, journal) = recovery_table("agent");
    run(&mut server, Command::OpenTable { game: GAME.into() });
    place_red(&mut server);
    let drawn = run(&mut server, Command::Commit { quote_id: None });
    let original = drawn["ok"]["intent"].clone();
    assert!(!kinds(&drawn).contains(&"settled".into()), "owed: {drawn}");
    let gross = drawn["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["kind"] == "outcome_determined")
        .and_then(|e| e["returns"]["red"].as_i64())
        .unwrap_or_else(|| unreachable!("the drawn round's returns: {drawn}"));
    let excluded = run(
        &mut server,
        Command::SetLimit {
            limit: LimitKind::SelfExclusionDays,
            value: Some(1),
        },
    );
    assert!(excluded["ok"]["limits"].is_object(), "{excluded}");
    let placed = place_red(&mut server);
    let book = placed["state"]["book"].clone();
    clock.advance(1);
    let accepted = |journal: &JournalHandle| {
        journal
            .envelopes()
            .iter()
            .filter(|row| matches!(row.event, EconomicEvent::Accepted(_)))
            .count()
    };
    let accepted_before = accepted(&journal);

    let next = run(&mut server, Command::Commit { quote_id: None });
    assert_eq!(next["refused"]["rule"], "limit_reached", "{next}");
    assert_eq!(
        kinds(&next),
        ["settled", "credited", "book_changed", "refused"],
        "the owed payable is collected, and nothing new is committed: {next}"
    );
    assert_eq!(
        next["events"][2]["command"], "carry",
        "the book is restored: {next}"
    );
    let settled = &next["events"][0];
    assert_eq!(settled["intent"], original, "{next}");
    assert_eq!(settled["gross"], gross);
    assert_eq!(accepted(&journal), accepted_before, "no new acceptance");
    assert_eq!(
        next["state"]["book"], book,
        "the new book stays on the felt"
    );
    assert_eq!(next["state"]["phase"], "open");
    assert_eq!(
        server.snapshot().balance + server.snapshot().total_bet,
        journal_balance(&journal),
        "served equals the journal"
    );
    assert_recovery_fold(&mut server);

    // Paid once: the next commit under the limit writes nothing at all.
    let again = run(&mut server, Command::Commit { quote_id: None });
    assert_eq!(again["refused"]["rule"], "limit_reached", "{again}");
    assert_eq!(kinds(&again), ["refused"], "{again}");
    assert_eq!(accepted(&journal), accepted_before);
    let settlements = journal
        .envelopes()
        .iter()
        .filter(|row| matches!(row.event, EconomicEvent::Settled(_)))
        .count();
    assert_eq!(settlements, 1, "the owed book settled once");
}
