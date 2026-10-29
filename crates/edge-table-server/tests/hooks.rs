//! The hooks ledger and the math on the table (S21): a test-only stub game registers a ledger
//! with one entry of each class and kind through the game module seam (no shell or server-core
//! edit). The Table Server keeps the ledger internal, counts each entry as its trigger fires,
//! prices from the game's own quote and cadence, and serves numbers only: the quote line and
//! session cost in `state.math`, the slip in each quote. `set_plain_table` is a setting event
//! like the Playback Rate, and the journal is otherwise the same at the plain table and off it.
//! The registry's own checks are shown failing on fixtures.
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
    hooks::{EntryView, HookClass, HookKind, Ledger},
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf};

const STUB: &str = include_str!("fixtures/hooks/stub-ledger.json");

/// A two-target game on the double-zero wheel (red and black), with a cadence of 15 s at
/// Normal and 7.5 s at Turbo, whose module registers the stub ledger.
struct Stub {
    book: PublicBook,
    previous: PublicBook,
    chip: i64,
    spendable: i64,
    rules: Box<dyn ValidateBook>,
}

impl Stub {
    fn new() -> Self {
        Self {
            book: PublicBook::new(),
            previous: PublicBook::new(),
            chip: 100,
            spendable: 0,
            rules: Box::new(economy::rules()),
        }
    }

    fn changed(&self, command: &str) -> Edit {
        let total_bet: i64 = self.book.values().sum();
        Edit::events(vec![EventBody::BookChanged {
            command: command.into(),
            book: self.book.clone(),
            locked: std::collections::BTreeSet::new(),
            total_bet,
            balance: self.spendable - total_bet,
            reveal_at: None,
        }])
    }

    fn bet(target: &str) -> Option<Bet> {
        match target {
            "red" => Some(Bet::Red),
            "black" => Some(Bet::Black),
            _ => None,
        }
    }
}

impl GameModule for Stub {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        TableInfo {
            game: "stub-ledger".into(),
            name: "Stub Ledger".into(),
            backend: context.backend,
            unit: context.unit,
            chips: vec![100, 200],
            limits: TableLimits {
                stake_quantum: 100,
                table_limit: 10_000,
            },
            roster: RosterSummary {
                artifact: "none".into(),
                schema: 0,
                targets: 2,
            },
            cadence: json!({}),
            actions: Vec::new(),
            runs: None,
        }
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::SelectChip { value } => {
                self.chip = *value;
                Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]))
            }
            GameCommand::Place { target, chips } if Self::bet(target).is_some() => {
                *self.book.entry(target.clone()).or_default() += self.chip * i64::from(*chips);
                Ok(self.changed("place"))
            }
            GameCommand::Rebet if self.book.is_empty() && !self.previous.is_empty() => {
                self.book = self.previous.clone();
                Ok(self.changed("rebet"))
            }
            _ => Err(Refusal::new("stub", "Not at the stub table", None)),
        }
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let bet = Self::bet(target).ok_or_else(|| Refusal::new("stub", "Not a target", None))?;
        let stake = self.book.get(target).copied().unwrap_or(0);
        Ok(TargetQuote {
            id: target.into(),
            name: target.into(),
            payout: 1,
            payout_line: None,
            stake,
            chip: self.chip,
            limit: 10_000,
            room: 10_000 - stake,
            room_rule: "target_maximum",
            alone: economy::request(&BTreeMap::from([(bet, self.chip)])),
            added: Err(Refusal::new("stub", "No tooltips here", None)),
        })
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.book.is_empty() {
            return Err(Refusal::new("empty_book", "Place a bet first", None));
        }
        let stakes: BTreeMap<Bet, i64> = self
            .book
            .iter()
            .filter_map(|(target, stake)| Some((Self::bet(target)?, *stake)))
            .collect();
        Ok(economy::request(&stakes))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        Ok(self.book.clone())
    }

    fn release(&mut self) {}

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::American(Round { number }) = outcome else {
            return Err(Refusal::new("foreign_outcome", "not a wheel", None));
        };
        let round = Round { number: *number };
        let returns = self
            .book
            .iter()
            .map(|(target, stake)| {
                let multiple = Self::bet(target).map_or(0, |bet| round.return_multiple(bet));
                (target.clone(), stake * i64::from(multiple))
            })
            .collect();
        self.previous = std::mem::take(&mut self.book);
        Ok((json!({"pocket": number.label()}), returns))
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }

    fn reveal_after_ms(&self, _round: &str, rate: Rate) -> u64 {
        match rate {
            Rate::Turbo => 7_500,
            _ => 15_000,
        }
    }

    fn has_rate(&self, rate: Rate) -> bool {
        rate != Rate::Ultra
    }

    fn hooks(&self) -> Ledger {
        Ledger::parse(STUB).unwrap_or_else(|errors| unreachable!("stub ledger: {errors:?}"))
    }
}

fn listing() -> TableListing {
    TableListing {
        game: "stub-ledger".into(),
        name: "Stub Ledger".into(),
        round: "One spin, red or black".into(),
        available: true,
        reason: None,
        projection: Availability::unavailable("a stub"),
        runs: Availability::offered(),
        targets: Vec::new(),
        commands: Vec::new(),
        draws: Draws::Ledger,
        price: None,
    }
}

fn server_with(seed: u8, miner: Option<PathBuf>) -> (TableServer, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::standard();
    games.register(listing(), || Box::new(Stub::new()));
    let mut server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    if let Some(path) = miner {
        server = server.with_miner_status(path);
    }
    (server, clock)
}

fn place(target: &str, chips: u32) -> Command {
    Command::Place {
        target: target.into(),
        chips,
    }
}

fn open(server: &mut TableServer) -> Value {
    server
        .execute(
            "test",
            Command::OpenTable {
                game: "stub-ledger".into(),
            },
        )
        .to_json()
}

/// The ledger's internal view of one entry (counts, filled copy): never served.
fn entry_of(server: &TableServer, id: &str) -> EntryView {
    server
        .ledger_entries()
        .into_iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| unreachable!("no entry {id}"))
}

#[test]
fn the_stub_ledger_has_one_entry_of_each_class_and_kind_and_every_trigger_kind() {
    let ledger = Ledger::parse(STUB).unwrap_or_else(|errors| unreachable!("{errors:?}"));
    for class in [
        HookClass::Rule,
        HookClass::Process,
        HookClass::Presentation,
        HookClass::RewardStatus,
    ] {
        assert!(
            ledger.entries.iter().any(|entry| entry.class == class),
            "{class:?}"
        );
    }
    assert!(ledger
        .entries
        .iter()
        .any(|entry| matches!(entry.kind, HookKind::Exact { .. })));
    assert!(ledger
        .entries
        .iter()
        .any(|entry| matches!(entry.kind, HookKind::MechanismOnly { .. })));
    let kinds: std::collections::BTreeSet<_> = ledger
        .entries
        .iter()
        .map(|entry| entry.trigger.kind())
        .collect();
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        ["command", "composition", "drawer", "rate_change", "reveal"]
    );
}

#[test]
fn the_server_serves_the_math_in_state_and_keeps_the_ledger_internal() {
    let (mut server, _) = server_with(3, None);
    let opened = open(&mut server);
    let kinds: Vec<_> = opened["events"]
        .as_array()
        .map(|events| events.iter().map(|e| e["kind"].clone()).collect())
        .unwrap_or_default();
    // The ledger is not an event: the journal is the same as at a table without one.
    assert_eq!(kinds, [json!("table_opened")]);
    let state = &opened["state"];
    assert!(state.get("hooks_ledger").is_none());
    // The quote line: the rule entry priced table-wide, from one chip on red as the economy
    // quotes it (two green pockets in 38).
    assert_eq!(
        opened["math"]["quote_line"],
        json!(["5.26% house edge on every bet"])
    );
    assert_eq!(opened["math"]["session"]["expected_cost"], "0");
    assert_eq!(
        opened["math"]["session"]["mining"],
        json!({"status": "unknown", "reason": "this node publishes no miner status"}),
        "no miner status: the rate is unknown, never estimated"
    );
    // Nothing has fired; the internal view has every entry.
    assert_eq!(server.ledger_entries().len(), 8);
    assert_eq!(entry_of(&server, "loss_as_win").fired, 0);
}

#[test]
fn the_quote_carries_the_slip_and_each_trigger_kind_counts_its_entry() {
    let (mut server, clock) = server_with(3, None);
    open(&mut server);
    server.execute("test", place("red", 2));
    // A book on one target: the slip prints what a win pays.
    let quote = server.execute("test", Command::Quote).to_json();
    assert_eq!(
        quote["ok"]["quote"]["slip"],
        json!({
            "stake_text": "2.00 CMLOC",
            "pays": "1 to 1",
            "expected_back_text": "1.89 CMLOC",
            "house_edge": "5.26%",
            "lines": [
                {"label": "stake", "figure": "2.00 CMLOC"},
                {"label": "pays", "figure": "1 to 1"},
                {"label": "expected back", "figure": "1.89 CMLOC"},
                {"label": "house edge", "figure": "5.26%", "price": true},
            ],
        })
    );
    server.execute("test", place("black", 1));
    let quote = server.execute("test", Command::Quote).to_json();
    let cost = quote["ok"]["quote"]["expected_cost"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert_eq!(cost, "300/19", "C of 3.00 on even money: two pockets of 38");
    assert_eq!(
        quote["ok"]["quote"]["slip"],
        json!({
            "stake_text": "3.00 CMLOC",
            "expected_back_text": "2.84 CMLOC",
            "house_edge": "5.26%",
            "lines": [
                {"label": "stake", "figure": "3.00 CMLOC"},
                {"label": "expected back", "figure": "2.84 CMLOC"},
                {"label": "house edge", "figure": "5.26%", "price": true},
            ],
        }),
        "two targets: no single payout to print"
    );
    // Rate change: Turbo, priced from the stub's cadence (7.5 s: 480 rounds an hour).
    server.execute("test", Command::SetRate { rate: Rate::Turbo });
    clock.advance(10);
    // Command and composition: commit fires the composition; the round's reveal fires the
    // strip (always) and, when it lost with a win, the loss shown as a win.
    let committed = server.execute("test", Command::Commit { quote_id: None });
    let state = committed.to_json()["state"].clone();
    assert_eq!(entry_of(&server, "turbo_pace").fired, 1);
    assert_eq!(entry_of(&server, "green_pockets").fired, 1);
    assert_eq!(entry_of(&server, "results_strip").fired, 1);
    let net = state["last_net"].as_i64().unwrap_or_default();
    let returned = committed.events.iter().any(|event| {
        matches!(&event.body, EventBody::OutcomeDetermined { returns, .. } if returns.values().any(|g| *g > 0))
    });
    assert_eq!(
        entry_of(&server, "loss_as_win").fired,
        u64::from(net < 0 && returned)
    );
    assert_eq!(
        entry_of(&server, "turbo_pace").text,
        "Turbo fits up to 480 rounds an hour: 75.79 CMLOC an hour at this book, against 37.89 CMLOC at Normal."
    );
    // The mechanism-only entry's copy carries only its measured rate.
    assert_eq!(
        entry_of(&server, "loss_as_win").text,
        format!(
            "This round lost overall while part of the book returned something; celebrated, it reads as a win. So far {} of rounds.",
            if net < 0 && returned { "100.00%" } else { "0.00%" }
        )
    );
    // Command: rebet.
    server.execute("test", Command::Rebet);
    assert_eq!(entry_of(&server, "one_press_rebet").fired, 1);
    // Drawer: the account read.
    server.execute("test", Command::Account);
    assert_eq!(entry_of(&server, "edge_standing").fired, 1);
}

/// Σ C of the accepted books, from the stream, as an exact `num/den`.
fn sum_of_costs(server: &TableServer) -> String {
    let (mut num, mut den) = (0_i128, 1_i128);
    for record in server.transcript() {
        for event in &record.events {
            if let EventBody::Accepted { expected_cost, .. } = &event.body {
                let (top, bottom) = expected_cost
                    .split_once('/')
                    .unwrap_or((expected_cost, "1"));
                let (top, bottom): (i128, i128) =
                    (top.parse().unwrap_or(0), bottom.parse().unwrap_or(1));
                num = num * bottom + top * den;
                den *= bottom;
            }
        }
    }
    let (mut left, mut right) = (num.abs(), den);
    while right != 0 {
        (left, right) = (right, left % right);
    }
    let divisor = left.max(1);
    if den / divisor == 1 {
        (num / divisor).to_string()
    } else {
        format!("{}/{}", num / divisor, den / divisor)
    }
}

#[test]
fn the_session_cost_is_the_sum_of_c_over_the_accepted_books_and_mining_time_divides_it() {
    let dir = std::env::temp_dir().join(format!("s21-miner-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("{e}"));
    let status = dir.join("status.json");
    // Twelve epochs collected (three hours), 6.000000 COREMINE mined: 2 an hour.
    std::fs::write(
        &status,
        json!({
            "version": 1, "family": "coremine", "status": "mining", "recipient": "test",
            "currentEpoch": {"epochNumber": "12", "pending": false},
            "totals": {"epochsCollected": 12, "epochsExpired": 0, "rewardTokens": "6000000"},
            "budget": {"budgetLeftLamports": "0", "newEpochFunded": true}
        })
        .to_string(),
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    let (mut server, clock) = server_with(5, Some(status));
    let fresh = open(&mut server);
    // Nothing played costs nothing: exactly zero hours, not "less than a hundredth".
    assert_eq!(fresh["math"]["session"]["mining"]["hours"], "0", "{fresh}");
    assert_eq!(
        fresh["math"]["session"]["mining"]["hours_text"], "0 h",
        "{fresh}"
    );
    let mut last = Value::Null;
    for round in 0..4 {
        server.execute(
            "test",
            place(if round % 2 == 0 { "red" } else { "black" }, 1 + round),
        );
        clock.advance(20);
        last = server
            .execute("test", Command::Commit { quote_id: None })
            .to_json();
    }
    let cost = &last["math"]["session"];
    assert_eq!(cost["expected_cost"], json!(sum_of_costs(&server)));
    assert_eq!(cost["rounds"], 4);
    let net: i64 = server
        .transcript()
        .iter()
        .flat_map(|record| &record.events)
        .filter_map(|event| match &event.body {
            EventBody::Settled { net, .. } => Some(*net),
            _ => None,
        })
        .sum();
    assert_eq!(
        cost["net"], net,
        "the realized net, beside the expected cost"
    );
    // 10.00 CMLOC staked on even money: C = 1000/19 atomic units; mining 2 coins (200
    // atomic units) an hour: 1000/19 / 200 = 5/19 hours.
    assert_eq!(cost["expected_cost"], "1000/19");
    assert_eq!(cost["expected_cost_text"], "0.53 CMLOC");
    assert_eq!(cost["mining"]["status"], "measured");
    assert_eq!(cost["mining"]["rate_text"], "2.00 CMLOC");
    assert_eq!(cost["mining"]["hours"], "5/19");
    assert_eq!(cost["mining"]["hours_text"], "≈ 0.26 h");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn american_roulette_serves_each_bets_edge_and_the_slip_with_no_ledger() {
    let (mut server, _) = server_with(13, None);
    let opened = server
        .execute(
            "test",
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        )
        .to_json();
    // The ledger is internal and absent here; the math is the table's, served all the same.
    assert_eq!(opened["events"].as_array().map(Vec::len), Some(1));
    assert_eq!(opened["math"]["quote_line"], json!([]));
    assert_eq!(opened["math"]["edges"], json!({}));
    server.execute("test", place("red", 1));
    let placed = server.execute("test", place("five", 1)).to_json();
    // Each bet's own price, from one chip on it alone as the economy quotes it: even money
    // keeps 2/38, the five-number bet 3/38.
    assert_eq!(
        placed["math"]["edges"],
        json!({"red": "5.26%", "five": "7.89%"})
    );
    let quote = server.execute("test", Command::Quote).to_json();
    assert_eq!(quote["ok"]["quote"]["slip"]["house_edge"], "6.58%");
    let tip = server
        .execute(
            "test",
            Command::QuoteTarget {
                target: "straight-17".into(),
            },
        )
        .to_json();
    assert_eq!(tip["ok"]["target"]["edge"], "5.26%", "{tip}");
}

#[test]
fn a_ledger_attached_from_outside_replaces_the_modules_and_a_malformed_one_refuses_the_table() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [15; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::standard();
    games.attach_ledger(
        "american-roulette",
        Ledger::parse(STUB).unwrap_or_else(|e| unreachable!("{e:?}")),
    );
    let mut bad = Ledger::parse(STUB).unwrap_or_else(|e| unreachable!("{e:?}"));
    bad.entries[1].copy = "Keeps 5.26% of it".into();
    games.register(listing(), || Box::new(Stub::new()));
    games.attach_ledger("stub-ledger", bad);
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
    let opened = server
        .execute(
            "test",
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        )
        .to_json();
    assert!(opened["math"]["session"].is_object());
    assert_eq!(server.ledger_entries().len(), 8);
    let refused = open(&mut server);
    assert_eq!(refused["refused"]["rule"], "table_unavailable");
    assert!(refused["refused"]["reason"]
        .as_str()
        .unwrap_or_default()
        .contains("green_pockets"));
    assert!(
        !refused.to_string().to_lowercase().contains("hook"),
        "the refusal reaches the agent: {refused}"
    );
}

#[test]
fn there_is_no_switch_to_take_the_math_off_the_table() {
    // The math is the table's price: no tool, command or state field turns it off.
    assert!(edge_table_server::tools::command("set_plain_table", &json!({"on": true})).is_err());
    let tools = serde_json::to_string(&edge_table_server::tools::list()).unwrap_or_default();
    assert!(!tools.contains("plain_table"));
    let (mut server, _) = server_with(19, None);
    let opened = open(&mut server);
    assert!(opened["state"].get("plain_table").is_none());
    assert!(opened["math"].get("round_plain").is_none());
}

#[test]
fn no_agent_visible_string_says_hook() {
    // Every tool the grammar lists, and every reply of a scripted session at the stub table
    // (its state, events and refusals), at the normal table and at the plain one.
    let tools = serde_json::to_string(&edge_table_server::tools::list()).unwrap_or_default();
    assert!(!tools.to_lowercase().contains("hook"), "a tool says hook");
    let (mut server, clock) = server_with(17, None);
    let mut seen = String::new();
    for command in [
        Command::OpenTable {
            game: "stub-ledger".into(),
        },
        place("red", 2),
        Command::Quote,
        Command::Commit { quote_id: None },
        Command::Rebet,
        Command::Commit { quote_id: None },
        Command::Limits,
        Command::SetLimit {
            limit: edge_table_server::care::LimitKind::Loss,
            value: Some(1_000),
        },
        Command::Run {
            runs: 5,
            projection_id: "any".into(),
        },
        Command::Account,
        Command::Statistics { window: 50 },
        Command::Favourites,
        Command::State,
    ] {
        clock.advance(5);
        seen.push_str(&server.execute("test", command).to_json().to_string());
    }
    assert!(
        seen.contains("\"edges\"") && seen.contains("\"limits\""),
        "the script reached the math and the limits"
    );
    assert!(
        !seen.to_lowercase().contains("hook"),
        "an agent-visible string says hook: {seen}"
    );
}

/// A registry entry built from `fields` over a valid exact entry.
fn entry(fields: &Value) -> String {
    let mut base = json!({
        "id": "fixture",
        "name": "Fixture",
        "class": "process",
        "kind": "exact",
        "formula": "book_cost",
        "trigger": {"kind": "command", "command": "commit"},
        "off": "opt_in",
        "copy": "Each round costs {cost} of {stake}."
    });
    for (key, value) in fields.as_object().into_iter().flatten() {
        if value.is_null() {
            base.as_object_mut().map(|b| b.remove(key));
        } else {
            base[key] = value.clone();
        }
    }
    json!([base]).to_string()
}

fn problems(json: &str) -> Vec<String> {
    Ledger::parse(json)
        .err()
        .unwrap_or_default()
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn the_registry_refuses_each_malformed_entry_with_its_fixture() {
    assert!(
        problems(&entry(&json!({}))).is_empty(),
        "the base fixture is valid"
    );
    let cases = [
        // An exact entry's copy holds a number that is not a placeholder.
        (
            json!({"copy": "Each round costs about 0.53 of {stake}."}),
            "not a placeholder: \"0.53\"",
        ),
        // A placeholder not bound to the entry's formula.
        (
            json!({"copy": "Each round costs {rate}."}),
            "{rate} is not bound",
        ),
        // A mechanism-only entry without a citation.
        (
            json!({"kind": "mechanism_only", "formula": null, "does": "It repeats the book."}),
            "lacks its citation",
        ),
        // A mechanism-only entry carrying a numeric literal other than its measured rate.
        (
            json!({"kind": "mechanism_only", "formula": null, "does": "It repeats the book.",
                   "citation": {"source": "A study", "year": 2010, "link": "https://example.org"},
                   "copy": "Players bet 30% more: {rate} here."}),
            "not a placeholder: \"30\"",
        ),
        (
            json!({"kind": "mechanism_only", "formula": null, "does": "It repeats the book.",
                   "citation": {"source": "A study", "year": 2010, "link": "https://example.org"},
                   "copy": "Each round costs {cost}."}),
            "{cost} is not bound",
        ),
        // Missing class, kind, trigger and off-state.
        (json!({"class": null}), "lacks its class"),
        (json!({"kind": null}), "lacks its kind"),
        (json!({"trigger": null}), "lacks its trigger"),
        (json!({"off": null}), "lacks its off"),
        // A rule hook has no off-state but its price; a switchable one cannot keep it.
        (json!({"class": "rule"}), "a rule entry has no off-state"),
        (json!({"off": "priced"}), "only a rule entry stays priced"),
        // Copy and names off the voice card (the ledger's own word, banned and clinic words).
        (
            json!({"copy": "This hook costs {cost} of {stake}."}),
            "breaks the voice card (\"hook\")",
        ),
        (
            json!({"copy": "Earn back {cost} of {stake}."}),
            "breaks the voice card (\"earn\")",
        ),
        (
            json!({"name": "Bonus round"}),
            "breaks the voice card (\"bonus\")",
        ),
        (
            json!({"copy": "Don't miss {cost} of {stake}."}),
            "breaks the voice card (\"don't miss\")",
        ),
        // Copy that comments on the player's choice.
        (
            json!({"copy": "A smart player stops at {cost} of {stake}."}),
            "judges the player's choice",
        ),
    ];
    for (fields, expected) in cases {
        let found = problems(&entry(&fields));
        assert!(
            found.iter().any(|problem| problem.contains(expected)),
            "{fields} should fail with {expected:?}, found {found:?}"
        );
    }
}
