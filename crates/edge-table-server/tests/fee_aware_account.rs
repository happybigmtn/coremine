//! Fee-aware account updates (seam request R9, through S4's `GameModule::after_movement` and
//! `GameModule::reserved`): a game whose book reserves a fee on top of its stakes keeps the
//! free balance honest through a deposit, a withdrawal and a claim. The module reports the
//! steps a movement produces (an authoritative `book_changed` balance, a lowered chip) and its
//! reserved cost, which withdrawal admission reads; `total_bet` keeps meaning stakes. A fee-less game is unchanged (see `account.rs`).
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
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote,
    },
    protocol::{EventBody, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    server::{Command, Identity, Reply, TableServer},
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// 2026-10-16 10:00 UTC: ten hours into an EDGE day.
const GENESIS: i64 = 1_792_108_800 + 10 * 3_600;
const DAY: i64 = 86_400;
/// A development seed whose first two red books both lose.
const SEED: [u8; 32] = [3; 32];

/// A one-target stub whose book reserves a fee equal to its stake: what is left to place is
/// the spendable balance less twice the stake. It never commits here; only the felt matters.
struct FeeRed {
    stake: i64,
    chip: i64,
    /// `credited` lowered the chip; `after_movement` reports it once.
    lowered: bool,
    spendable: i64,
    rules: Box<dyn ValidateBook>,
}

impl FeeRed {
    fn new() -> Self {
        Self {
            stake: 0,
            chip: 100,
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

    /// Stakes plus their fee.
    fn cost(&self) -> i64 {
        2 * self.stake
    }

    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: self.book(),
            locked: BTreeSet::new(),
            total_bet: self.stake,
            balance: self.spendable - self.cost(),
            reveal_at: None,
        }
    }
}

impl GameModule for FeeRed {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        TableInfo {
            game: "fee-red".into(),
            name: "Fee Red".into(),
            backend: context.backend,
            unit: context.unit,
            chips: vec![100, 1_000, 5_000],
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
        Err(Refusal::new("fee_red", "No tooltips here", None))
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::SelectChip { value } => {
                self.chip = *value;
                Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]))
            }
            GameCommand::Place { target, chips } if target == "red" => {
                self.stake += self.chip * i64::from(*chips);
                Ok(Edit::events(vec![self.book_changed("place")]))
            }
            _ => Err(Refusal::new("fee_red", "Only red", None)),
        }
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(economy::request(&BTreeMap::from([(Bet::Red, self.stake)])))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        Err(Refusal::new("fee_red", "This stub never commits", None))
    }

    fn release(&mut self) {}

    fn outcome(&mut self, _outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(Refusal::new("fee_red", "This stub never commits", None))
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
        let free = self.spendable - self.cost();
        if self.chip > free {
            let lowered = [5_000, 1_000, 100]
                .into_iter()
                .find(|chip| *chip <= free)
                .unwrap_or(100);
            self.chip = lowered;
            self.lowered = true;
        }
    }

    fn after_movement(&mut self) -> Vec<EventBody> {
        let mut steps = vec![self.book_changed("account")];
        if std::mem::take(&mut self.lowered) {
            steps.push(EventBody::ChipSelected { chip: self.chip });
        }
        steps
    }

    fn reserved(&self) -> Option<i64> {
        Some(self.cost())
    }
}

struct Table {
    server: TableServer,
    clock: ScriptedClock,
}

fn table() -> Table {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger =
        LocalLedger::development(clock.clone(), SEED).unwrap_or_else(|e| unreachable!("{e}"));
    let mut games = GameRegistry::standard();
    games.register(
        TableListing {
            game: "fee-red".into(),
            name: "Fee Red".into(),
            round: "Red, with a fee".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs: Availability {
                available: false,
                reason: Some("a stub".into()),
            },
            targets: Vec::new(),
            commands: Vec::new(),
            draws: Draws::Ledger,
            price: None,
        },
        || Box::new(FeeRed::new()),
    );
    let server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    Table { server, clock }
}

impl Table {
    fn run(&mut self, command: Command) -> Reply {
        self.clock.advance(2);
        self.server.execute("test", command)
    }

    fn ok(&mut self, command: Command) -> Reply {
        let reply = self.run(command);
        assert!(reply.outcome.is_ok(), "{:?}", reply.outcome);
        reply
    }

    fn open(&mut self, game: &str) {
        self.ok(Command::OpenTable { game: game.into() });
    }

    /// 50.00 on red at the fee table: 50.00 of stake and 50.00 of fee held back.
    fn place_fifty(&mut self) {
        self.ok(Command::SelectChip { value: 5_000 });
        self.ok(Command::Place {
            target: "red".into(),
            chips: 1,
        });
    }

    /// One book of 500.00 on red at American Roulette, committed.
    fn roulette_red_500(&mut self) {
        self.ok(Command::SelectChip { value: 50_000 });
        self.ok(Command::Place {
            target: "red".into(),
            chips: 1,
        });
        self.ok(Command::Commit { quote_id: None });
    }

    fn noon_of(&mut self, day: i64) {
        let midnight = GENESIS - GENESIS.rem_euclid(DAY);
        self.clock.set(UnixTime(midnight + day * DAY + 12 * 3_600));
    }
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
fn a_deposit_keeps_the_reserved_fee_out_of_the_free_balance_in_its_own_response() {
    let mut table = table();
    table.open("fee-red");
    table.place_fifty();
    let deposit = table.ok(Command::Deposit { amount: 10_000 });
    // 1,000.00 + 100.00 deposited − 50.00 stake − 50.00 fee.
    assert_eq!(deposit.state.balance, 100_000, "{:?}", deposit.events);
    assert_eq!(
        deposit.state.total_bet, 5_000,
        "total_bet keeps meaning stakes"
    );
    assert_eq!(kinds(&deposit), ["deposited", "book_changed"]);
}

#[test]
fn a_withdrawal_keeps_the_fee_reserved_refuses_to_dip_into_it_and_lowers_the_chip() {
    let mut table = table();
    table.open("fee-red");
    table.place_fifty();
    // 1,000.00 less 50.00 of stake and 50.00 of fee leaves 900.00 free to leave.
    let into_fee = table
        .run(Command::Withdraw { amount: 90_001 })
        .refusal()
        .cloned();
    assert_eq!(
        into_fee.map(|r| (r.rule, r.live_limit)),
        Some(("book_on_felt".into(), Some(90_000)))
    );
    let out = table.ok(Command::Withdraw { amount: 87_000 });
    // 30.00 is left to place: below the 50.00 chip, so the table lowers it to 10.00.
    assert_eq!(out.state.balance, 3_000, "{:?}", out.events);
    assert_eq!(out.state.chip, Some(1_000));
    assert_eq!(kinds(&out), ["withdrawn", "book_changed", "chip_selected"]);
}

#[test]
fn a_claim_keeps_the_reserved_fee_out_of_the_free_balance_in_its_own_response() {
    let mut table = table();
    table.open("american-roulette");
    table.ok(Command::Deposit { amount: 50_000 });
    table.roulette_red_500();
    table.noon_of(1);
    table.roulette_red_500();
    // Close 1 pays holders from the second day's surplus.
    table.noon_of(2);
    table.open("fee-red");
    table.place_fifty();
    let claim = table.ok(Command::Claim);
    let claimed = serde_json::to_value(&claim.events[0]).unwrap_or_default();
    assert_eq!(claimed["kind"], "claimed", "{claimed}");
    let available = claimed["available"].as_i64().unwrap_or_default();
    assert_eq!(
        claim.state.balance,
        available - 10_000,
        "{:?}",
        claim.events
    );
    assert_eq!(kinds(&claim), ["claimed", "book_changed"]);
}
