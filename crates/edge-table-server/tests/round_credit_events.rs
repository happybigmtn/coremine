//! Seam request R10: a round's credit lets the table report what the credit changed. After
//! `GameModule::credited` on a round's `credited` step, the server emits the module's
//! `GameModule::after_movement` events in the round's own reply, so a settlement that lowers
//! the selected chip carries `chip_selected` and the folded `snapshot.chip` equals the
//! module's selection. A module that returns nothing is unchanged (see `game_seam.rs`).
use craps_terminal::{
    american_roulette::{
        economy,
        rules::{Bet, Round},
    },
    economy::{
        clock::{ScriptedClock, UnixTime},
        quote::{types::QuoteRequest, validate::ValidateBook},
        run_draw::NativeRound,
    },
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote,
    },
    protocol::{EventBody, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    server::{Command, Identity, Reply, TableServer},
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Any development seed: the stub lowers its chip whether red wins or loses.
const SEED: [u8; 32] = [3; 32];
const CHIPS: [i64; 2] = [100, 1_000];

/// A red-only stub that puts its chip back to 1.00 whenever the ledger credits it (a stand-in
/// for a game whose settlement can leave too little for the selected chip), reporting it once.
struct ShrinkingChip {
    stake: i64,
    chip: i64,
    lowered: bool,
    spendable: i64,
    rules: Box<dyn ValidateBook>,
}

impl ShrinkingChip {
    fn new() -> Self {
        Self {
            stake: 0,
            chip: CHIPS[0],
            lowered: false,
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
}

impl GameModule for ShrinkingChip {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        TableInfo {
            game: "shrinking-chip".into(),
            name: "Shrinking Chip".into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: 100,
                table_limit: 100_000,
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
        Err(Refusal::new("shrinking_chip", "No tooltips here", None))
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::SelectChip { value } if CHIPS.contains(value) => {
                self.chip = *value;
                Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]))
            }
            GameCommand::Place { target, chips } if target == "red" => {
                self.stake += self.chip * i64::from(*chips);
                Ok(Edit::events(vec![EventBody::BookChanged {
                    command: "place".into(),
                    book: self.book(),
                    locked: BTreeSet::new(),
                    total_bet: self.stake,
                    balance: self.spendable - self.stake,
                    reveal_at: None,
                }]))
            }
            _ => Err(Refusal::new("shrinking_chip", "Only red", None)),
        }
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(economy::request(&BTreeMap::from([(Bet::Red, self.stake)])))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        Ok(self.book())
    }

    fn release(&mut self) {}

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::American(Round { number }) = outcome else {
            return Err(Refusal::new("foreign_outcome", "not a wheel", None));
        };
        let round = Round { number: *number };
        let gross = self.stake * i64::from(round.return_multiple(Bet::Red));
        self.stake = 0;
        Ok((
            json!({"pocket": number.label()}),
            PublicBook::from([("red".to_owned(), gross)]),
        ))
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
        if self.chip != CHIPS[0] {
            self.chip = CHIPS[0];
            self.lowered = true;
        }
    }

    fn after_movement(&mut self) -> Vec<EventBody> {
        if std::mem::take(&mut self.lowered) {
            vec![EventBody::ChipSelected { chip: self.chip }]
        } else {
            Vec::new()
        }
    }
}

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger =
        LocalLedger::development(clock.clone(), SEED).unwrap_or_else(|e| unreachable!("{e}"));
    let mut games = GameRegistry::standard();
    games.register(
        TableListing {
            game: "shrinking-chip".into(),
            name: "Shrinking Chip".into(),
            round: "Red, with a chip each credit resets".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs: Availability::unavailable("a stub"),
            targets: Vec::new(),
            commands: Vec::new(),
            draws: Draws::Ledger,
            price: None,
        },
        || Box::new(ShrinkingChip::new()),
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

fn ok(server: &mut TableServer, command: Command) -> Reply {
    let reply = server.execute("test", command);
    assert!(reply.outcome.is_ok(), "{:?}", reply.outcome);
    reply
}

fn kinds(reply: &Reply) -> Vec<String> {
    reply
        .events
        .iter()
        .filter_map(|event| serde_json::to_value(event).ok())
        .filter_map(|event| event["kind"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_settlement_that_lowers_the_chip_carries_chip_selected_right_after_credited() {
    let mut server = server();
    ok(
        &mut server,
        Command::OpenTable {
            game: "shrinking-chip".into(),
        },
    );
    ok(&mut server, Command::SelectChip { value: 1_000 });
    ok(
        &mut server,
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    let round = ok(&mut server, Command::Commit { quote_id: None });
    // 1,000.00, plus or less the 10.00 on red.
    assert!(
        [99_000, 101_000].contains(&round.state.balance),
        "{:?}",
        round.events
    );
    assert_eq!(
        kinds(&round),
        [
            "committed",
            "accepted",
            "outcome_determined",
            "settled",
            "credited",
            "chip_selected"
        ]
    );
    let lowered = serde_json::to_value(round.events.last()).unwrap_or_default();
    assert_eq!(lowered["chip"], 100, "{lowered}");
    assert_eq!(
        round.state.chip,
        Some(100),
        "the snapshot holds the module's chip"
    );
}
