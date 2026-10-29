//! CR-34 review round 1: a table that reads its own target admission
//! (`GameModule::target_admission`) never lets a failure of that reading hide the table's own
//! refusal of the placement (`TargetQuote::added`), as the backend path never reads the
//! admission of a placement the table refuses.
use craps_terminal::{
    american_roulette::{economy, rules::Bet},
    economy::{
        clock::{ScriptedClock, UnixTime},
        quote::{types::QuoteRequest, validate::ValidateBook},
        run_draw::NativeRound,
    },
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LiveLimit,
    },
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetAdmission, TargetQuote,
    },
    protocol::{PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A one-target table whose placement on red is always refused, and whose own admission
/// reading of the chip's book fails.
struct Full {
    rules: Box<dyn ValidateBook>,
}

fn request() -> QuoteRequest {
    economy::request(&BTreeMap::from([(Bet::Red, 100)]))
}

impl GameModule for Full {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        TableInfo {
            game: "full".into(),
            name: "Full".into(),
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

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        Ok(TargetQuote {
            id: target.into(),
            name: "Red".into(),
            payout: 1,
            payout_line: None,
            stake: 1_000,
            chip: 100,
            limit: 1_000,
            room: 0,
            room_rule: "target_limit",
            alone: request(),
            added: Err(Refusal::new(
                "target_limit",
                "Spot limit reached",
                Some(1_000),
            )),
        })
    }

    fn target_admission(&self, _target: &str) -> Option<TargetAdmission> {
        Some(TargetAdmission {
            admissibility: Err(Refusal::new(
                "backend_error",
                "the economy could not project the roll",
                None,
            )),
            live_limit: Ok(LiveLimit {
                stake: 5_000,
                rule: "A5".into(),
            }),
        })
    }

    fn command(&mut self, _command: &GameCommand) -> Result<Edit, Refusal> {
        Err(Refusal::new("full", "Full", None))
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(request())
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        Err(Refusal::new("full", "Full", None))
    }

    fn release(&mut self) {}

    fn outcome(&mut self, _outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(Refusal::new("full", "Full", None))
    }

    fn credited(&mut self, _available: i64) {}
}

#[test]
fn the_tables_placement_refusal_answers_before_a_failed_admission_reading() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [3; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::standard();
    games.register(
        TableListing {
            game: "full".into(),
            name: "Full".into(),
            round: "One spin, red only".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs: Availability::unavailable("a stub"),
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        },
        || {
            Box::new(Full {
                rules: Box::new(economy::rules()),
            })
        },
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
    server.execute(
        "test",
        Command::OpenTable {
            game: "full".into(),
        },
    );
    let reply = server
        .execute(
            "test",
            Command::QuoteTarget {
                target: "red".into(),
            },
        )
        .to_json();
    assert_eq!(
        reply["ok"]["target"]["admissibility"]["refused"]["rule"], "target_limit",
        "{reply}"
    );
}
