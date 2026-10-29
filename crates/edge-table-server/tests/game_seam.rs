//! The game module seam: a test-only game registers through `GameRegistry::register` and
//! plays end to end on the local ledger, with no edit to the server core.
use craps_terminal::{
    american_roulette::{
        economy,
        rules::{Bet, Round},
    },
    economy::{
        clock::{ScriptedClock, UnixTime},
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
        run_pricing::{availability, UnavailableReason},
    },
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote,
    },
    protocol::Rate,
    protocol::{EventBody, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A one-target game: a stack of 1.00 chips on red, spun on the American wheel.
struct RedOnly {
    stake: i64,
    spendable: i64,
    committed: bool,
    rules: Box<dyn ValidateBook>,
}

impl RedOnly {
    fn new() -> Self {
        Self {
            stake: 0,
            spendable: 0,
            committed: false,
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
}

impl GameModule for RedOnly {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        TableInfo {
            game: "red-only".into(),
            name: "Red Only".into(),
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

    fn target_quote(&self, _target: &str) -> Result<TargetQuote, Refusal> {
        Err(Refusal::new("red_only", "No tooltips here", None))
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
            _ => Err(Refusal::new("red_only", "Only red, only 1.00", None)),
        }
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

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::American(Round { number }) = outcome else {
            return Err(Refusal::new("foreign_outcome", "not a wheel", None));
        };
        let round = Round { number: *number };
        let gross = self.stake * i64::from(round.return_multiple(Bet::Red));
        self.stake = 0;
        self.committed = false;
        Ok((
            json!({"pocket": number.label()}),
            PublicBook::from([("red".to_owned(), gross)]),
        ))
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }
}

#[test]
fn a_stub_game_registers_through_the_seam_and_plays_on_the_local_ledger() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [3; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let mut games = GameRegistry::standard();
    games.register(
        TableListing {
            game: "red-only".into(),
            name: "Red Only".into(),
            round: "One spin, red only".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs: Availability {
                available: false,
                reason: Some("a stub".into()),
            },
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        },
        || Box::new(RedOnly::new()),
    );
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );

    let tables = server.execute("test", Command::ListTables).to_json();
    let listed = tables["ok"]["tables"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(listed[0]["game"], "american-roulette");
    assert_eq!(
        listed.last().map(|table| &table["game"]),
        Some(&json!("red-only")),
        "a game registered after the standard slots is listed last"
    );

    server.execute(
        "test",
        Command::OpenTable {
            game: "red-only".into(),
        },
    );
    let refused = server.execute(
        "test",
        Command::Place {
            target: "black".into(),
            chips: 1,
        },
    );
    assert_eq!(refused.to_json()["refused"]["rule"], "red_only");
    server.execute(
        "test",
        Command::Place {
            target: "red".into(),
            chips: 2,
        },
    );
    let spun = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    let kinds: Vec<&str> = spun["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{spun}"))
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "committed",
            "accepted",
            "outcome_determined",
            "settled",
            "credited"
        ]
    );
    let envelopes = journal.envelopes();
    let accepted = envelopes
        .iter()
        .filter(|envelope| {
            serde_json::to_value(&envelope.event).unwrap_or_default()["type"] == "accepted"
        })
        .count();
    assert_eq!(accepted, 1, "the stub's book went through the real economy");
    let net = spun["events"][3]["net"].as_i64().unwrap_or_default();
    assert!(net == 200 || net == -200, "{net}");
    assert_eq!(spun["state"]["balance"], 100_000 + net);
    assert_eq!(spun["state"]["table"]["game"], "red-only");
}

/// A server on the local ledger offering American Roulette and the stub.
fn two_games() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [5; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::standard();
    games.register(
        TableListing {
            game: "red-only".into(),
            name: "Red Only".into(),
            round: "One spin, red only".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs: Availability {
                available: false,
                reason: Some("a stub".into()),
            },
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        },
        || Box::new(RedOnly::new()),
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

#[test]
fn a_game_without_statistics_refuses_them_and_a_favourite_stays_with_its_game() {
    let mut server = two_games();
    let mut run = |command: Command| server.execute("test", command).to_json();
    run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    run(Command::Place {
        target: "red".into(),
        chips: 1,
    });
    let saved = run(Command::SaveFavourite { name: None });
    assert_eq!(saved["ok"]["favourite"]["id"], "f1", "{saved}");

    run(Command::OpenTable {
        game: "red-only".into(),
    });
    let statistics = run(Command::Statistics { window: 50 });
    assert_eq!(
        statistics["refused"]["rule"], "statistics_unavailable",
        "{statistics}"
    );
    let elsewhere = run(Command::PlaceFavourite { id: "f1".into() });
    assert_eq!(elsewhere["refused"]["rule"], "other_game", "{elsewhere}");
    assert_eq!(elsewhere["state"]["book"], json!({}), "nothing was placed");

    // The stub names no numbers, so its favourite shows one chip per target.
    run(Command::Place {
        target: "red".into(),
        chips: 2,
    });
    let stub = run(Command::SaveFavourite { name: None });
    let favourite = &stub["ok"]["favourite"];
    assert_eq!(favourite["game"], "red-only", "{stub}");
    assert_eq!(favourite["chips"], 1);
    assert_eq!(favourite["numbers"], json!([]));
    assert_eq!(favourite["amount"], 200);
}

#[test]
fn statistics_and_favourite_edits_need_an_open_table_and_the_list_does_not() {
    let mut server = two_games();
    let mut run = |command: Command| server.execute("test", command).to_json();
    for command in [
        Command::Statistics { window: 100 },
        Command::SaveFavourite { name: None },
        Command::PlaceFavourite { id: "f1".into() },
    ] {
        let refused = run(command);
        assert_eq!(refused["refused"]["rule"], "no_table", "{refused}");
    }
    let listed = run(Command::Favourites);
    assert_eq!(listed["ok"]["favourites"], json!([]), "{listed}");
}

#[test]
fn ultra_at_a_table_without_runs_names_the_economys_runs_reason() {
    // Any game whose rounds share a shoe; the stub stands in for its module.
    let shoe = GameId::ALL
        .into_iter()
        .find(|game| availability(*game) == Err(UnavailableReason::SharedShoe))
        .unwrap_or_else(|| unreachable!("the economy has shoe games"));
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [6; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::standard();
    games.register(
        TableListing {
            game: "red-only".into(),
            name: "Red Only".into(),
            round: "One spin, red only".into(),
            available: true,
            reason: None,
            projection: Availability::projection(shoe),
            runs: Availability::runs(shoe),
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        },
        || Box::new(RedOnly::new()),
    );
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let mut run = |command: Command| server.execute("test", command).to_json();

    run(Command::OpenTable {
        game: "american-roulette".into(),
    });
    let waiting = run(Command::SetRate { rate: Rate::Ultra });
    assert_eq!(
        waiting["refused"]["reason"], "Ultra arrives with Runs; choose Normal or Turbo",
        "{waiting}"
    );

    run(Command::OpenTable {
        game: "red-only".into(),
    });
    // The refusal is the listing's Runs reason, `UnavailableReason::message()` exactly (seam
    // S1; ADR 0005; Dragon Tiger's spec), never a wording of the server's own.
    let refused = run(Command::SetRate { rate: Rate::Ultra });
    assert_eq!(refused["refused"]["rule"], "rate_unavailable", "{refused}");
    assert_eq!(
        refused["refused"]["reason"], "Runs unavailable · rounds share a shoe",
        "{refused}"
    );
    assert_eq!(
        refused["refused"]["reason"],
        UnavailableReason::SharedShoe.message(),
        "{refused}"
    );
}
