//! Seam request R9 (from two fee-charging games): one fee-aware account-update
//! contract. A game whose book on the felt reserves more than its stakes (a fee) reports the
//! authoritative balance in the movement's own reply, through `GameModule::after_movement`,
//! and withdrawal admission reads its reserved cost (`GameModule::reserved`) instead of
//! `total_bet`. `total_bet` keeps meaning stakes. Tested through [`TableServer::execute`] with
//! a test-only game, "Fee Pot": a pot of 100 that reserves a fee of 10 beside it.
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
    game::{Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext},
    game::{TableListing, TargetQuote},
    protocol::{EventBody, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "fee-pot";
const POT: i64 = 100;
const FEE: i64 = 10;
const CHIP: i64 = 50;

struct FeePot {
    stake: i64,
    spendable: i64,
    chip: i64,
    rules: Box<dyn ValidateBook>,
}

impl FeePot {
    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            locked: std::collections::BTreeSet::new(),
            book: PublicBook::from([("pot".to_owned(), self.stake)]),
            total_bet: self.stake,
            balance: self.spendable - self.stake - self.fee(),
            reveal_at: None,
        }
    }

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
            chips: vec![CHIP, POT],
            limits: TableLimits {
                stake_quantum: CHIP,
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
                Ok(Edit::events(vec![self.book_changed("place")]))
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
        Err(Refusal::new("fee_pot", "no rounds here", None))
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
        // A movement that leaves less than the selected chip lowers it.
        if self.spendable - self.stake - self.fee() < self.chip {
            self.chip = CHIP;
        }
    }

    fn after_movement(&mut self) -> Vec<EventBody> {
        let mut events = vec![self.book_changed("credited")];
        if self.chip == CHIP {
            events.push(EventBody::ChipSelected { chip: CHIP });
        }
        events
    }

    fn reserved(&self) -> Option<i64> {
        Some(self.stake + self.fee())
    }
}

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [5; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::new();
    games.register(
        TableListing {
            game: GAME.into(),
            name: "Fee Pot".into(),
            round: "A pot with a fee".into(),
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
            Box::new(FeePot {
                stake: 0,
                spendable: 0,
                chip: POT,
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

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// A server with the pot on the felt, and the identity's available balance.
fn with_pot() -> (TableServer, i64) {
    let mut server = server();
    let opened = run(&mut server, Command::OpenTable { game: GAME.into() });
    assert!(opened.get("refused").is_none(), "{opened}");
    let placed = run(
        &mut server,
        Command::Place {
            target: "pot".into(),
            chips: 1,
        },
    );
    assert!(placed.get("refused").is_none(), "{placed}");
    let available = server.snapshot().balance + POT + FEE;
    (server, available)
}

#[test]
fn a_deposit_is_followed_in_its_own_reply_by_the_books_balance_with_its_fee() {
    let (mut server, available) = with_pot();
    let reply = run(&mut server, Command::Deposit { amount: 1_000 });
    assert!(reply.get("refused").is_none(), "{reply}");
    assert_eq!(kinds(&reply)[..2], ["deposited", "book_changed"], "{reply}");
    let changed = &reply["events"][1];
    assert_eq!(changed["command"], "credited");
    assert_eq!(changed["total_bet"], POT, "total_bet keeps meaning stakes");
    let expected = available + 1_000 - POT - FEE;
    assert_eq!(changed["balance"], expected);
    let snapshot = server.snapshot();
    assert_eq!(
        snapshot.balance, expected,
        "the fold right after the movement"
    );
    assert_eq!(snapshot.total_bet, POT);
}

#[test]
fn withdrawal_admission_reads_the_reserved_cost_not_the_total_bet() {
    let (mut server, available) = with_pot();
    // Free by total_bet, but it would spend the fee the book reserves.
    let too_much = available - POT;
    let balance = server.snapshot().balance;
    let refused = run(&mut server, Command::Withdraw { amount: too_much });
    assert_eq!(refused["refused"]["rule"], "book_on_felt", "{refused}");
    assert_eq!(refused["refused"]["live_limit"], available - POT - FEE);
    assert_eq!(kinds(&refused), ["refused"], "{refused}");
    assert_eq!(
        server.snapshot().balance,
        balance,
        "a refusal changes nothing"
    );

    let allowed = run(
        &mut server,
        Command::Withdraw {
            amount: available - POT - FEE,
        },
    );
    assert!(allowed.get("refused").is_none(), "{allowed}");
    assert_eq!(
        kinds(&allowed),
        ["withdrawn", "book_changed", "chip_selected"],
        "a lowered chip is announced in the movement's reply"
    );
    let snapshot = server.snapshot();
    assert_eq!(snapshot.balance, 0);
    assert_eq!(snapshot.chip, Some(CHIP));
}
