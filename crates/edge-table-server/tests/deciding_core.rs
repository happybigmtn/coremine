//! Rounds that wait for the player, in the core (S4 slices 2-4), through
//! [`TableServer::execute`] with a test-only game, "Raise or Hold": a pot is committed, the
//! round offers `raise` (adding the pot again) and `hold`, and `hold` settles. It names no
//! game of the lobby and draws nothing, so the core's grammar, refusal order, request
//! replay, stage anchors and net are tested without any card protocol or economy owner.
use craps_terminal::{
    american_roulette::{economy, rules::Bet},
    economy::{
        clock::{ScriptedClock, UnixTime},
        quote::{types::QuoteRequest, validate::ValidateBook},
        run_draw::NativeRound,
    },
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    decide::{added_stake, DecideArgs, DecideRefusal, Offer, RequestId},
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote,
    },
    protocol::{EventBody, Phase, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::Step,
    server::{Command, Identity, TableServer},
    transcript::canonical_journal,
};
use serde_json::{json, Value};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

const GAME: &str = "raise-or-hold";
const POT: i64 = 100;
const GROSS: i64 = 300;

/// What the test can do to the fake: count its owner calls, refuse the next one as the
/// economy would, or fail after the owner acknowledged it.
#[derive(Clone, Default)]
struct Knobs {
    owner_calls: Rc<Cell<u32>>,
    refuse_next: Rc<Cell<bool>>,
    fail_after_ack: Rc<Cell<bool>>,
}

struct RaiseOrHold {
    knobs: Knobs,
    stake: i64,
    spendable: i64,
    raised: bool,
    rules: Box<dyn ValidateBook>,
}

fn offer(action: &str, stake: Option<i64>) -> Offer {
    Offer {
        action: action.into(),
        label: action.to_uppercase(),
        key: action.chars().next().unwrap_or('?'),
        target: Some("pot".into()),
        stake,
        room: None,
        unavailable: None,
    }
}

impl GameModule for RaiseOrHold {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        TableInfo {
            game: GAME.into(),
            name: "Raise or Hold".into(),
            backend: context.backend,
            unit: context.unit,
            chips: vec![POT],
            limits: TableLimits {
                stake_quantum: POT,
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
            GameCommand::Place { target, .. } if target == "pot" => {
                self.stake = POT;
                Ok(Edit::events(vec![EventBody::BookChanged {
                    command: "place".into(),
                    book: PublicBook::from([("pot".to_owned(), POT)]),
                    locked: std::collections::BTreeSet::new(),
                    total_bet: POT,
                    balance: self.spendable - POT,
                    reveal_at: None,
                }]))
            }
            _ => Err(Refusal::new("raise_or_hold", "Only the pot", None)),
        }
    }

    fn target_quote(&self, _target: &str) -> Result<TargetQuote, Refusal> {
        Err(Refusal::new("raise_or_hold", "No tooltips", None))
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(economy::request(&BTreeMap::from([(Bet::Red, self.stake)])))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        Ok(PublicBook::from([("pot".to_owned(), self.stake)]))
    }

    fn release(&mut self) {}

    fn outcome(&mut self, _outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(Refusal::new("raise_or_hold", "table-drawn", None))
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.spendable -= POT;
        Ok(vec![
            Step::Accepted {
                book_id: "77".into(),
                quote_id: "q-1".into(),
                stake: POT,
                fees: 0,
                expected_cost: "0".into(),
                credit: "0".into(),
                max_profit: 0,
                run: None,
            },
            Step::GameState {
                state: json!({"dealt": true}),
                offset_ms: Some(100),
            },
            Step::Offered {
                offers: vec![offer("raise", Some(POT)), offer("hold", None)],
            },
        ])
    }

    fn decide(&mut self, offer_taken: &Offer) -> Result<Vec<Step>, DecideRefusal> {
        if self.knobs.refuse_next.replace(false) {
            return Err(DecideRefusal::Economy(Refusal::new(
                "contingent_room",
                "The quote priced no more room",
                Some(0),
            )));
        }
        self.knobs.owner_calls.set(self.knobs.owner_calls.get() + 1);
        if self.knobs.fail_after_ack.get() {
            return Err(DecideRefusal::RecoveryRequired);
        }
        match offer_taken.action.as_str() {
            "raise" => {
                self.raised = true;
                self.spendable -= POT;
                let mut steps: Vec<Step> = added_stake(0, POT, "raise")?.into_iter().collect();
                steps.push(Step::GameState {
                    state: json!({"raised": true}),
                    offset_ms: Some(200),
                });
                steps.push(Step::Offered {
                    offers: vec![offer("hold", None)],
                });
                Ok(steps)
            }
            "hold" => {
                self.spendable += GROSS;
                Ok(vec![
                    Step::Outcome {
                        outcome: json!({"result": "win"}),
                        returns: PublicBook::from([("pot".to_owned(), GROSS)]),
                        offset_ms: 300,
                    },
                    Step::Settled {
                        book_id: None,
                        gross: GROSS,
                        paid_now: GROSS,
                        queued: 0,
                        offset_ms: None,
                    },
                    Step::Credited {
                        available: self.spendable,
                        offset_ms: None,
                    },
                ])
            }
            _ => Err(DecideRefusal::NotOffered),
        }
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }
}

fn server_with(knobs: &Knobs) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [5; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::new();
    let knobs = knobs.clone();
    games.register(
        TableListing {
            game: GAME.into(),
            name: "Raise or Hold".into(),
            round: "A pot, then raise or hold".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs: Availability::unavailable("a stub"),
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        }
        .table_drawn(),
        move || {
            Box::new(RaiseOrHold {
                knobs: knobs.clone(),
                stake: 0,
                spendable: 0,
                raised: false,
                rules: Box::new(economy::rules()),
            }) as Box<dyn GameModule>
        },
    );
    TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    )
}

/// Runs `command`; a [`decide`] built without a round (intent 0) is stamped with the round the
/// client sees now (`state.intent`), as every client sends it (BJ-25 #1).
fn run(server: &mut TableServer, mut command: Command) -> Value {
    if let Command::Decide(args) = &mut command {
        if args.intent == 0 {
            args.intent = server.snapshot().intent.unwrap_or_default();
        }
    }
    server.execute("test", command).to_json()
}

/// A `decide` on the pot; [`run`] names the round the client sees now.
fn decide(action: &str, revision: u32, request: &str) -> Command {
    Command::Decide(DecideArgs {
        action: action.into(),
        target: Some("pot".into()),
        intent: 0,
        revision,
        request: RequestId::parse(request).unwrap_or_else(|e| unreachable!("{e}")),
    })
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// A server at the deciding round: table open, pot placed, committed.
fn deciding(knobs: &Knobs) -> (TableServer, Value) {
    let mut server = server_with(knobs);
    run(&mut server, Command::OpenTable { game: GAME.into() });
    run(
        &mut server,
        Command::Place {
            target: "pot".into(),
            chips: 1,
        },
    );
    let committed = run(&mut server, Command::Commit { quote_id: None });
    (server, committed)
}

#[test]
fn a_committed_round_that_offers_decisions_waits_in_the_deciding_phase() {
    let (server, committed) = deciding(&Knobs::default());
    assert_eq!(
        kinds(&committed),
        ["committed", "accepted", "game_state", "offered"],
        "{committed}"
    );
    let offered = &committed["events"][3];
    assert_eq!(offered["revision"], 0);
    assert_eq!(offered["intent"], committed["events"][0]["intent"]);
    let snapshot = server.snapshot();
    assert_eq!(snapshot.phase, Phase::Deciding);
    assert_eq!(snapshot.offers_revision, Some(0));
    assert_eq!(snapshot.offers.len(), 2);
    assert!(snapshot.intent.is_some(), "the intent stays open");
}

#[test]
fn a_decision_emits_decided_then_its_stage_anchored_at_decided_at() {
    let (mut server, _) = deciding(&Knobs::default());
    let before = server.snapshot().balance;
    let raised = run(&mut server, decide("raise", 0, "r1"));
    assert_eq!(
        kinds(&raised),
        ["decided", "stake_added", "game_state", "offered"],
        "{raised}"
    );
    let events = &raised["events"];
    assert_eq!(events[0]["action"], "raise");
    assert_eq!(events[0]["target"], "pot");
    assert_eq!(events[0]["revision"], 0);
    let at = events[0]["at"].as_u64().unwrap_or_default();
    assert!(at > 0);
    assert_eq!(events[2]["reveal_at"], at + 200);
    assert_eq!(events[1]["amount"], POT);
    assert_eq!(events[1]["stake_kind"], "raise");
    assert_eq!(events[1]["book_id"], "77");
    assert_eq!(events[3]["revision"], 1);
    assert_eq!(raised["ok"]["revision"], 1);
    assert_eq!(server.snapshot().balance, before - POT);
    assert_eq!(server.snapshot().offers_revision, Some(1));
}

#[test]
fn the_decision_that_ends_the_round_settles_it_and_the_net_counts_added_stakes() {
    let (mut server, _) = deciding(&Knobs::default());
    run(&mut server, decide("raise", 0, "r1"));
    let held = run(&mut server, decide("hold", 1, "r2"));
    assert_eq!(
        kinds(&held),
        ["decided", "outcome_determined", "settled", "credited"],
        "{held}"
    );
    let events = &held["events"];
    let at = events[0]["at"].as_u64().unwrap_or_default();
    assert_eq!(events[1]["reveal_at"], at + 300);
    assert_eq!(
        events[2]["net"],
        GROSS - POT - POT,
        "gross less stake and added stake"
    );
    let snapshot = server.snapshot();
    assert_eq!(snapshot.phase, Phase::Open);
    assert!(snapshot.offers.is_empty());
    assert_eq!(snapshot.offers_revision, None);
    assert_eq!(snapshot.intent, None);
}

#[test]
fn a_retried_request_replays_its_first_answer_and_calls_the_owner_once() {
    let knobs = Knobs::default();
    let (mut server, _) = deciding(&knobs);
    let first = run(&mut server, decide("raise", 0, "r1"));
    let head = server.snapshot().seq;
    // The reply was lost; the client resends the same request.
    let again = run(&mut server, decide("raise", 0, "r1"));
    assert_eq!(again["ok"], first["ok"]);
    assert!(kinds(&again).is_empty(), "{again}");
    assert_eq!(server.snapshot().seq, head);
    assert_eq!(knobs.owner_calls.get(), 1);
    // Even after the round has moved on and settled: the resend names the round it was
    // first sent in.
    let intent = server.snapshot().intent.unwrap_or_default();
    run(&mut server, decide("hold", 1, "r2"));
    let Command::Decide(mut resent) = decide("raise", 0, "r1") else {
        unreachable!("a decide")
    };
    resent.intent = intent;
    let late = run(&mut server, Command::Decide(resent));
    assert_eq!(late["ok"], first["ok"]);
    assert_eq!(knobs.owner_calls.get(), 2);
}

fn assert_unchanged(server: &mut TableServer, command: Command, rule: &str, knobs: &Knobs) {
    let snapshot = server.snapshot().clone();
    let calls = knobs.owner_calls.get();
    let records = server.transcript().len();
    let reply = run(server, command);
    assert_eq!(reply["refused"]["rule"], rule, "{reply}");
    assert!(
        kinds(&reply).is_empty(),
        "a refused decide is no public event: {reply}"
    );
    assert_eq!(server.snapshot(), &snapshot, "{rule}");
    assert_eq!(knobs.owner_calls.get(), calls, "{rule}");
    assert_eq!(
        server.transcript().len(),
        records + 1,
        "every attempt is recorded"
    );
}

#[test]
fn refusals_change_nothing_in_their_order() {
    let knobs = Knobs::default();
    let (mut server, _) = deciding(&knobs);
    assert_unchanged(&mut server, decide("fold", 0, "a"), "not_offered", &knobs);
    assert_unchanged(
        &mut server,
        decide("raise", 4, "b"),
        "stale_revision",
        &knobs,
    );
    run(&mut server, decide("raise", 0, "r1"));
    assert_unchanged(
        &mut server,
        decide("hold", 1, "r1"),
        "request_conflict",
        &knobs,
    );
    assert_unchanged(&mut server, decide("raise", 1, "c"), "not_offered", &knobs);
    assert_unchanged(
        &mut server,
        decide("hold", 0, "d"),
        "stale_revision",
        &knobs,
    );
    // The refused requests have their answer: a retry gets the same refusal.
    assert_unchanged(
        &mut server,
        decide("hold", 0, "d"),
        "stale_revision",
        &knobs,
    );
}

#[test]
fn an_economy_refusal_changes_nothing_and_the_offers_stay() {
    let knobs = Knobs::default();
    let (mut server, _) = deciding(&knobs);
    knobs.refuse_next.set(true);
    assert_unchanged(
        &mut server,
        decide("raise", 0, "r1"),
        "contingent_room",
        &knobs,
    );
    assert_eq!(server.snapshot().phase, Phase::Deciding);
    // Another request may take the decision; the refused one keeps its refusal.
    let raised = run(&mut server, decide("raise", 0, "r2"));
    assert!(raised["ok"].is_object(), "{raised}");
    assert_unchanged(
        &mut server,
        decide("raise", 0, "r1"),
        "contingent_room",
        &knobs,
    );
}

#[test]
fn a_failure_after_the_owner_acknowledged_stops_the_round_for_recovery() {
    let knobs = Knobs::default();
    let (mut server, _) = deciding(&knobs);
    knobs.fail_after_ack.set(true);
    let failed = run(&mut server, decide("raise", 0, "r1"));
    assert_eq!(failed["refused"]["rule"], "recovery_required", "{failed}");
    assert_eq!(knobs.owner_calls.get(), 1);
    knobs.fail_after_ack.set(false);
    assert_unchanged(
        &mut server,
        decide("hold", 0, "r2"),
        "recovery_required",
        &knobs,
    );
    assert_unchanged(
        &mut server,
        decide("raise", 0, "r3"),
        "recovery_required",
        &knobs,
    );
}

#[test]
fn while_deciding_the_session_cannot_commit_move_money_or_leave() {
    let (mut server, _) = deciding(&Knobs::default());
    for (command, rule) in [
        (Command::Commit { quote_id: None }, "commit_in_flight"),
        (Command::Deposit { amount: 100 }, "bets_closed"),
        (Command::Withdraw { amount: 100 }, "bets_closed"),
        (Command::OpenTable { game: GAME.into() }, "round_in_flight"),
    ] {
        let reply = run(&mut server, command);
        assert_eq!(reply["refused"]["rule"], rule, "{reply}");
    }
    assert_eq!(server.snapshot().phase, Phase::Deciding);
}

#[test]
fn decide_without_a_table_or_a_round_is_refused() {
    let mut server = server_with(&Knobs::default());
    let reply = run(&mut server, decide("raise", 0, "r"));
    assert_eq!(reply["refused"]["rule"], "no_table", "{reply}");
    run(&mut server, Command::OpenTable { game: GAME.into() });
    let reply = run(&mut server, decide("raise", 0, "r"));
    assert_eq!(reply["refused"]["rule"], "no_round", "{reply}");
}

fn journey() -> Vec<Value> {
    let (mut server, _) = deciding(&Knobs::default());
    run(&mut server, decide("fold", 0, "x"));
    run(&mut server, decide("raise", 0, "agent-chosen-1"));
    run(&mut server, decide("raise", 0, "agent-chosen-1"));
    run(&mut server, decide("hold", 1, "agent-chosen-2"));
    canonical_journal(server.transcript())
}

#[test]
fn two_sessions_with_the_same_decisions_give_equal_canonical_journals() {
    let one = journey();
    assert_eq!(one, journey());
    let text = serde_json::to_string(&one).unwrap_or_default();
    assert!(!text.contains("\"at\""), "decided.at is dropped: {text}");
    assert!(!text.contains("reveal_at"), "{text}");
    assert!(text.contains("\"decide\""), "{text}");
}
