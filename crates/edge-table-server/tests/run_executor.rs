//! The one Run executor above the backend seam (CM-50; spec "The Run composer and committed
//! Runs", "Execution is paced by the server's clock", "Hidden tabs"): `run(runs,
//! projection_id)` commits a flat Run of the book on the felt, the server plays it round by
//! round from the game's cadence at the session's Playback Rate, and `pause_run`,
//! `resume_run`, `finish_run` and `stop_run` steer it. Every round is an ordinary book that
//! carries its Run reference; every Run ends on one summary.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::{Rate, Unit},
    server::{Command, Identity, PageMath, ProjectArgs, TableServer},
    transcript::canonical_journal,
};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};

const START: UnixTime = UnixTime(1_792_000_000);
/// The presentation clock's start, Unix milliseconds.
const T0: u64 = 1_792_000_000_000;

struct Table {
    server: TableServer,
    economy: ScriptedClock,
    now: Rc<Cell<u64>>,
}

impl Table {
    fn new(seed: u8) -> Self {
        Self::with(seed, |server| server)
    }

    fn with(seed: u8, configure: impl FnOnce(TableServer) -> TableServer) -> Self {
        let economy = ScriptedClock::at(START);
        let ledger = LocalLedger::development(economy.clone(), [seed; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let now = Rc::new(Cell::new(T0));
        let clock = Rc::clone(&now);
        let projector = edge_table_server::projection::Projector::spawn(
            ledger.quote_service(),
            edge_table_server::projection::ProjectorConfig::default(),
        )
        .unwrap_or_else(|e| unreachable!("projector: {e}"));
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "human".into(),
            },
            Box::new(economy.clone()),
        )
        .with_projection(projector, 600_000)
        .with_presentation_clock(Box::new(move || clock.get()));
        let mut table = Self {
            server: configure(server),
            economy,
            now,
        };
        table.call(
            "test",
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        );
        table
    }

    fn call(&mut self, caller: &str, command: Command) -> Value {
        self.server.execute(caller, command).to_json()
    }

    /// One chip of `chip` on each target.
    fn book(&mut self, chip: i64, targets: &[&str]) {
        self.call("test", Command::SelectChip { value: chip });
        for target in targets {
            self.call(
                "test",
                Command::Place {
                    target: (*target).into(),
                    chips: 1,
                },
            );
        }
    }

    fn project(&mut self, runs: u32) -> String {
        let reply = self.call("test", Command::Project(ProjectArgs { runs, book: None }));
        reply["ok"]["projection_id"]
            .as_str()
            .unwrap_or_else(|| unreachable!("no projection: {reply}"))
            .to_owned()
    }

    fn run(&mut self, caller: &str, runs: u32) -> Value {
        let projection_id = self.project(runs);
        self.call(
            caller,
            Command::Run {
                runs,
                projection_id,
            },
        )
    }

    fn advance(&self, ms: u64) {
        self.now.set(self.now.get() + ms);
    }

    /// Ticks the executor at the current presentation time; the events it emitted.
    fn tick(&mut self) -> Vec<Value> {
        let before = self.server.snapshot().seq;
        self.server.tick();
        let reply = self.call(
            "ticks",
            Command::Events {
                since: Some(before),
            },
        );
        reply["events"].as_array().cloned().unwrap_or_default()
    }

    fn state(&self) -> Value {
        serde_json::to_value(self.server.snapshot()).unwrap_or_default()
    }

    fn available(&mut self) -> i64 {
        let reply = self.call("test", Command::Account);
        reply["ok"]["account"]["available"]
            .as_i64()
            .unwrap_or_default()
    }

    /// Plays out the open Run, if one is still open.
    fn play_out_if_open(&mut self) {
        if !self.state()["run"].is_null() {
            self.play_out();
        }
    }

    /// Ticks at each round's scheduled time until the Run ends; its `run_finished` event.
    fn play_out(&mut self) -> Value {
        for _ in 0..20_000 {
            let events = self.tick();
            if let Some(done) = events.iter().find(|e| e["kind"] == "run_finished") {
                return done.clone();
            }
            let next = self.state()["run"]["next_at"].as_u64();
            match next {
                Some(next) if next > self.now.get() => self.now.set(next),
                _ => self.advance(100),
            }
        }
        unreachable!("the Run never finished")
    }
}

fn kinds(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .map(|e| e["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn of<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
    events.iter().filter(|e| e["kind"] == kind).collect()
}

#[test]
fn a_x10_normal_run_plays_one_round_at_a_time_at_the_cadence_and_ends_on_its_summary() {
    let mut table = Table::new(1);
    table.book(100, &["red"]);
    let before = table.available();
    let started = table.run("test", 10);
    assert!(started.get("ok").is_some(), "{started}");
    let event = of(
        started["events"].as_array().map_or(&[][..], Vec::as_slice),
        "run_started",
    );
    assert_eq!(event.len(), 1, "{started}");
    assert_eq!(event[0]["runs"], 10);
    assert_eq!(event[0]["expected_cost"], "1000/19");
    assert_eq!(
        table.state()["phase"],
        "committed",
        "chips are locked for the Run"
    );

    // Round 1 at once; nothing more until its slot (its Result plus the Run's hold) passes.
    let first = table.tick();
    assert_eq!(of(&first, "run_round").len(), 1, "{first:?}");
    assert_eq!(of(&first, "committed").len(), 1);
    assert_eq!(of(&first, "outcome_determined").len(), 1);
    let reveal = of(&first, "outcome_determined")[0]["reveal_at"]
        .as_u64()
        .unwrap_or_default();
    let next = first
        .iter()
        .find(|e| e["kind"] == "run_round")
        .and_then(|e| e["next_at"].as_u64())
        .unwrap_or_default();
    assert!(
        (T0 + 14_000..=T0 + 15_600).contains(&reveal),
        "Normal Result window"
    );
    assert!(next > reveal, "the next round waits for this one's Result");
    table.now.set(next - 1);
    assert!(
        of(&table.tick(), "run_round").is_empty(),
        "not before its slot"
    );
    table.now.set(next);
    assert_eq!(of(&table.tick(), "run_round").len(), 1);

    let done = table.play_out();
    let summary = &done["summary"];
    assert_eq!(summary["played"], 10);
    assert_eq!(summary["ended"], "completed");
    assert_eq!(summary["expected"], "-1000/19");
    let net = summary["net"].as_i64().unwrap_or_default();
    assert_eq!(
        table.available(),
        before + net,
        "the reservation is returned"
    );
    let text = summary["text"].as_str().unwrap_or_default();
    assert!(text.starts_with("×10 · Net "), "{text}");
    assert!(text.contains(" · expected −0.53"), "{text}");
    assert!(table.state()["run"].is_null());
    assert_eq!(table.state()["phase"], "open");
    assert_eq!(table.state()["last_run"]["played"], 10);
    // The book stays on the felt for another Run.
    assert_eq!(table.state()["book"]["red"], 100);
}

#[test]
fn a_run_whose_projection_is_older_than_60_s_or_of_another_book_is_refused_quote_changed() {
    let mut table = Table::new(2);
    table.book(100, &["red"]);
    let projection_id = table.project(10);
    table.economy.set(UnixTime(START.0 + 61));
    let stale = table.call(
        "test",
        Command::Run {
            runs: 10,
            projection_id: projection_id.clone(),
        },
    );
    assert_eq!(stale["refused"]["rule"], "quote_changed", "{stale}");

    let fresh = table.project(10);
    table.book(100, &["black"]);
    let other_book = table.call(
        "test",
        Command::Run {
            runs: 10,
            projection_id: fresh.clone(),
        },
    );
    assert_eq!(
        other_book["refused"]["rule"], "quote_changed",
        "{other_book}"
    );
    let ten = table.project(10);
    let other_length = table.call(
        "test",
        Command::Run {
            runs: 20,
            projection_id: ten,
        },
    );
    assert_eq!(other_length["refused"]["rule"], "quote_changed");
    assert!(table.state()["run"].is_null(), "nothing started");
}

#[test]
fn set_rate_mid_run_applies_from_the_next_round() {
    let mut table = Table::new(3);
    table.book(100, &["red"]);
    table.run("test", 5);
    let first = table.tick();
    assert_eq!(of(&first, "committed")[0]["rate"], "normal");
    table.call("test", Command::SetRate { rate: Rate::Turbo });
    let next = table.state()["run"]["next_at"].as_u64().unwrap_or_default();
    table.now.set(next);
    let second = table.tick();
    let committed = of(&second, "committed")[0].clone();
    assert_eq!(committed["rate"], "turbo");
    let reveal = of(&second, "outcome_determined")[0]["reveal_at"]
        .as_u64()
        .unwrap_or_default();
    let offset = reveal - committed["at"].as_u64().unwrap_or_default();
    assert!(
        (7_300..=8_400).contains(&offset),
        "Turbo Result window, {offset}"
    );
}

#[test]
fn pause_holds_the_run_between_rounds_and_resume_continues_it() {
    let mut table = Table::new(4);
    table.book(100, &["red"]);
    table.run("test", 4);
    table.tick();
    // The caller has read the round the tick played (MB-47: a page ends with its round, so a
    // caller still behind it reads the pause on its next page).
    read_pages(&mut table, "test", None);
    let paused = table.call("test", Command::PauseRun);
    assert_eq!(
        of(
            paused["events"].as_array().map_or(&[][..], Vec::as_slice),
            "run_paused"
        )[0]["before_round"],
        2
    );
    table.advance(120_000);
    assert!(
        of(&table.tick(), "run_round").is_empty(),
        "a paused Run plays nothing"
    );
    let resumed = table.call("test", Command::ResumeRun);
    assert!(resumed.get("ok").is_some(), "{resumed}");
    assert_eq!(of(&table.tick(), "run_round").len(), 1);
    let done = table.play_out();
    assert_eq!(done["summary"]["played"], 4);
}

/// D130's stop controls at the longer lengths: a finishing Run plays one round a tick, so the
/// server answers between rounds and Esc (stop) during a ×1000 finish ends the Run before its
/// next round, returning the unspent reservation.
#[test]
fn a_stop_while_a_long_run_finishes_ends_it_before_its_next_round() {
    let mut table = Table::new(20);
    table.book(10, &["red"]);
    let before = table.available();
    let started = table.run("test", 1_000);
    assert_eq!(started["ok"]["runs"], 1_000, "{started}");
    assert_eq!(of(&table.tick(), "run_round").len(), 1, "round 1 at once");
    table.call("test", Command::FinishRun);
    assert_eq!(
        of(&table.tick(), "run_round").len(),
        1,
        "a finishing Run plays one round a tick"
    );
    let stopped = table.call("test", Command::StopRun);
    let summary = &stopped["ok"]["summary"];
    assert_eq!(summary["ended"], "stopped", "{stopped}");
    assert_eq!(summary["played"], 2);
    assert_eq!(summary["before_round"], 3);
    let net = summary["net"].as_i64().unwrap_or_default();
    assert_eq!(
        table.available(),
        before + net,
        "the reservation is returned"
    );
}

#[test]
fn finish_plays_every_remaining_round_now_in_order_and_returns_the_reservation() {
    let mut table = Table::new(5);
    table.book(100, &["red"]);
    let before = table.available();
    table.run("test", 10);
    table.tick();
    table.call("test", Command::FinishRun);
    // No presentation time passes: each tick plays the next round at once.
    let mut events = Vec::new();
    for _ in 0..20 {
        events.extend(table.tick());
        if !of(&events, "run_finished").is_empty() {
            break;
        }
    }
    let rounds: Vec<u64> = of(&events, "run_round")
        .iter()
        .filter_map(|e| e["index"].as_u64())
        .collect();
    assert_eq!(rounds, (2..=10).collect::<Vec<_>>());
    let done = of(&events, "run_finished");
    assert_eq!(done.len(), 1, "{:?}", kinds(&events));
    assert_eq!(done[0]["summary"]["ended"], "finished");
    let net = done[0]["summary"]["net"].as_i64().unwrap_or_default();
    assert_eq!(table.available(), before + net);
}

#[test]
fn stop_ends_the_run_before_its_next_round_and_returns_the_unspent_reservation() {
    let mut table = Table::new(6);
    table.book(100, &["red"]);
    let before = table.available();
    table.run("test", 10);
    let first = table.tick();
    let net = of(&first, "settled")[0]["net"].as_i64().unwrap_or_default();
    read_pages(&mut table, "test", None);
    let stopped = table.call("test", Command::StopRun);
    let events = stopped["events"].as_array().cloned().unwrap_or_default();
    let summary = &of(&events, "run_finished")[0]["summary"];
    assert_eq!(summary["ended"], "stopped");
    assert_eq!(summary["before_round"], 2);
    assert_eq!(summary["played"], 1);
    assert_eq!(summary["net"], net);
    assert!(
        summary["text"]
            .as_str()
            .is_some_and(|t| t.starts_with("Run stopped before round 2")),
        "{summary}"
    );
    assert_eq!(
        table.available(),
        before + net,
        "the unspent reservation is back"
    );
    table.advance(600_000);
    assert!(table.tick().is_empty(), "no round after a stop");
}

#[test]
fn a_browser_started_run_pauses_2_s_after_its_tab_is_hidden_and_resumes_on_return() {
    let mut table = Table::new(7);
    table.book(100, &["red"]);
    table.run("ws-1", 5);
    table.tick();
    table.call("ws-1", Command::Presence { hidden: true });
    let hidden = table.now.get();
    let next = table.state()["run"]["next_at"].as_u64().unwrap_or_default();
    assert!(next > hidden + 2_000, "the next round is after the 2 s");
    table.now.set(hidden + 1_999);
    assert!(table.tick().is_empty());
    table.now.set(hidden + 2_000);
    let paused = table.tick();
    assert_eq!(
        of(&paused, "run_paused")[0]["reason"],
        "tab_hidden",
        "{paused:?}"
    );
    table.now.set(next + 60_000);
    assert!(of(&table.tick(), "run_round").is_empty());
    let shown = table.call("ws-1", Command::Presence { hidden: false });
    let events = shown["events"].as_array().cloned().unwrap_or_default();
    assert_eq!(of(&events, "run_resumed").len(), 1, "{shown}");
    assert_eq!(of(&table.tick(), "run_round").len(), 1);
}

#[test]
fn a_tab_hidden_when_a_run_ended_does_not_pause_the_next_run_on_a_visible_tab() {
    // Review finding: the page stops sending presence once no Run is open, so a tab that
    // was hidden while its Run ended, then shown, never sends `presence{hidden:false}`.
    let mut table = Table::new(18);
    table.book(100, &["red"]);
    table.run("ws-1", 2);
    table.tick();
    table.call("ws-1", Command::Presence { hidden: true });
    let done = table.call("ws-1", Command::FinishRun);
    assert!(
        done.get("ok").is_some() || done.get("events").is_some(),
        "{done}"
    );
    table.play_out_if_open();
    assert!(table.state()["run"].is_null(), "the Run has ended");
    // The tab is shown with no Run open: the page sends nothing.
    table.advance(10_000);
    table.book(100, &["red"]);
    let started = table.run("ws-1", 3);
    assert!(started.get("ok").is_some(), "{started}");
    let first = table.tick();
    assert!(of(&first, "run_paused").is_empty(), "{first:?}");
    assert_eq!(of(&first, "run_round").len(), 1, "{first:?}");
    table.advance(5_000);
    assert!(of(&table.tick(), "run_paused").is_empty());
    let done = table.play_out();
    assert_eq!(done["summary"]["played"], 3, "{done}");
}

#[test]
fn resume_after_a_pause_is_not_re_paused_by_a_hidden_flag_left_from_an_earlier_run() {
    let mut table = Table::new(19);
    table.book(100, &["red"]);
    table.run("ws-1", 1);
    table.call("ws-1", Command::Presence { hidden: true });
    table.play_out();
    table.book(100, &["red"]);
    table.run("ws-1", 4);
    table.tick();
    table.call("ws-1", Command::PauseRun);
    table.advance(5_000);
    table.call("ws-1", Command::ResumeRun);
    let events = table.tick();
    assert!(of(&events, "run_paused").is_empty(), "{events:?}");
}

#[test]
fn an_mcp_started_run_does_not_pause_on_visibility() {
    let mut table = Table::new(8);
    table.book(100, &["red"]);
    table.run("mcp-1", 3);
    table.tick();
    table.call("ws-1", Command::Presence { hidden: true });
    table.advance(5_000);
    assert!(of(&table.tick(), "run_paused").is_empty());
    let done = table.play_out();
    assert_eq!(done["summary"]["played"], 3);
}

#[test]
fn the_longest_run_budget_refuses_naming_the_rule_and_room_and_writes_nothing() {
    let budgets = edge_table_server::server::RunBudgets {
        longest_run: Some(20),
        ..Default::default()
    };
    let mut table = Table::with(9, |s| s.with_budgets(budgets));
    table.book(100, &["red"]);
    let before = table.available();
    let seq = table.state()["seq"].as_u64();
    let refused = table.run("test", 21);
    assert_eq!(refused["budget"]["rule"], "longest_run", "{refused}");
    assert_eq!(refused["budget"]["remaining"], 20);
    assert_eq!(
        table.state()["seq"].as_u64(),
        seq.map(|s| s + 1),
        "only the refusal"
    );
    assert_eq!(table.available(), before);
    assert!(table.run("test", 20).get("ok").is_some());
}

#[test]
fn the_max_profit_per_hour_budget_refuses_naming_the_rule_and_room_and_writes_nothing() {
    let budgets = edge_table_server::server::RunBudgets {
        max_profit_per_edge_hour: Some(10_000),
        ..Default::default()
    };
    let mut table = Table::with(10, |s| s.with_budgets(budgets));
    // A straight-up of 1.00: 3,500 of max profit a round, so three rounds pass the budget.
    table.book(100, &["straight-17"]);
    let refused = table.run("test", 3);
    assert_eq!(
        refused["budget"]["rule"], "max_profit_per_edge_hour",
        "{refused}"
    );
    assert_eq!(refused["budget"]["remaining"], 10_000);
    assert_eq!(refused["budget"]["used"], 0);
    assert!(refused["budget"]["resets_at"].is_i64());
    assert!(table.state()["run"].is_null());
    assert!(table.run("test", 2).get("ok").is_some(), "7,000 fits");
}

/// D130: the table offers flat Runs up to the local ledger's 10,000 rounds; `run` one round
/// longer is refused naming the ceiling, and exactly at it the Run starts.
#[test]
fn a_length_above_the_committed_ceiling_is_refused_naming_the_ceiling() {
    let mut table = Table::new(11);
    table.book(10, &["red"]);
    assert_eq!(table.state()["table"]["runs"]["committable"], 10_000);
    let refused = table.run("test", 10_001);
    assert_eq!(refused["refused"]["rule"], "run_length", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], 10_000);
    let started = table.run("test", 10_000);
    assert_eq!(started["ok"]["runs"], 10_000, "{started}");
}

#[test]
fn run_rounds_enter_the_sessions_spin_history() {
    let mut table = Table::new(12);
    table.book(100, &["red"]);
    table.run("test", 3);
    table.play_out();
    let reply = table.call("test", Command::Statistics { window: 50 });
    assert_eq!(
        reply["ok"]["statistics"]["history"]
            .as_array()
            .map(Vec::len),
        Some(3),
        "{reply}"
    );
}

#[test]
fn the_same_run_from_a_browser_and_over_mcp_gives_an_equal_canonical_journal() {
    let journal = |caller: &str| {
        let mut table = Table::new(13);
        table.book(100, &["red", "split-17-20"]);
        let started = table.run(caller, 10);
        assert!(started.get("ok").is_some(), "{started}");
        table.play_out();
        canonical_journal(table.server.transcript())
    };
    let browser = journal("ws-1");
    let mcp = journal("mcp-1");
    assert!(browser.len() > 10);
    assert_eq!(browser, mcp);
}

/// The local ledger behind the seam, but its Run session refuses round `refuse_at` with
/// A2 (another identity took the hour's room), its Run quote overflows, or it reports
/// another ledger's ceiling.
struct Capacity {
    ledger: LocalLedger,
    refuse_at: Option<u32>,
    overflow: bool,
    rounds: u32,
    /// The ceiling a backend reports in place of the local ledger's (devnet's, say).
    ceiling: Option<u32>,
}

mod capacity {
    use super::Capacity;
    use craps_terminal::economy::quote::{types::QuoteRequest, validate::ValidateBook};
    use edge_table_server::{
        backend::{
            AccountOp, AccountResult, Admissibility, BackendError, BackendRefusal, IdentityId,
            Intent, LedgerBackend, Lifecycle, LiveLimit, QuoteView, RunQuoteView, RunRoundStep,
            RunStarted,
        },
        protocol::Unit,
    };

    impl LedgerBackend for Capacity {
        fn name(&self) -> &'static str {
            "local"
        }
        fn currency(&self) -> Unit {
            self.ledger.currency()
        }
        fn quote(
            &self,
            identity: IdentityId,
            book: &QuoteRequest,
            rules: &dyn ValidateBook,
        ) -> Result<QuoteView, BackendError> {
            self.ledger.quote(identity, book, rules)
        }
        fn live_limit(
            &self,
            identity: IdentityId,
            leg: &QuoteRequest,
            rules: &dyn ValidateBook,
        ) -> Result<LiveLimit, BackendError> {
            self.ledger.live_limit(identity, leg, rules)
        }
        fn admit(
            &mut self,
            identity: IdentityId,
            book: &QuoteRequest,
        ) -> Result<Intent, BackendError> {
            self.ledger.admit(identity, book)
        }
        fn lifecycle(&mut self, intent: Intent) -> Vec<Lifecycle> {
            self.ledger.lifecycle(intent)
        }
        fn account(
            &mut self,
            identity: IdentityId,
            op: AccountOp,
        ) -> Result<AccountResult, BackendError> {
            self.ledger.account(identity, op)
        }
        fn run_ceiling(&self) -> u32 {
            self.ceiling.unwrap_or_else(|| self.ledger.run_ceiling())
        }
        fn quote_run(
            &self,
            identity: IdentityId,
            book: &QuoteRequest,
            rounds: u32,
        ) -> Result<RunQuoteView, BackendError> {
            let mut view = self.ledger.quote_run(identity, book, rounds)?;
            if self.overflow {
                view.admissibility = Admissibility::Refused(BackendRefusal {
                    reason: "quote_overflow".into(),
                    rule: "quote_overflow".into(),
                    live_limit: None,
                });
            }
            Ok(view)
        }
        fn start_run(
            &mut self,
            identity: IdentityId,
            book: &QuoteRequest,
            rounds: u32,
        ) -> Result<Result<RunStarted, BackendRefusal>, BackendError> {
            self.ledger.start_run(identity, book, rounds)
        }
        fn run_round(&mut self, identity: IdentityId) -> Result<RunRoundStep, BackendError> {
            if self.refuse_at == Some(self.rounds + 1) {
                self.ledger.stop_run(identity)?;
                return Ok(RunRoundStep::Stopped {
                    before_round: self.rounds + 1,
                    refusal: BackendRefusal {
                        reason: "A2 hourly max profit".into(),
                        rule: "A2".into(),
                        live_limit: Some(120),
                    },
                });
            }
            let step = self.ledger.run_round(identity)?;
            if matches!(step, RunRoundStep::Played { .. }) {
                self.rounds += 1;
            }
            Ok(step)
        }
        fn run_reserved(&self, identity: IdentityId) -> i64 {
            self.ledger.run_reserved(identity)
        }
        fn stop_run(&mut self, identity: IdentityId) -> Result<Option<u32>, BackendError> {
            self.ledger.stop_run(identity)
        }
    }
}

fn capacity_table(seed: u8, refuse_at: Option<u32>, overflow: bool) -> Table {
    capacity_table_at(seed, refuse_at, overflow, None)
}

fn capacity_table_at(
    seed: u8,
    refuse_at: Option<u32>,
    overflow: bool,
    ceiling: Option<u32>,
) -> Table {
    let economy = ScriptedClock::at(START);
    let ledger = LocalLedger::development(economy.clone(), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let projector = edge_table_server::projection::Projector::spawn(
        ledger.quote_service(),
        edge_table_server::projection::ProjectorConfig::default(),
    )
    .unwrap_or_else(|e| unreachable!("projector: {e}"));
    let now = Rc::new(Cell::new(T0));
    let clock = Rc::clone(&now);
    let backend = Capacity {
        ledger,
        refuse_at,
        overflow,
        rounds: 0,
        ceiling,
    };
    let server = TableServer::new(
        Box::new(backend),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "human".into(),
        },
        Box::new(economy.clone()),
    )
    .with_projection(projector, 600_000)
    .with_presentation_clock(Box::new(move || clock.get()));
    let mut table = Table {
        server,
        economy,
        now,
    };
    table.call(
        "test",
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    table
}

#[test]
fn a_capacity_refusal_mid_run_stops_it_before_that_round_with_the_reason() {
    let mut table = capacity_table(14, Some(3), false);
    table.book(100, &["red"]);
    let before = table.available();
    table.run("test", 10);
    let done = table.play_out();
    let summary = &done["summary"];
    assert_eq!(summary["played"], 2);
    assert_eq!(summary["ended"], "refused");
    assert_eq!(summary["before_round"], 3);
    assert_eq!(summary["refusal"]["rule"], "A2");
    assert_eq!(summary["refusal"]["live_limit"], 120);
    assert!(
        summary["text"].as_str().is_some_and(
            |t| t.starts_with("Run stopped before round 3: A2 hourly max profit · ×10")
        ),
        "{summary}"
    );
    let net = summary["net"].as_i64().unwrap_or_default();
    assert_eq!(
        table.available(),
        before + net,
        "the reservation is returned"
    );
}

#[test]
fn a_run_quote_overflow_is_refused_quote_overflow_and_writes_nothing() {
    let mut table = capacity_table(15, None, true);
    table.book(100, &["red"]);
    let before = table.available();
    let refused = table.run("test", 10);
    assert_eq!(refused["refused"]["rule"], "quote_overflow", "{refused}");
    let events = refused["events"].as_array().cloned().unwrap_or_default();
    assert_eq!(kinds(&events), ["refused"], "only the refusal itself");
    assert!(table.state()["run"].is_null());
    assert_eq!(table.available(), before);
    table.advance(60_000);
    assert!(table.tick().is_empty());
}

#[test]
fn a_transcript_with_a_paused_and_resumed_run_replays_to_the_same_events() {
    let mut table = Table::new(16);
    table.book(100, &["red"]);
    table.run("ws-1", 4);
    table.tick();
    table.call("ws-1", Command::PauseRun);
    table.call("ws-1", Command::ResumeRun);
    table.call("ws-1", Command::Presence { hidden: true });
    table.advance(2_000);
    table.tick();
    table.call("ws-1", Command::Presence { hidden: false });
    table.play_out();
    let records = table.server.transcript().to_vec();

    let mut fresh = Table::new(16);
    let replayed =
        edge_table_server::transcript::replay(&records[1..], &mut fresh.server, &fresh.economy);
    assert_eq!(replayed, Ok(()));
    assert_eq!(
        canonical_journal(fresh.server.transcript()),
        canonical_journal(&records)
    );
}

#[test]
fn the_composer_readout_shows_the_identitys_remaining_run_budgets() {
    let budgets = edge_table_server::server::RunBudgets {
        longest_run: Some(50),
        max_profit_per_edge_hour: Some(100_000),
        books_per_edge_hour: Some(500),
    };
    let mut table = Table::with(17, |s| s.with_budgets(budgets));
    table.book(100, &["red"]);
    let first = table.call(
        "test",
        Command::Project(ProjectArgs {
            runs: 10,
            book: None,
        }),
    );
    let shown = &first["ok"]["run_budgets"];
    assert_eq!(
        shown["committable"], 50,
        "the shorter of the ceiling and longest_run: {first}"
    );
    assert_eq!(shown["longest_run"], 50);
    assert_eq!(shown["max_profit_per_edge_hour"]["remaining"], 100_000);
    assert_eq!(shown["books_per_edge_hour"]["remaining"], 500);
    table.run("test", 10);
    let after = table.call(
        "test",
        Command::Project(ProjectArgs {
            runs: 10,
            book: None,
        }),
    );
    // 1.00 on red: 100 of max profit a round, the whole Run's charged at its start.
    assert_eq!(
        after["ok"]["run_budgets"]["max_profit_per_edge_hour"]["remaining"],
        99_000
    );
}

#[test]
fn the_books_per_hour_budget_refuses_a_run_whose_rounds_this_hour_pass_it_and_writes_nothing() {
    let budgets = edge_table_server::server::RunBudgets {
        books_per_edge_hour: Some(5),
        ..Default::default()
    };
    let mut table = Table::with(18, |s| s.with_budgets(budgets));
    table.book(100, &["red"]);
    let before = table.available();
    // Ten Normal rounds all start well inside the hour; five are allowed.
    let refused = table.run("test", 10);
    assert_eq!(
        refused["budget"]["rule"], "books_per_edge_hour",
        "{refused}"
    );
    assert_eq!(refused["budget"]["remaining"], 5);
    assert!(table.state()["run"].is_null());
    assert_eq!(table.available(), before);
    assert!(table.run("test", 5).get("ok").is_some(), "five fit");
}

/// Reads every page of `caller`'s events from `since`, returning the events in order and the
/// last reply.
fn read_pages(table: &mut Table, caller: &str, mut since: Option<u64>) -> (Vec<Value>, Value) {
    let mut events = Vec::new();
    for _ in 0..1_000 {
        let reply = table.call(caller, Command::Events { since });
        let bytes = serde_json::to_vec(&reply).map_or(0, |v| v.len());
        // MCP carries a reply twice (structured and as text) in a body capped at 1 MiB.
        assert!(
            2 * bytes < edge_table_server::http::MAX_BODY,
            "a reply of {bytes} bytes outgrows the transport"
        );
        let page = reply["events"].as_array().cloned().unwrap_or_default();
        let last = page.last().and_then(|e| e["seq"].as_u64());
        // MB-41: a page never ends inside a round, even past the soft size.
        for intent in opened(&page) {
            assert!(
                page.iter()
                    .any(|e| (e["kind"] == "credited" || e["kind"] == "refused")
                        && e["intent"] == intent),
                "round {intent} closes on its page"
            );
        }
        events.extend(page);
        if last.is_none_or(|seq| Some(seq) == reply["seq"].as_u64()) {
            return (events, reply);
        }
        // An explicit reader reads on from the page's last event; an implicit one (no
        // `since`) relies on its cursor, which the reply moved there.
        since = since.and(last);
    }
    unreachable!("the pages never reached the head")
}

/// D130's larger workloads over the agent protocol: a long Run's events arrive in pages a
/// transport can carry, from a given sequence or since the caller's last call, without a gap
/// or a repeat, and folding them gives the served snapshot.
#[test]
fn a_long_runs_events_arrive_in_pages_a_transport_carries_and_fold_to_the_snapshot() {
    use edge_table_server::protocol::{PublicEvent, Snapshot};
    let mut table = Table::new(22);
    let targets: Vec<String> = (1..=10).map(|n| format!("straight-{n}")).collect();
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    table.book(10, &targets);
    table.call("agent", Command::State);
    // Ten legs a round for 600 rounds: about 3,600 events, 650 KB of them.
    let started = table.run("test", 600);
    assert_eq!(started["ok"]["runs"], 600, "{started}");
    table.call("test", Command::FinishRun);
    let done = table.play_out();
    assert_eq!(done["summary"]["played"], 600);

    let (all, last) = read_pages(&mut table, "reader", Some(0));
    let seqs: Vec<u64> = all.iter().filter_map(|e| e["seq"].as_u64()).collect();
    let head = last["seq"].as_u64().unwrap_or_default();
    assert_eq!(
        seqs,
        (1..=head).collect::<Vec<_>>(),
        "every event once, in order"
    );
    let events: Vec<PublicEvent> =
        serde_json::from_value(Value::Array(all)).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        last["state"],
        "the snapshot is the fold of every page"
    );

    // The agent's cursor stood before the Run: its next calls page on from there.
    let (since_last, _) = read_pages(&mut table, "agent", None);
    let first = since_last
        .first()
        .and_then(|e| e["seq"].as_u64())
        .unwrap_or_default();
    let seqs: Vec<u64> = since_last
        .iter()
        .filter_map(|e| e["seq"].as_u64())
        .collect();
    assert_eq!(
        seqs,
        (first..=head).collect::<Vec<_>>(),
        "no gap and no repeat"
    );
    assert!(seqs.len() > 600 * 6, "the whole Run: {}", seqs.len());
}

/// The events of every page `caller` reads from its cursor until it reaches the head, each
/// page with the reply that carried it.
fn pages(table: &mut Table, caller: &str) -> Vec<(Vec<Value>, Value)> {
    let mut pages = Vec::new();
    for _ in 0..2_000 {
        let reply = table.call(caller, Command::Events { since: None });
        let page = reply["events"].as_array().cloned().unwrap_or_default();
        let last = page.last().and_then(|e| e["seq"].as_u64());
        let done = last.is_none_or(|seq| Some(seq) == reply["seq"].as_u64());
        pages.push((page, reply));
        if done {
            return pages;
        }
    }
    unreachable!("the pages never reached the head")
}

/// The round a page opens, by its opening event's intent (`committed` or `decided`).
fn opened(page: &[Value]) -> Vec<u64> {
    page.iter()
        .filter(|e| e["kind"] == "committed" || e["kind"] == "decided")
        .filter_map(|e| e["intent"].as_u64())
        .collect()
}

/// MB-41 (Codex review codex-4372e70e, findings 1 and 2): a page holds one round whole. A
/// caller behind two rounds another caller played reads them in two pages, each with its
/// round from `committed` to `credited` and the snapshot as of its last event, so a reader
/// that plans one reveal per reply plans each round once with its own result and the balance
/// before the next.
#[test]
fn a_caller_behind_two_rounds_reads_one_round_a_page_with_the_snapshot_at_its_end() {
    use edge_table_server::protocol::{PublicEvent, Snapshot};
    let mut table = Table::new(31);
    table.call("browser", Command::State);
    table.book(100, &["red"]);
    for _ in 0..2 {
        let committed = table.call("test", Command::Commit { quote_id: None });
        assert!(committed.get("ok").is_some(), "{committed}");
        table.call("test", Command::Rebet);
    }
    let read = pages(&mut table, "browser");
    let rounds: Vec<Vec<u64>> = read.iter().map(|(page, _)| opened(page)).collect();
    assert_eq!(
        rounds.iter().filter(|r| !r.is_empty()).count(),
        2,
        "two rounds, one a page: {rounds:?}"
    );
    let (everything, _) = read_pages(&mut table, "journal", Some(0));
    let journal: Vec<PublicEvent> =
        serde_json::from_value(Value::Array(everything)).unwrap_or_else(|e| unreachable!("{e}"));
    for (page, reply) in &read {
        assert!(opened(page).len() <= 1, "one round a page: {page:?}");
        if let Some(intent) = opened(page).first() {
            assert!(
                page.iter()
                    .any(|e| e["kind"] == "credited" && e["intent"] == *intent),
                "the round is whole: {page:?}"
            );
        }
        let end = page
            .last()
            .and_then(|e| e["seq"].as_u64())
            .unwrap_or_default();
        let until: Vec<PublicEvent> = journal.iter().filter(|e| e.seq <= end).cloned().collect();
        let behind = Some(end) < reply["seq"].as_u64();
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&until)).unwrap_or_default(),
            if behind {
                reply["page_state"].clone()
            } else {
                reply["state"].clone()
            },
            "the page's snapshot is the journal folded to its last event"
        );
        assert_eq!(
            reply["state"]["seq"], reply["seq"],
            "the reply's state is the table at the head (Codex review of MB-41, finding 1)"
        );
    }
}

/// Codex review of MB-41, finding 1: a caller behind N rounds reads the table as it stands.
/// `state`, and the reply to any command it sends (here a quote), carry the
/// snapshot at the head, its balance the ledger's now, while its events still arrive a round
/// a page, each short page with the snapshot as of its last event in `page_state`.
#[test]
fn a_caller_behind_rounds_reads_the_head_snapshot_from_state_and_every_reply() {
    let mut table = Table::new(33);
    table.call("agent", Command::State);
    table.book(100, &["red"]);
    for _ in 0..3 {
        let committed = table.call("test", Command::Commit { quote_id: None });
        assert!(committed.get("ok").is_some(), "{committed}");
        table.call("test", Command::Rebet);
    }
    let head = table.call("observer", Command::State);
    let state = table.call("agent", Command::State);
    assert_eq!(
        state["state"], head["state"],
        "state is the head's: {state}"
    );
    assert_eq!(state["state"]["seq"], state["seq"]);
    assert_eq!(
        opened(state["events"].as_array().map_or(&[][..], Vec::as_slice)).len(),
        1
    );
    let end = state["events"]
        .as_array()
        .and_then(|page| page.last())
        .and_then(|e| e["seq"].as_u64());
    assert!(
        end < state["seq"].as_u64(),
        "the agent is still behind: {state}"
    );
    assert_eq!(state["page_state"]["seq"].as_u64(), end, "{state}");
    assert_ne!(
        state["page_state"]["balance"], head["state"]["balance"],
        "the page's balance is the first round's, not the head's"
    );
    let quote = table.call("agent", Command::Quote);
    assert_eq!(
        quote["state"]["balance"], head["state"]["balance"],
        "{quote}"
    );
    assert_eq!(quote["state"]["seq"], quote["seq"]);
    let read = pages(&mut table, "agent");
    let (_, last) = read.last().unwrap_or_else(|| unreachable!("a page"));
    assert!(
        last.get("page_state").is_none(),
        "at the head no page_state: {last}"
    );
    assert_eq!(last["state"]["balance"], head["state"]["balance"]);
}

/// MB-41: no page ends inside a round, even past the soft reply size: every page of a long
/// Run read from the start holds at most one round, from its `committed` to its close.
#[test]
fn a_long_runs_pages_never_end_inside_a_round() {
    let mut table = Table::new(32);
    let targets: Vec<String> = (1..=10).map(|n| format!("straight-{n}")).collect();
    let targets: Vec<&str> = targets.iter().map(String::as_str).collect();
    table.book(10, &targets);
    table.call("reader", Command::State);
    let started = table.run("test", 120);
    assert_eq!(started["ok"]["runs"], 120, "{started}");
    table.call("test", Command::FinishRun);
    table.play_out();
    let read = pages(&mut table, "reader");
    assert!(read.len() >= 120, "a page a round: {}", read.len());
    for (page, _) in &read {
        let rounds = opened(page);
        assert!(rounds.len() <= 1, "one round a page: {rounds:?}");
        if let Some(intent) = rounds.first() {
            let at = page
                .iter()
                .position(|e| e["kind"] == "committed")
                .unwrap_or_default();
            assert!(
                page[at..]
                    .iter()
                    .any(|e| (e["kind"] == "credited" || e["kind"] == "refused")
                        && e["intent"] == *intent),
                "round {intent} closes on its page"
            );
        }
    }
}

/// D130's devnet ceiling through the one Run executor (it holds any backend to the ceiling the
/// backend reports): a backend committing EDGE-2's devnet 1,000 offers ×1,000, refuses
/// ×1,001 naming it, and starts ×1,000. The devnet backend that reports it is CM-57's.
#[test]
fn the_executor_holds_a_backend_to_its_own_ceiling_such_as_devnets_1000() {
    use craps_terminal::economy::run_pricing::{RunCeilings, RunLedger};
    let devnet = RunCeilings::EDGE2.flat(RunLedger::Devnet);
    assert_eq!(devnet, 1_000);
    let mut table = capacity_table_at(23, None, false, Some(devnet));
    table.book(10, &["red"]);
    assert_eq!(table.state()["table"]["runs"]["committable"], 1_000);
    let refused = table.run("test", 1_001);
    assert_eq!(refused["refused"]["rule"], "run_length", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], 1_000);
    let started = table.run("test", 1_000);
    assert_eq!(started["ok"]["runs"], 1_000, "{started}");
    let stopped = table.call("test", Command::StopRun);
    assert_eq!(stopped["ok"]["summary"]["ended"], "stopped", "{stopped}");
}

/// The seam's project-page follow-up: `project`, like every command, answers with the caller's
/// next page and moves the caller's cursor, so a round another caller (MCP) settled reaches the
/// browser in its projection's reply, answered or refused, and the browser's next read is
/// empty. The shell takes that page in (`web/src/shell/run.test.ts`, projection replies).
#[test]
fn a_projection_carries_the_callers_next_page_and_moves_its_cursor() {
    for (seed, chips) in [(31, 1), (32, 0)] {
        let mut table = Table::new(seed);
        table.call("browser", Command::State);
        table.book(100, &["red"]);
        table.call("mcp", Command::Commit { quote_id: None });
        table.economy.advance(30);
        // A chip left on the felt makes the projection answer; none, refuse.
        if chips > 0 {
            table.call(
                "mcp",
                Command::Place {
                    target: "black".into(),
                    chips,
                },
            );
        }
        let reply = table.call(
            "browser",
            Command::Project(ProjectArgs {
                runs: 10,
                book: None,
            }),
        );
        let kinds: Vec<&str> = reply["events"]
            .as_array()
            .unwrap_or_else(|| unreachable!("events: {reply}"))
            .iter()
            .filter_map(|event| event["kind"].as_str())
            .collect();
        for kind in ["committed", "outcome_determined", "settled", "credited"] {
            assert!(
                kinds.contains(&kind),
                "{kind} missing from the projection's page: {kinds:?}"
            );
        }
        let answered = reply["ok"]["projection_id"].is_string();
        if chips > 0 {
            assert!(answered, "a book on the felt is projected: {reply}");
        } else {
            assert_eq!(reply["refused"]["rule"], "empty_book", "{reply}");
        }
        let mut next = table.call("browser", Command::Events { since: None });
        // A chip placed after the round is the next page's; then the cursor is at the head.
        if chips > 0 {
            next = table.call("browser", Command::Events { since: None });
        }
        assert_eq!(
            next["events"],
            serde_json::json!([]),
            "the projection moved the cursor past the round"
        );
    }
}

/// MB-66 (Codex review cb047100, finding 1): a short page carries the session's settlement
/// figures as of its own last event beside `page_state`, so the browser releases each round's
/// net at its own Result, not the head's. At the head the reply's `math` is the page's.
#[test]
fn each_short_page_carries_the_session_net_at_its_own_end() {
    let mut table = Table::new(33);
    table.call("agent", Command::State);
    table.book(100, &["red"]);
    for _ in 0..3 {
        let committed = table.call("test", Command::Commit { quote_id: None });
        assert!(committed.get("ok").is_some(), "{committed}");
        table.call("test", Command::Rebet);
    }
    let (everything, _) = read_pages(&mut table, "journal", Some(0));
    let read = pages(&mut table, "agent");
    let mut shorts = 0;
    let mut differs = 0;
    let mut texts = Vec::new();
    let mut heads = std::collections::BTreeMap::new();
    for (page, reply) in &read {
        if let Some(head) = reply["math"]["session"]["net"].as_i64() {
            heads.insert(head, reply["math"]["session"]["net_text"].clone());
        }
        let end = page
            .last()
            .and_then(|e| e["seq"].as_u64())
            .unwrap_or_default();
        let net: i64 = everything
            .iter()
            .filter(|e| e["seq"].as_u64().is_some_and(|s| s <= end) && e["kind"] == "settled")
            .filter_map(|e| e["net"].as_i64())
            .sum();
        if end < reply["seq"].as_u64().unwrap_or_default() {
            shorts += 1;
            assert_eq!(
                reply["page_math"]["session"]["net"].as_i64(),
                Some(net),
                "{reply}"
            );
            texts.push((net, reply["page_math"]["session"]["net_text"].clone()));
            if reply["page_math"]["session"]["net"] != reply["math"]["session"]["net"] {
                differs += 1;
            }
        } else {
            assert!(
                reply.get("page_math").is_none(),
                "at the head, math is the page's: {reply}"
            );
            assert_eq!(
                reply["math"]["session"]["net"].as_i64(),
                Some(net),
                "{reply}"
            );
        }
    }
    assert!(shorts >= 1, "the agent read short pages");
    assert!(
        differs >= 1,
        "an earlier page's net is not the head's (seed 33 nets differ)"
    );
    // A page's net text is the head's text for the same net, byte for byte.
    let mut compared = 0;
    for (net, text) in &texts {
        assert!(text.is_string(), "{text}");
        if let Some(head) = heads.get(net) {
            assert_eq!(text, head, "page_math net_text for {net} is the head's");
            compared += 1;
        }
    }
    assert!(compared >= 1, "a page's net was also served as a head's");
}

/// MB-66 extension (d): a short page folds the journal on from the last page's end, as
/// `state_at` does, so a long Run read a page at a time folds each event once, not the
/// whole journal on every page.
#[test]
fn a_short_page_costs_no_journal_fold_from_the_start() {
    let mut table = Table::new(33);
    table.call("agent", Command::State);
    table.book(100, &["red"]);
    for _ in 0..24 {
        let committed = table.call("test", Command::Commit { quote_id: None });
        assert!(committed.get("ok").is_some(), "{committed}");
        table.call("test", Command::Rebet);
    }
    let read = pages(&mut table, "agent");
    let shorts = read
        .iter()
        .filter(|(page, reply)| page.last().and_then(|e| e["seq"].as_u64()) < reply["seq"].as_u64())
        .count();
    assert!(shorts >= 10, "a long Run reads many short pages: {shorts}");
    let head = read
        .last()
        .and_then(|(_, r)| r["seq"].as_u64())
        .unwrap_or_default();
    // The fold counter exists in debug builds only.
    #[cfg(debug_assertions)]
    {
        let folded = table.server.page_math_folds();
        assert!(
            folded as u64 <= head,
            "{folded} events folded for {shorts} short pages over a journal of {head}: each at most once"
        );
    }
    #[cfg(not(debug_assertions))]
    let _ = head;
}

#[test]
fn page_math_writes_a_loss_with_the_heads_minus_sign() {
    let unit = Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    };
    assert_eq!(
        PageMath::new(-53, &unit).session.net_text,
        "\u{2212}0.53 CMLOC"
    );
    assert_eq!(PageMath::new(1_250, &unit).session.net_text, "12.50 CMLOC");
    assert_eq!(PageMath::new(0, &unit).session.net_text, "0.00 CMLOC");
    let whole = Unit {
        symbol: "CHIP".into(),
        atomic_per_unit: 1,
    };
    assert_eq!(PageMath::new(-7, &whole).session.net_text, "\u{2212}7 CHIP");
}

// Operator-only diagnostic appended to an isolated copy of the existing Run integration fixture.
mod fault_injected_run_stop {
    use super::*;
    use craps_terminal::economy::quote::{types::QuoteRequest, validate::ValidateBook};
    use edge_table_server::backend::{
        AccountOp, AccountResult, BackendError, BackendRefusal, IdentityId, Intent, LedgerBackend,
        Lifecycle, LiveLimit, QuoteView, RunQuoteView, RunRoundStep, RunStarted,
    };

    struct AccountFailure {
        ledger: LocalLedger,
        fail: Rc<Cell<bool>>,
        stops: Rc<Cell<u32>>,
    }
    impl LedgerBackend for AccountFailure {
        fn name(&self) -> &'static str {
            "local"
        }
        fn currency(&self) -> Unit {
            self.ledger.currency()
        }
        fn quote(
            &self,
            id: IdentityId,
            book: &QuoteRequest,
            rules: &dyn ValidateBook,
        ) -> Result<QuoteView, BackendError> {
            self.ledger.quote(id, book, rules)
        }
        fn live_limit(
            &self,
            id: IdentityId,
            leg: &QuoteRequest,
            rules: &dyn ValidateBook,
        ) -> Result<LiveLimit, BackendError> {
            self.ledger.live_limit(id, leg, rules)
        }
        fn admit(&mut self, id: IdentityId, book: &QuoteRequest) -> Result<Intent, BackendError> {
            self.ledger.admit(id, book)
        }
        fn lifecycle(&mut self, intent: Intent) -> Vec<Lifecycle> {
            self.ledger.lifecycle(intent)
        }
        fn account(
            &mut self,
            id: IdentityId,
            op: AccountOp,
        ) -> Result<AccountResult, BackendError> {
            if self.fail.get() && matches!(op, AccountOp::Read) {
                return Err(BackendError("injected account-read failure".into()));
            }
            self.ledger.account(id, op)
        }
        fn run_ceiling(&self) -> u32 {
            self.ledger.run_ceiling()
        }
        fn quote_run(
            &self,
            id: IdentityId,
            book: &QuoteRequest,
            rounds: u32,
        ) -> Result<RunQuoteView, BackendError> {
            self.ledger.quote_run(id, book, rounds)
        }
        fn start_run(
            &mut self,
            id: IdentityId,
            book: &QuoteRequest,
            rounds: u32,
        ) -> Result<Result<RunStarted, BackendRefusal>, BackendError> {
            self.ledger.start_run(id, book, rounds)
        }
        fn run_round(&mut self, id: IdentityId) -> Result<RunRoundStep, BackendError> {
            self.ledger.run_round(id)
        }
        fn run_reserved(&self, id: IdentityId) -> i64 {
            self.ledger.run_reserved(id)
        }
        fn stop_run(&mut self, id: IdentityId) -> Result<Option<u32>, BackendError> {
            self.stops.set(self.stops.get() + 1);
            self.ledger.stop_run(id)
        }
    }
    #[test]
    fn diagnostic_stop_account_failure_remains_retryable() {
        let economy = ScriptedClock::at(START);
        let ledger = LocalLedger::development(economy.clone(), [19; 32]).unwrap();
        let projector = edge_table_server::projection::Projector::spawn(
            ledger.quote_service(),
            edge_table_server::projection::ProjectorConfig::default(),
        )
        .unwrap();
        let fail = Rc::new(Cell::new(false));
        let stops = Rc::new(Cell::new(0));
        let now = Rc::new(Cell::new(T0));
        let clock = Rc::clone(&now);
        let server = TableServer::new(
            Box::new(AccountFailure {
                ledger,
                fail: Rc::clone(&fail),
                stops: Rc::clone(&stops),
            }),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "human".into(),
            },
            Box::new(economy.clone()),
        )
        .with_projection(projector, 600_000)
        .with_presentation_clock(Box::new(move || clock.get()));
        let mut table = Table {
            server,
            economy,
            now,
        };
        table.call(
            "test",
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        );
        table.book(10, &["red"]);
        let started = table.run("test", 2);
        assert!(
            started["ok"].is_object(),
            "run must actually start: {started}"
        );
        fail.set(true);
        let stopped = table.call("test", Command::StopRun);
        assert_eq!(stops.get(), 1);
        assert_eq!(
            table.server.tick(),
            0,
            "no extra round after confirmed stop"
        );
        assert_eq!(
            table.call("test", Command::ResumeRun)["refused"]["rule"],
            "run_end_pending"
        );
        assert_eq!(
            table.call("test", Command::FinishRun)["refused"]["rule"],
            "run_end_pending"
        );
        assert_eq!(
            table.call(
                "test",
                Command::RunStep {
                    step: edge_table_server::run::RunStep::Round
                }
            )["refused"]["rule"],
            "run_end_pending"
        );
        assert_eq!(
            table.call("test", Command::StopRun)["refused"]["rule"],
            "backend_error"
        );
        assert_eq!(
            stops.get(),
            1,
            "failed account retry cannot repeat backend stop"
        );
        assert_eq!(
            stopped["refused"]["rule"], "backend_error",
            "fault reached stop: {stopped}"
        );
        assert!(
            !table.state()["run"].is_null(),
            "public run remains open after failed stop"
        );
        fail.set(false);
        let retried = table.call("test", Command::StopRun);
        assert_eq!(
            stops.get(),
            1,
            "confirmed backend stop must not be repeated"
        );
        assert!(
            retried["ok"].is_object(),
            "after transient account read failure the open run must be stoppable: {retried}"
        );
    }
    #[test]
    fn final_round_read_failure_retains_completed_outcome() {
        let economy = ScriptedClock::at(START);
        let ledger = LocalLedger::development(economy.clone(), [19; 32]).unwrap();
        let projector = edge_table_server::projection::Projector::spawn(
            ledger.quote_service(),
            edge_table_server::projection::ProjectorConfig::default(),
        )
        .unwrap();
        let fail = Rc::new(Cell::new(false));
        let stops = Rc::new(Cell::new(0));
        let now = Rc::new(Cell::new(T0));
        let clock = Rc::clone(&now);
        let server = TableServer::new(
            Box::new(AccountFailure {
                ledger,
                fail: Rc::clone(&fail),
                stops: Rc::clone(&stops),
            }),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "human".into(),
            },
            Box::new(economy.clone()),
        )
        .with_projection(projector, 600_000)
        .with_presentation_clock(Box::new(move || clock.get()));
        let mut table = Table {
            server,
            economy,
            now,
        };
        table.call(
            "test",
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        );
        table.book(10, &["red"]);
        let started = table.run("test", 1);
        assert!(started["ok"].is_object(), "run actually accepted");
        fail.set(true);
        assert_eq!(table.server.tick(), 1);
        assert_eq!(
            stops.get(),
            0,
            "completion is already confirmed; no backend stop"
        );
        assert_eq!(
            table.server.tick(),
            0,
            "pending finalization cannot play a new round"
        );
        fail.set(false);
        let reply = table.call("test", Command::StopRun);
        assert_eq!(
            stops.get(),
            0,
            "completion must not be stopped a second time"
        );
        assert_eq!(
            reply["ok"]["summary"]["ended"], "completed",
            "original ending preserved"
        );
        assert_eq!(reply["ok"]["summary"]["played"], 1);
    }
}
