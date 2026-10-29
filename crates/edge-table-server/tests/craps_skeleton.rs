//! CR-01: accept S5 for Craps through the real binary and MCP, on the local ledger.
//! The settlement oracle is the terminal's `DemoTable` + `Seat`, never a second rules engine.
mod support;

use craps_terminal::{
    craps::{
        app::LOCKED_CONTRACT,
        demo::{Bet, DemoTable},
        economy::{Roll, Seat},
        view::ResultKind,
    },
    economy::{
        adapter::Wallet,
        clock::{ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
        owner::{Economy, QualificationSeed},
        quote::policy::PolicyVersion,
        units::Cents,
    },
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    games::craps::contracts,
    protocol::{PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
    transcript,
};
use rand::{rngs::StdRng, Rng as _, SeedableRng as _};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::Duration,
};
use support::{journal, journal_available, serve_with, socket::Socket, state_dir, Client, Server};

fn events<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

struct Table {
    client: Client,
    server: Server,
    dir: PathBuf,
    seed: [u8; 32],
    rng: StdRng,
    drawn: Vec<Value>,
    public: Vec<Value>,
    browser: Option<Socket>,
}

impl Table {
    fn new(name: &str, byte: u8) -> Self {
        Self::transport(name, byte, false)
    }

    fn transport(name: &str, byte: u8, browser: bool) -> Self {
        let dir = state_dir(name);
        let seed = [byte; 32];
        let seed_path = dir.with_extension("seed");
        std::fs::write(&seed_path, format!("{byte:02x}").repeat(32))
            .unwrap_or_else(|e| unreachable!("seed: {e}"));
        let server = serve_with(
            &dir,
            &["--seed-file", seed_path.to_str().unwrap_or_default()],
        );
        let client = Client::connect(&server);
        let browser = browser.then(|| Socket::connect(&server.url, &dir));
        let mut table = Self {
            client,
            server,
            dir,
            seed,
            rng: StdRng::seed_from_u64(table_seed(&seed, DEVELOPMENT, "craps", 0)),
            drawn: Vec::new(),
            public: Vec::new(),
            browser,
        };
        table.ok("open_table", &json!({"game": "craps"}));
        table
    }

    /// Every command (including reads and refusals) proves stream/snapshot agreement and
    /// checks exactly which dice have become public, in event order.
    fn call(&mut self, tool: &str, args: &Value) -> Value {
        let reply = self.request(tool, args);
        let mut committed = None;
        for event in reply["events"].as_array().into_iter().flatten() {
            match event["kind"].as_str() {
                Some("committed") => {
                    assert_eq!(tool, "commit");
                    assert!(committed.replace(event["intent"].clone()).is_none());
                }
                Some("outcome_determined") => {
                    assert_eq!(tool, "commit");
                    assert_eq!(
                        committed.take(),
                        Some(event["intent"].clone()),
                        "own earlier commitment: {event}"
                    );
                    let expected = [
                        self.rng.random_range(1..=6_u8),
                        self.rng.random_range(1..=6_u8),
                    ];
                    assert_eq!(
                        event["outcome"]["dice"],
                        json!(expected),
                        "public seed derivation"
                    );
                    self.drawn.push(json!(expected));
                }
                _ => {}
            }
            self.probe(&json!({"events": [event]}));
            if event["kind"] == "game_state" {
                self.game_history(&event["state"]);
            }
            self.public.push(event.clone());
        }
        self.probe(&reply);
        let all = self.request("events", &json!({"since": 0}));
        assert_eq!(
            all["events"],
            json!(self.public),
            "raw events read preserves all public fields"
        );
        self.probe(&all);
        assert_eq!(all["state"], reply["state"]);
        let stream: Vec<PublicEvent> = serde_json::from_value(all["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}"));
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&stream)).unwrap_or_default(),
            reply["state"],
            "after {tool}"
        );
        if !self.drawn.is_empty() || !reply["state"]["game"].is_null() {
            self.game_history(&reply["state"]["game"]);
        }
        let history: Vec<_> = self.drawn.iter().rev().take(100).cloned().collect();
        let served: Vec<_> = reply["state"]["history"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|outcome| outcome["dice"].clone())
            .collect();
        assert_eq!(served, history, "snapshot history after {tool}");
        reply
    }

    fn request(&mut self, tool: &str, args: &Value) -> Value {
        // The real node allows 20 commands/s. A rate refusal changes no game state
        // and is not recorded; allow its bucket to refill without relaxing the gate.
        for _ in 0..20 {
            let reply = self.browser.as_mut().map_or_else(
                || self.client.call(tool, args),
                |browser| browser.call(tool, args),
            );
            if reply["refused"]["rule"] != "rate_limit" {
                return reply;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        unreachable!("rate limit never recovered for {tool}");
    }

    fn ok(&mut self, tool: &str, args: &Value) -> Value {
        let reply = self.call(tool, args);
        assert!(reply["ok"].is_object(), "{tool}: {reply}");
        reply
    }

    fn place(&mut self, target: &str, chips: u32) -> Value {
        self.ok("place", &json!({"target": target, "chips": chips}))
    }

    fn roll(&mut self) -> Value {
        let reply = self.ok("commit", &json!({}));
        assert_eq!(events(&reply, "credited").len(), 1, "{reply}");
        let available = journal_available(&self.dir);
        assert_eq!(events(&reply, "credited")[0]["balance"], available);
        let state = &reply["state"];
        let held: i64 = state["locked"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|target| {
                state["book"][target.as_str().unwrap_or_default()]
                    .as_i64()
                    .unwrap_or_default()
            })
            .sum();
        assert_eq!(
            state["balance"].as_i64(),
            Some(available - state["total_bet"].as_i64().unwrap_or_default() + held)
        );
        reply
    }

    fn game_history(&self, game: &Value) {
        assert_eq!(game["rolls"], self.drawn.len());
        assert_eq!(
            game["history"],
            json!(self.drawn.iter().rev().take(100).rev().collect::<Vec<_>>())
        );
        assert_eq!(
            game["last_roll"]["dice"],
            self.drawn.last().cloned().unwrap_or_default()
        );
    }

    /// Dice-shaped arrays can only refer to already revealed rolls. In particular,
    /// quotes/edits/refusals cannot disclose an as-yet uncommitted roll. Repeated past
    /// faces are legitimate; exact history-prefix assertions establish their provenance.
    fn probe(&self, value: &Value) {
        self.probe_at(value, &[], value);
    }

    fn probe_at(&self, value: &Value, path: &[String], root: &Value) {
        match value {
            Value::Array(items) => {
                if items.len() == 2
                    && items
                        .iter()
                        .all(|v| v.as_u64().is_some_and(|n| (1..=6).contains(&n)))
                {
                    let location: Vec<_> = path.iter().map(String::as_str).collect();
                    let allowed = match location.as_slice() {
                        ["events", index, "outcome", "dice"] => {
                            root["events"][index.parse::<usize>().unwrap_or_default()]["kind"]
                                == "outcome_determined"
                        }
                        ["events", index, "state", "history", _]
                        | ["events", index, "state", "last_roll", "dice"] => {
                            root["events"][index.parse::<usize>().unwrap_or_default()]["kind"]
                                == "game_state"
                        }
                        ["state", "game", "history", _]
                        | ["state", "game", "last_roll", "dice"]
                        | ["state", "history", _, "dice"] => true,
                        _ => false,
                    };
                    assert!(allowed, "unexpected dice location: {path:?}");
                    assert!(self.drawn.contains(value), "unrevealed dice: {value}");
                } else {
                    for (index, item) in items.iter().enumerate() {
                        self.probe_at(item, &[path, &[index.to_string()]].concat(), root);
                    }
                }
            }
            Value::Object(items) => {
                for (key, item) in items {
                    self.probe_at(item, &[path, std::slice::from_ref(key)].concat(), root);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn dark_contracts_are_locked_and_every_obligation_is_named_over_mcp() {
    let mut table = Table::new("cr01-dark", 0x05);
    table.ok("select_chip", &json!({"value": 100}));
    for _ in 0..80 {
        let state = table.ok("state", &json!({}))["state"].clone();
        if state["game"]["point"].is_null() {
            if state["book"].get("craps.dont-pass").is_none() {
                table.place("craps.dont-pass", 1);
            }
        } else if state["book"].get("craps.dont-come").is_none() {
            table.place("craps.dont-come", 1);
        }
        let rolled = table.roll();
        let contracts = rolled["state"]["game"]["contracts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if !contracts.iter().any(|c| c["bet"] == "craps.dont-pass")
            || !contracts.iter().any(|c| c["bet"] == "craps.dont-come")
        {
            continue;
        }
        for contract in &contracts {
            let target = contract["target"].as_str().unwrap_or_default();
            assert_eq!(contract["locked"], true, "{contract}");
            assert!(rolled["state"]["locked"]
                .as_array()
                .is_some_and(|locks| locks.contains(&json!(target))));
            let removed = table.call("remove", &json!({"target": target}));
            assert_eq!(removed["refused"]["rule"], "contract_locked");
            assert_eq!(removed["refused"]["reason"], LOCKED_CONTRACT);
            assert_eq!(removed["state"]["book"], rolled["state"]["book"]);
        }
        let names: Vec<_> = contracts
            .iter()
            .map(|c| {
                let bet = Bet::all()
                    .into_iter()
                    .find(|b| json!(b.target_id()) == c["bet"])
                    .unwrap_or_else(|| unreachable!("{c}"));
                format!("{} on {}", bet.label(), c["point"])
            })
            .collect();
        let refused = table.call("open_table", &json!({"game": "american-roulette"}));
        assert_eq!(refused["refused"]["rule"], "obligation");
        assert_eq!(
            refused["refused"]["reason"],
            format!("{} — roll until they resolve", names.join(", "))
        );
        assert!(!refused["refused"]["reason"]
            .as_str()
            .unwrap_or_default()
            .contains('\n'));
        return;
    }
    unreachable!("seed never established both dark contracts");
}

#[test]
fn every_book_refused_returns_riding_principal_but_keeps_fresh_reservations() {
    let mut table = Table::new("cr01-refused", 0x05);
    table.ok("select_chip", &json!({"value": 100}));
    let mut first = Value::Null;
    for _ in 0..20 {
        table.place("craps.win.6", 6);
        first = table.roll();
        if first["state"]["book"].get("craps.win.6").is_some() {
            break;
        }
    }
    assert_eq!(first["state"]["book"], json!({"craps.win.6": 600}));
    assert!(first["state"]["locked"]
        .as_array()
        .is_none_or(Vec::is_empty));
    table.ok("select_chip", &json!({"value": 50_000}));
    let before = table.place("craps.two", 1);
    let available = journal_available(&table.dir);
    let refused = table.call("commit", &json!({}));
    assert!(refused["refused"].is_object(), "{refused}");
    assert_eq!(refused["state"]["phase"], "open");
    assert_eq!(events(&refused, "book_changed").len(), 1);
    assert_eq!(events(&refused, "book_changed")[0]["command"], "carry");
    assert!(
        refused["refused"]["reason"]
            .as_str()
            .is_some_and(|r| r.contains("Place to Win 6 came down, principal returned")),
        "{refused}"
    );
    for kind in ["accepted", "outcome_determined", "settled", "credited"] {
        assert!(events(&refused, kind).is_empty(), "{refused}");
    }
    assert_eq!(refused["state"]["book"], json!({"craps.two": 50_000}));
    for field in ["history", "last_roll", "rolls", "point"] {
        assert_eq!(
            refused["state"]["game"][field],
            before["state"]["game"][field]
        );
    }
    let mut remaining = DemoTable::default();
    remaining
        .place(Bet::Two, 50_000)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let numbers: std::collections::BTreeMap<_, _> = (2..=12)
        .map(|total| (total, remaining.net_for(total)))
        .collect();
    assert_eq!(refused["state"]["game"]["numbers"], json!(numbers));
    assert_eq!(
        refused["state"]["balance"].as_i64(),
        before["state"]["balance"].as_i64().map(|b| b + 600)
    );
    assert_eq!(journal_available(&table.dir), available);
    // The refusal did not consume the next dice: Table::call's independent generator
    // checks the next successful roll too.
    table.ok("remove", &json!({"target": "craps.two"}));
    table.ok("select_chip", &json!({"value": 100}));
    table.place("craps.field", 1);
    table.roll();
}

/// Independent terminal economy, with the same policy/seed as the development ledger.
/// Only its published layout and seat APIs are used; no payout is calculated here.
struct Terminal {
    table: DemoTable,
    seat: Seat,
    stakes: BTreeMap<u64, i64>,
    clock: ScriptedClock,
}

impl Terminal {
    fn new(seed: [u8; 32], genesis: i64) -> Self {
        let clock = ScriptedClock::at(UnixTime(genesis));
        let economy = Economy::genesis_qualification_under(
            PolicyVersion::COREMINE,
            clock.clone(),
            QualificationSeed::new(seed),
        )
        .unwrap_or_else(|e| unreachable!("oracle genesis: {e}"));
        Self {
            table: DemoTable::default(),
            seat: Seat::new(Wallet::new(economy)),
            stakes: BTreeMap::new(),
            clock,
        }
    }

    fn compare_roll(&mut self, remote: &Value, covered: &mut BTreeSet<Bet>) {
        let outcome = events(remote, "outcome_determined")[0];
        let dice: [u8; 2] = serde_json::from_value(outcome["outcome"]["dice"].clone())
            .unwrap_or_else(|e| unreachable!("dice: {e}"));
        let start = self.seat.wallet().economy().log().len();
        let Roll::Drawn(drawn) = self.seat.roll(&self.table, || dice) else {
            unreachable!("terminal refused the MCP layout");
        };
        assert!(
            drawn.note.is_none(),
            "terminal refused part of the layout: {:?}",
            drawn.note
        );
        assert!(outcome["outcome"].get("refused").is_none(), "{outcome}");
        let before = contracts::target_ids(&drawn.layout);
        let after = contracts::target_ids(&drawn.next);
        let receipts: Vec<_> = drawn
            .next
            .settlements
            .iter()
            .map(|receipt| {
                let kind = format!("{:?}", receipt.kind).to_ascii_lowercase();
                let mut result = json!({
                    "target": before[&receipt.id],
                    "kind": kind,
                    "stake": receipt.stake,
                    "odds": receipt.odds,
                    "gross_return": receipt.gross_return,
                    "net": receipt.net,
                });
                if receipt.kind == ResultKind::Travel {
                    result["travelled_to"] = json!(after[&receipt.id]);
                }
                if matches!(
                    receipt.kind,
                    ResultKind::Win | ResultKind::Loss | ResultKind::Push
                ) {
                    covered.insert(receipt.bet);
                }
                result
            })
            .collect();
        assert_eq!(
            outcome["outcome"]["returns"],
            json!(receipts),
            "per-wager terminal receipts"
        );
        self.compare_books(remote, start);
        self.table = drawn.next;
        self.table.set_balance(self.seat.view(&self.table));
        assert_eq!(remote["state"]["balance"], self.seat.view(&self.table));
        assert_eq!(remote["state"]["game"]["point"], json!(self.table.point));
        let ids = contracts::target_ids(&self.table);
        let book: BTreeMap<_, _> = self
            .table
            .wagers()
            .iter()
            .map(|w| (ids[&w.id].clone(), w.stake))
            .collect();
        assert_eq!(remote["state"]["book"], json!(book));
    }

    fn compare_books(&mut self, remote: &Value, start: usize) {
        let wallet = self.seat.wallet();
        let economic = wallet.economy();
        let tail = &economic.log()[start..];
        let accepted: Vec<_> = tail
            .iter()
            .filter_map(|e| match &e.event {
                EconomicEvent::Accepted(a) => {
                    self.stakes.insert(a.book.0, a.quote.terms.stake.0);
                    Some((a.book.0, a.quote.terms.stake.0))
                }
                _ => None,
            })
            .collect();
        let actual_accepted: Vec<_> = events(remote, "accepted")
            .into_iter()
            .map(|a| {
                (
                    a["book_id"]
                        .as_str()
                        .unwrap_or_default()
                        .parse::<u64>()
                        .unwrap_or_default(),
                    a["stake"].as_i64().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(actual_accepted, accepted, "same books admitted in order");
        let settled: Vec<_> = tail
            .iter()
            .filter_map(|e| match &e.event {
                EconomicEvent::Settled(s) => Some((
                    s.book.0,
                    s.gross.0,
                    s.gross.0 - self.stakes[&s.book.0],
                    s.paid_now.0,
                    s.queued.0,
                )),
                _ => None,
            })
            .collect();
        let actual_settled: Vec<_> = events(remote, "settled")
            .into_iter()
            .map(|s| {
                (
                    // The shared protocol elides the book ID when exactly one book settles.
                    s["book_id"].as_str().map_or_else(
                        || {
                            assert_eq!(settled.len(), 1);
                            settled[0].0
                        },
                        |id| id.parse::<u64>().unwrap_or_default(),
                    ),
                    s["gross"].as_i64().unwrap_or_default(),
                    s["net"].as_i64().unwrap_or_default(),
                    s["paid_now"].as_i64().unwrap_or_default(),
                    s["queued"].as_i64().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(actual_settled, settled, "every book's terminal settlement");
        assert_eq!(
            events(remote, "credited")[0]["balance"],
            wallet.available().0,
            "terminal journal balance"
        );
        drop(economic);
    }
}

#[test]
fn all_28_base_targets_settle_like_the_terminal_economy_over_mcp() {
    let mut remote = Table::new("cr01-all-targets", 0x35);
    let mut terminal = Terminal::new(remote.seed, exported(&remote.dir).0.genesis);
    remote.ok("select_chip", &json!({"value": 100}));
    let roster: BTreeSet<_> = Bet::all().into_iter().collect();
    assert_eq!(roster.len(), 28);
    let mut placed = BTreeSet::new();
    let mut decided = BTreeSet::new();
    for _ in 0..120 {
        for bet in &roster {
            if decided.contains(bet)
                || terminal.table.availability(*bet).is_err()
                || terminal
                    .table
                    .wagers()
                    .iter()
                    .any(|w| w.bet == *bet && w.point.is_none())
            {
                continue;
            }
            remote.place(&bet.target_id(), 1);
            terminal
                .table
                .place(*bet, 100)
                .unwrap_or_else(|e| unreachable!("oracle place {bet:?}: {e}"));
            placed.insert(*bet);
        }
        // Reads before every commitment are part of the dice disclosure probe too.
        remote.ok("state", &json!({}));
        remote.call("quote", &json!({}));
        let rolled = remote.roll();
        let (_, records) = exported(&remote.dir);
        let time = records
            .iter()
            .rev()
            .find(|record| matches!(record.command, Command::Commit { .. }))
            .map_or_else(|| unreachable!("no commit record"), |record| record.time);
        terminal.clock.set(UnixTime(time));
        terminal.compare_roll(&rolled, &mut decided);
        if placed == roster && decided == roster {
            return;
        }
    }
    assert_eq!(placed, roster, "all base targets placed");
    assert_eq!(
        decided, roster,
        "all base targets have a decided terminal receipt"
    );
}

fn exported(dir: &Path) -> (transcript::Header, Vec<transcript::Record>) {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl"))
        .unwrap_or_else(|e| unreachable!("transcript: {e}"));
    transcript::parse(&text).unwrap_or_else(|e| unreachable!("parse: {e}"))
}

fn play_and_replay(name: &str, browser: bool) -> (Vec<Value>, Vec<Value>) {
    let mut table = Table::transport(name, 0x41, browser);
    table.ok("select_chip", &json!({"value": 100}));
    let mut served = Value::Null;
    for _ in 0..12 {
        let state = table.ok("state", &json!({}));
        if state["state"]["game"]["point"].is_null()
            && state["state"]["book"].get("craps.pass").is_none()
        {
            table.place("craps.pass", 1);
        }
        table.place("craps.field", 1);
        served = table.roll()["state"].clone();
    }
    let Table {
        client,
        server,
        dir,
        seed,
        drawn,
        browser,
        ..
    } = table;
    drop(client);
    drop(browser);
    drop(server);
    let (header, records) = exported(&dir);
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let mut ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    if let Some(amount) = header.house_donation {
        ledger = ledger
            .with_house_donation(Cents(amount))
            .unwrap_or_else(|e| unreachable!("donation: {e}"));
    }
    let ledger = ledger
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let journal_handle = ledger.journal_handle();
    let mut replayed = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(
        serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
        served
    );
    assert_eq!(
        journal_handle.envelopes(),
        journal(&dir).0,
        "exact economy journal replay"
    );
    let canonical = transcript::canonical_journal(&records);
    assert_eq!(
        transcript::canonical_journal(replayed.transcript()),
        canonical
    );
    (drawn, canonical)
}

#[test]
fn two_seeded_mcp_servers_and_transcript_replay_have_identical_canonical_journals() {
    let first = play_and_replay("cr01-replay-a", false);
    let second = play_and_replay("cr01-replay-b", false);
    assert_eq!(first.0, second.0, "same seed, same dice");
    assert_eq!(first.1, second.1, "same commands, same canonical journal");
    let browser = play_and_replay("cr01-replay-browser", true);
    assert_eq!(first.0, browser.0, "browser and MCP dice");
    assert_eq!(
        first.1, browser.1,
        "browser and MCP canonical journal parity"
    );
}

#[test]
#[should_panic(expected = "unexpected dice location")]
fn the_probe_rejects_a_precommit_leak_even_when_the_faces_repeat() {
    let mut table = Table::new("cr01-probe-canary", 0x41);
    table.place("craps.field", 1);
    table.roll();
    // A future pair may repeat an earlier pair. Its location still has to establish
    // that it is history, rather than a disclosure on a quote before commitment.
    table.probe(&json!({"ok": {"future_dice": table.drawn[0]}}));
}
