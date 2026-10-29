use craps_terminal::{
    american_roulette::{economy, rules::Bet},
    economy::{
        adapter::Wallet,
        clock::{Clock, ScriptedClock, UnixTime},
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
        run_pricing::{availability, UnavailableReason},
    },
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    game::{Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext},
    game::{TableListing, TargetQuote},
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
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
const GAME: &str = "fee-pot";
const POT: i64 = 100;
const FEE: i64 = 20;

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

#[test]
fn ultra_refusal_preserves_the_economys_runs_reason() {
    let (mut server, _, _) = fee_pot_server();
    let opened = run(&mut server, Command::OpenTable { game: GAME.into() });
    assert!(opened.get("refused").is_none(), "{opened}");

    let refused = run(&mut server, Command::SetRate { rate: Rate::Ultra });
    assert_eq!(refused["refused"]["rule"], "rate_unavailable", "{refused}");
    assert_eq!(
        refused["refused"]["reason"], "Runs unavailable · rounds share a shoe",
        "{refused}"
    );
}

/// The first game the economy refuses Runs for with `reason`.
fn refused_as(reason: UnavailableReason) -> GameId {
    GameId::ALL
        .into_iter()
        .find(|game| availability(*game) == Err(reason))
        .unwrap_or_else(|| unreachable!("the economy refuses no game as {reason:?}"))
}

/// The fee pot's listed Runs line and its `set_rate(ultra)` refusal.
fn listed_runs_and_ultra_refusal(runs: Availability) -> (Value, Value) {
    let (mut server, _, _) = fee_pot_server_with_runs(runs);
    let tables = run(&mut server, Command::ListTables);
    let listed = tables["ok"]["tables"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|table| table["game"] == GAME)
        .map(|table| table["runs"].clone())
        .unwrap_or_else(|| unreachable!("no {GAME} in {tables}"));
    let opened = run(&mut server, Command::OpenTable { game: GAME.into() });
    assert!(opened.get("refused").is_none(), "{opened}");
    let refused = run(&mut server, Command::SetRate { rate: Rate::Ultra });
    assert_eq!(refused["refused"]["rule"], "rate_unavailable", "{refused}");
    (listed, refused["refused"]["reason"].clone())
}

#[test]
fn the_listing_and_the_ultra_refusal_carry_one_economy_reason_for_each_family() {
    // Seam S1, ADR 0005 and Dragon Tiger's spec: the listing's Runs line and the Ultra
    // refusal are both `UnavailableReason::message()`, whichever family refuses the game.
    for (reason, wording) in [
        (UnavailableReason::SharedShoe, "Runs unavailable · rounds share a shoe"),
        (
            UnavailableReason::DecisionOrContract,
            "Runs unavailable · decision or contract policy",
        ),
    ] {
        assert_eq!(reason.message(), wording);
        let (listed, refused) =
            listed_runs_and_ultra_refusal(Availability::runs(refused_as(reason)));
        assert_eq!(listed["available"], false, "{reason:?}: {listed}");
        assert_eq!(listed["reason"], wording, "{reason:?}: {listed}");
        assert_eq!(refused, wording, "{reason:?}");
        assert_eq!(refused, listed["reason"], "{reason:?}");
    }
}

#[test]
fn ultra_at_a_table_whose_runs_await_the_composer_says_it_arrives_with_them() {
    let (listed, refused) = listed_runs_and_ultra_refusal(Availability::offered());
    assert_eq!(listed["available"], true, "{listed}");
    assert!(listed["reason"].is_null(), "{listed}");
    assert_eq!(refused, "Ultra arrives with Runs; choose Normal or Turbo");
}

#[derive(Clone, Default)]
struct FailingSettlement {
    armed: Arc<AtomicBool>,
    reads: Arc<AtomicUsize>,
}

impl Clock for FailingSettlement {
    fn now(&self) -> UnixTime {
        if self.armed.load(Ordering::SeqCst) && self.reads.fetch_add(1, Ordering::SeqCst) >= 1 {
            UnixTime(NOW - 3 * 86_400)
        } else {
            UnixTime(NOW)
        }
    }
}

struct FeePot {
    stake: i64,
    spendable: i64,
    rules: Box<dyn ValidateBook>,
}

impl FeePot {
    fn fee(&self) -> i64 {
        if self.stake > 0 {
            FEE
        } else {
            0
        }
    }
}

impl GameModule for FeePot {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        TableInfo {
            game: GAME.into(),
            name: "Fee Pot".into(),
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

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::Place { target, .. } if target == "pot" => {
                self.stake = POT;
                Ok(Edit::events(vec![EventBody::BookChanged {
                    command: "place".into(),
                    book: PublicBook::from([("pot".to_owned(), self.stake)]),
                    locked: std::collections::BTreeSet::new(),
                    total_bet: self.stake,
                    balance: self.spendable - self.stake - self.fee(),
                    reveal_at: None,
                }]))
            }
            _ => Err(Refusal::new("fee_pot", "Only the pot", None)),
        }
    }

    fn target_quote(&self, _target: &str) -> Result<TargetQuote, Refusal> {
        Err(Refusal::new("fee_pot", "No tooltips", None))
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
        Err(Refusal::new("fee_pot", "No rounds here", None))
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }

    fn reserved(&self) -> Option<i64> {
        Some(self.stake + self.fee())
    }
}

fn fee_pot_server() -> (TableServer, Wallet, FailingSettlement) {
    fee_pot_server_with_runs(Availability::unavailable("Runs unavailable · rounds share a shoe"))
}

/// The fee pot listed with `runs` as its Runs line.
fn fee_pot_server_with_runs(runs: Availability) -> (TableServer, Wallet, FailingSettlement) {
    let clock = FailingSettlement::default();
    let ledger = LocalLedger::development(clock.clone(), [5; 32])
        .unwrap_or_else(|error| unreachable!("ledger: {error}"));
    let wallet = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("development seat"))
        .wallet()
        .clone();
    let mut games = GameRegistry::new();
    games.register(
        TableListing {
            game: GAME.into(),
            name: "Fee Pot".into(),
            round: "A pot with a fee".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs,
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        },
        || {
            Box::new(FeePot {
                stake: 0,
                spendable: 0,
                rules: Box::new(economy::rules()),
            })
        },
    );
    let server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    );
    (server, wallet, clock)
}

#[test]
fn recovery_carry_balance_includes_the_books_reserved_fees() {
    let (mut server, wallet, clock) = fee_pot_server();
    let opened = run(&mut server, Command::OpenTable { game: GAME.into() });
    assert!(opened.get("refused").is_none(), "{opened}");

    clock.armed.store(true, Ordering::SeqCst);
    let played =
        wallet.play_recoverable_american(economy::request(&BTreeMap::from([(Bet::Red, POT)])));
    clock.armed.store(false, Ordering::SeqCst);
    assert!(played.is_err(), "the book remains accepted for recovery");

    let placed = run(
        &mut server,
        Command::Place {
            target: "pot".into(),
            chips: 1,
        },
    );
    assert!(placed.get("refused").is_none(), "{placed}");
    let recovered = run(&mut server, Command::Account);
    let available = recovered["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "credited")
        .and_then(|event| event["balance"].as_i64())
        .unwrap_or_else(|| unreachable!("no credit in {recovered}"));
    let carry = recovered["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "book_changed" && event["command"] == "carry")
        .unwrap_or_else(|| unreachable!("no carry in {recovered}"));
    assert_eq!(carry["total_bet"], POT, "{recovered}");
    assert_eq!(carry["balance"], available - POT - FEE, "{recovered}");
    assert_eq!(recovered["state"]["balance"], available - POT - FEE);

    let before = server.events().len();
    let again = run(&mut server, Command::Account);
    assert_eq!(
        server.events().len(),
        before,
        "recovery is idempotent: {again}"
    );
}
