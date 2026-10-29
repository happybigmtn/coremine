//! Composing any book at Stormglass Roulette over MCP (XLR-04): an agent drives the Table
//! Server's real binary through the stdio proxy on the local ledger with the shared grammar
//! (`select_chip`, `place`, `remove`, `undo`, `clear`, `double`, `rebet`, `quote`, `commit`)
//! and every European family. After every step the fold of the public stream equals the
//! served snapshot, a refusal is a value that leaves the economy journal exactly as it was,
//! and after every spin the balance is the journal's. The quote names whichever limit binds
//! and is identified by terms that carry the exact `MODEL_ID`. The table limit and a bet
//! while the book is committed cannot be reached over MCP on the local ledger (its balance
//! is far below 125,000 and it settles inside the commit call), so they are driven at the
//! game module seam. Set `XLR_EVIDENCE_DIR` to save the MCP exchange and the transcript.
mod support;

use craps_terminal::xxxtreme_lightning_roulette::rules::{MODEL_ID, TABLE_LIMIT};
use edge_table_server::{
    game::{GameCommand, GameModule, GameRegistry, OpenContext},
    games::xxxtreme_lightning_roulette::roster,
    protocol::{PublicEvent, Snapshot, Unit},
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use support::{journal_available, serve, state_dir, Client};

const GAME: &str = "xxxtreme-lightning-roulette";

/// One target of every European family: straight, split, street, both zero streets,
/// corner, first four, line, column, dozen and each even chance.
const EVERY_FAMILY: [&str; 16] = [
    "straight-17",
    "split-17-20",
    "street-16",
    "zero-street-1",
    "zero-street-2",
    "corner-17",
    "first-four",
    "line-16",
    "column-2",
    "dozen-3",
    "red",
    "black",
    "even",
    "odd",
    "low",
    "high",
];

/// An agent whose every call is checked against the stream and the journal.
struct Agent {
    client: Client,
    dir: PathBuf,
    log: Vec<Value>,
}

fn journal_lines(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("journal.jsonl"))
        .unwrap_or_default()
        .lines()
        .count()
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events: {reply}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

impl Agent {
    fn connect(name: &str) -> (Self, support::Server) {
        let dir = state_dir(name);
        let server = serve(&dir);
        let agent = Self {
            client: Client::connect(&server),
            dir,
            log: Vec::new(),
        };
        (agent, server)
    }

    /// One call: the fold equals the served snapshot after it, a refusal writes no journal
    /// line, and a reply carrying a credit leaves the balance at the journal's.
    /// One MCP call, waiting out the identity's command rate (20 a second, bursts of 40):
    /// a `rate_limit` refusal records nothing, so the call is simply sent again.
    fn send(&mut self, tool: &str, arguments: &Value) -> Value {
        loop {
            let reply = self.client.call(tool, arguments);
            if reply["refused"]["rule"] != "rate_limit" {
                return reply;
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }

    fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let before = journal_lines(&self.dir);
        let reply = self.send(tool, arguments);
        self.log
            .push(json!({"tool": tool, "arguments": arguments, "reply": reply}));
        // A table refusal writes nothing. A book the ledger refuses at admission (its
        // events start with `committed`) is the economy's own `refused` record instead.
        if reply.get("refused").is_some() && reply["events"][0]["kind"] != "committed" {
            assert_eq!(
                journal_lines(&self.dir),
                before,
                "{tool} was refused yet wrote to the journal: {reply}"
            );
            assert_eq!(kinds(&reply), ["refused"], "{reply}");
        }
        if kinds(&reply).iter().any(|kind| kind == "credited") {
            assert_eq!(
                reply["state"]["balance"].as_i64(),
                Some(journal_available(&self.dir)),
                "the balance after a spin is the journal's"
            );
        }
        self.assert_folds_to_served(&reply["state"]);
        reply
    }

    fn ok(&mut self, tool: &str, arguments: &Value) -> Value {
        let reply = self.call(tool, arguments);
        assert!(reply["ok"].is_object(), "{tool} {arguments}: {reply}");
        reply
    }

    fn refused(&mut self, tool: &str, arguments: &Value, rule: &str) -> Value {
        let reply = self.call(tool, arguments);
        assert_eq!(
            reply["refused"]["rule"], rule,
            "{tool} {arguments}: {reply}"
        );
        reply
    }

    fn assert_folds_to_served(&mut self, served: &Value) {
        let reply = self.send("events", &json!({"since": 0}));
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"));
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
            *served,
            "fold of {} events differs from the served snapshot",
            events.len()
        );
    }

    /// A spin of the book on the felt: the balance moves by the settlement's net.
    fn spin(&mut self) -> Value {
        let before = journal_available(&self.dir);
        let committed = self.ok("commit", &json!({}));
        assert_eq!(
            kinds(&committed),
            [
                "committed",
                "accepted",
                "outcome_determined",
                "settled",
                "credited"
            ]
        );
        let net = committed["events"][3]["net"].as_i64().unwrap_or_default();
        assert_eq!(journal_available(&self.dir), before + net);
        assert_eq!(committed["state"]["book"], json!({}));
        committed
    }

    fn save_evidence(&self) {
        let Some(out) = std::env::var_os("XLR_EVIDENCE_DIR") else {
            return;
        };
        let out = PathBuf::from(out);
        std::fs::create_dir_all(&out).unwrap_or_else(|e| unreachable!("evidence dir: {e}"));
        let lines: String = self
            .log
            .iter()
            .map(|entry| entry.to_string() + "\n")
            .collect();
        std::fs::write(out.join("compose-mcp-exchange.jsonl"), lines)
            .unwrap_or_else(|e| unreachable!("write: {e}"));
        std::fs::copy(
            self.dir.join("transcript.jsonl"),
            out.join("compose-transcript.jsonl"),
        )
        .unwrap_or_else(|e| unreachable!("copy transcript: {e}"));
    }
}

/// The whole journey; returns the last reply.
fn compose(agent: &mut Agent) -> Value {
    let every = every_family(agent);
    edit(agent, &every);
    binding_limits(agent);

    // A second spin of the rebet book, then a balance too small to rebet it.
    agent.ok("rebet", &json!({}));
    agent.spin();
    let balance = journal_available(&agent.dir);
    agent.ok("withdraw", &json!({"amount": balance - 100}));
    agent.refused("rebet", &json!({}), "no_affordable_previous_book");
    agent.ok("select_chip", &json!({"value": 10}));
    agent.ok("place", &json!({"target": "zero-street-2", "chips": 2}));
    agent.spin();

    // The last word: a quote of a fresh book, which the replay must reach too.
    agent.ok("place", &json!({"target": "odd"}));
    agent.ok("quote", &json!({}))
}

/// Opens the table, places one 0.10 chip on every family and spins that book on the quote
/// the agent saw. Returns the book.
fn every_family(agent: &mut Agent) -> serde_json::Map<String, Value> {
    let opened = agent.ok("open_table", &json!({"game": GAME}));
    let start = opened["state"]["balance"].as_i64().unwrap_or_default();
    assert_eq!(start, journal_available(&agent.dir));

    // Every family, one 0.10 chip each.
    agent.ok("select_chip", &json!({"value": 10}));
    let mut last = Value::Null;
    for target in EVERY_FAMILY {
        last = agent.ok("place", &json!({"target": target}));
        assert_eq!(last["events"][0]["command"], "place");
    }
    let every: serde_json::Map<String, Value> = EVERY_FAMILY
        .iter()
        .map(|target| ((*target).to_owned(), json!(10)))
        .collect();
    assert_eq!(last["state"]["book"], Value::Object(every.clone()));
    assert_eq!(last["state"]["total_bet"], 160);
    assert_eq!(last["state"]["balance"], start - 160);
    assert_eq!(
        journal_available(&agent.dir),
        start,
        "placing writes nothing"
    );

    // The book quote: priced, admissible, identified by its terms.
    let quoted = agent.ok("quote", &json!({}));
    let quote = &quoted["ok"]["quote"];
    assert_eq!(quote["stake"], 160);
    assert_eq!(quote["admissibility"], json!({"ok": true}), "{quote}");
    let quote_id = quote["quote_id"].as_str().unwrap_or_default().to_owned();
    let spun = agent.ok("commit", &json!({"quote_id": quote_id}));
    assert_eq!(spun["events"][1]["quote_id"], quote_id.as_str());
    assert_model_id(&agent.dir, &quote_id);
    every
}

/// The shared grammar's refusals, then rebet, undo, remove, clear and a capped double.
fn edit(agent: &mut Agent, every: &serde_json::Map<String, Value>) {
    // Shared-grammar refusals: values the agent need not retry.
    agent.refused("place", &json!({"target": "split-0-00"}), "unknown_target");
    agent.refused("place", &json!({"target": "red", "chips": 0}), "stake_step");
    agent.refused("select_chip", &json!({"value": 20}), "chip_unavailable");
    agent.refused(
        "place_neighbours",
        &json!({"centre": "17", "count": 2}),
        "not_at_this_table",
    );
    agent.refused("double", &json!({}), "empty_book");
    agent.refused("commit", &json!({}), "empty_book");

    // Rebet onto the empty book puts back the last spin's book, as one undoable edit.
    let rebet = agent.ok("rebet", &json!({}));
    assert_eq!(rebet["events"][0]["command"], "rebet");
    assert_eq!(rebet["state"]["book"], Value::Object(every.clone()));
    agent.refused("rebet", &json!({}), "book_not_empty");
    let undone = agent.ok("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({}));
    agent.refused("undo", &json!({}), "nothing_to_undo");

    // Remove: one chip of the selected value, or what is left.
    agent.ok("select_chip", &json!({"value": 50}));
    agent.ok("place", &json!({"target": "dozen-1", "chips": 3}));
    let removed = agent.ok("remove", &json!({"target": "dozen-1"}));
    assert_eq!(removed["events"][0]["command"], "remove");
    assert_eq!(removed["state"]["book"], json!({"dozen-1": 100}));
    agent.ok("select_chip", &json!({"value": 500}));
    let rest = agent.ok("remove", &json!({"target": "dozen-1"}));
    assert_eq!(rest["state"]["book"], json!({}));
    agent.refused("remove", &json!({"target": "dozen-1"}), "nothing_on_target");
    let back = agent.ok("undo", &json!({}));
    assert_eq!(back["state"]["book"], json!({"dozen-1": 100}));

    // Clear is one undoable edit.
    agent.ok("place", &json!({"target": "corner-1"}));
    let cleared = agent.ok("clear", &json!({}));
    assert_eq!(cleared["events"][0]["command"], "clear");
    assert_eq!(cleared["state"]["book"], json!({}));
    let restored = agent.ok("undo", &json!({}));
    assert_eq!(
        restored["state"]["book"],
        json!({"dozen-1": 100, "corner-1": 500})
    );
    agent.ok("clear", &json!({}));

    // Double: straight 17 at 60.00 holds at its 100.00 maximum and the detail names it.
    agent.ok("select_chip", &json!({"value": 2_500}));
    agent.ok("place", &json!({"target": "straight-17", "chips": 2}));
    agent.ok("select_chip", &json!({"value": 500}));
    agent.ok("place", &json!({"target": "straight-17", "chips": 2}));
    agent.ok("place", &json!({"target": "red"}));
    let doubled = agent.ok("double", &json!({}));
    assert_eq!(doubled["events"][0]["command"], "double");
    assert_eq!(
        doubled["state"]["book"],
        json!({"straight-17": 10_000, "red": 1_000})
    );
    assert_eq!(
        doubled["ok"]["capped"],
        json!([{"target": "straight-17", "rule": "target_limit",
                "reason": "Per-target limit reached", "live_limit": 10_000}])
    );
    agent.refused("place", &json!({"target": "straight-17"}), "target_limit");
}

/// With straight 17 full and 10.00 on Red: each binding limit, named.
fn binding_limits(agent: &mut Agent) {
    // Each binding limit, named. The target's own maximum: straight 17 is full.
    let full = agent.ok("quote", &json!({"target": "straight-17"}));
    assert_eq!(full["ok"]["target"]["live_maximum"], 0, "{full}");
    assert_eq!(full["ok"]["target"]["live_rule"], "target_limit", "{full}");
    assert_eq!(
        full["ok"]["target"]["admissibility"]["refused"]["rule"],
        "target_limit"
    );
    // The economy's live limits: A1 for a straight, A6 for every other family.
    let straight = agent.ok("quote", &json!({"target": "straight-0"}));
    let target = &straight["ok"]["target"];
    assert_eq!(target["live_rule"], "A1", "{target}");
    let live = target["live_maximum"].as_i64().unwrap_or_default();
    assert!(live > 0 && live < 10_000, "A1 binds below 100.00: {target}");
    for id in ["split-17-20", "zero-street-2", "first-four", "column-1"] {
        let other = agent.ok("quote", &json!({"target": id}));
        let target = &other["ok"]["target"];
        assert_eq!(target["live_rule"], "A6", "{target}");
        assert!(
            target["live_maximum"].as_i64().unwrap_or_default()
                < target["limit"].as_i64().unwrap_or_default(),
            "A6 binds below the target's maximum: {target}"
        );
    }
    // The balance, where it is the least room (an even chance on an empty seat).
    let even = agent.ok("quote", &json!({"target": "high"}));
    assert_eq!(
        even["ok"]["target"]["live_rule"], "insufficient_balance",
        "{even}"
    );
    // The book past the live limit: the quote names A1, and the ledger refuses the commit
    // and records the refusal itself; the book stays on the felt.
    let book_quote = agent.ok("quote", &json!({}));
    let refusal = &book_quote["ok"]["quote"]["admissibility"]["refused"];
    assert_eq!(refusal["rule"], "A1", "{book_quote}");
    assert!(refusal["live_limit"].as_i64().unwrap_or_default() > 0);
    let lines = journal_lines(&agent.dir);
    let ledger = agent.refused("commit", &json!({}), "A1");
    assert_eq!(kinds(&ledger), ["committed", "refused"], "{ledger}");
    assert_eq!(
        ledger["state"]["phase"], "open",
        "the book stays on the felt"
    );
    assert_eq!(journal_lines(&agent.dir), lines + 1);
    assert_economy_refusal(&agent.dir, "A1");
    agent.ok("clear", &json!({}));
}

/// The economy journal's accepted book for `quote_id` was priced on terms naming the exact
/// `MODEL_ID`: the served quote ID is the digest of those terms.
fn assert_model_id(dir: &Path, quote_id: &str) {
    let text = std::fs::read_to_string(dir.join("journal.jsonl")).unwrap_or_default();
    let accepted = text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["event"]["quote"]["id"] == quote_id)
        .unwrap_or_else(|| unreachable!("no accepted book for quote {quote_id}"));
    assert_eq!(accepted["event"]["type"], "accepted");
    assert_eq!(accepted["event"]["quote"]["terms"]["model_id"], MODEL_ID);
}

/// The economy's own record of a book refused at admission: the last journal line, naming
/// the rule and the exact `MODEL_ID`, with no money moved.
fn assert_economy_refusal(dir: &Path, rule: &str) {
    let text = std::fs::read_to_string(dir.join("journal.jsonl")).unwrap_or_default();
    let last: Value = text
        .lines()
        .last()
        .and_then(|line| serde_json::from_str(line).ok())
        .unwrap_or_default();
    assert_eq!(last["event"]["type"], "refused", "{last}");
    assert_eq!(last["event"]["reason"], rule, "{last}");
    assert_eq!(last["event"]["model_id"], MODEL_ID, "{last}");
}

#[test]
fn an_agent_composes_every_european_bet_over_mcp_on_the_local_ledger() {
    let (mut agent, server) = Agent::connect("xlr-compose");
    compose(&mut agent);
    drop(server);
    agent.save_evidence();
}

fn seed(dir: &Path) -> [u8; 32] {
    let text = std::fs::read_to_string(dir.join("seed")).unwrap_or_default();
    let text = text.trim();
    let mut seed = [0_u8; 32];
    for (index, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .unwrap_or_else(|e| unreachable!("seed hex: {e}"));
    }
    seed
}

#[test]
fn the_compose_transcript_replays_to_the_same_snapshot_and_journal() {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        server::{Identity, TableServer},
        transcript,
    };

    let (mut agent, server) = Agent::connect("xlr-compose-replay");
    let last = compose(&mut agent);
    let dir = agent.dir.clone();
    drop(agent);
    drop(server);

    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let ledger = LocalLedger::development(clock.clone(), seed(&dir))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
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
        last["state"]
    );
    assert_eq!(journal.envelopes(), support::journal(&dir).0);
}

fn unit() -> Unit {
    Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    }
}

/// The table limit binds only with a balance above 125,000, which the local ledger's
/// development seat never holds: driven at the module seam, the quote's room names it, and
/// below the straight's A1 live limit, so the server's tooltip would name it too.
#[test]
fn a_target_quote_names_the_table_limit_when_it_binds() {
    let mut table = GameRegistry::standard()
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("open: {e:?}"));
    table.open(OpenContext {
        spendable: 20_000_000,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });
    let chip = |table: &mut Box<dyn GameModule>, value: i64| {
        table
            .command(&GameCommand::SelectChip { value })
            .unwrap_or_else(|e| unreachable!("chip {value}: {e:?}"));
    };
    let place = |table: &mut Box<dyn GameModule>, target: &str, chips: u32| {
        table.command(&GameCommand::Place {
            target: target.into(),
            chips,
        })
    };
    // Every family but the straights filled to its maximum with 500.00 chips (the last one
    // clamped to the target's room), from the even chances down to the splits, until the
    // book is within 500.00 of 125,000.
    chip(&mut table, 50_000);
    let roster = roster::artifact();
    let mut active = 0;
    for target in roster.targets.iter().rev() {
        if target.family == "Straight" || active + target.limit > TABLE_LIMIT - 50_000 {
            continue;
        }
        let chips = u32::try_from((target.limit + 49_999) / 50_000).unwrap_or(u32::MAX);
        place(&mut table, &target.id, chips)
            .unwrap_or_else(|e| unreachable!("{}: {e:?}", target.id));
        active += target.limit;
    }
    assert_eq!(TABLE_LIMIT - active, 50_000, "{active}");
    // Four straights at 100.00 and one at 98.00: 2.00 of table room is left.
    chip(&mut table, 10_000);
    for n in 0..4 {
        place(&mut table, &format!("straight-{n}"), 1).unwrap_or_else(|e| unreachable!("{e:?}"));
    }
    for (value, chips) in [(2_500, 3), (500, 4), (100, 3)] {
        chip(&mut table, value);
        place(&mut table, "straight-4", chips).unwrap_or_else(|e| unreachable!("{e:?}"));
    }
    let quote = table
        .target_quote("straight-17")
        .unwrap_or_else(|e| unreachable!("quote: {e:?}"));
    assert_eq!(quote.room_rule, "table_limit");
    assert_eq!(quote.room, 200);
    chip(&mut table, 500);
    let refused = place(&mut table, "straight-17", 1)
        .err()
        .unwrap_or_else(|| unreachable!("5.00 past the table's 2.00 of room"));
    assert_eq!(refused.rule, "table_limit");
    assert_eq!(refused.live_limit, Some(TABLE_LIMIT));
}

/// A bet after the commit is refused until the Result frees the book: on the local ledger
/// the commit settles inside its own call, so the window is reached at the module seam.
#[test]
fn every_edit_is_refused_bets_closed_while_the_book_is_committed() {
    let mut table = GameRegistry::standard()
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("open: {e:?}"));
    table.open(OpenContext {
        spendable: 100_000,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });
    table
        .command(&GameCommand::Place {
            target: "red".into(),
            chips: 1,
        })
        .unwrap_or_else(|e| unreachable!("place: {e:?}"));
    table
        .commit()
        .unwrap_or_else(|e| unreachable!("commit: {e:?}"));
    for command in [
        GameCommand::SelectChip { value: 50 },
        GameCommand::Place {
            target: "straight-17".into(),
            chips: 1,
        },
        GameCommand::Remove {
            target: "red".into(),
        },
        GameCommand::Undo,
        GameCommand::Clear,
        GameCommand::Double,
        GameCommand::Rebet,
        GameCommand::PlaceFavourite {
            book: [("straight-17".to_owned(), 10)].into_iter().collect(),
        },
    ] {
        let refused = table
            .command(&command)
            .err()
            .unwrap_or_else(|| unreachable!("{command:?} while committed"));
        assert_eq!(refused.rule, "bets_closed", "{command:?}");
        assert_eq!(refused.reason, "Bets are closed until this spin ends");
    }
    let again = table.commit().err().map(|refusal| refusal.rule);
    assert_eq!(again.as_deref(), Some("bets_closed"));
    // A refused admission releases the book: bets reopen with it on the felt.
    table.release();
    assert!(table.command(&GameCommand::Clear).is_ok());
}

/// Undo never restores a book the balance no longer covers: after a withdrawal it is
/// refused `insufficient_balance` with the book, the journal and the undo history as they
/// were, and once the money is deposited back the same undo succeeds.
fn undo_after_withdrawal(agent: &mut Agent, shrink: &str) {
    agent.ok("select_chip", &json!({"value": 500}));
    agent.ok("place", &json!({"target": "odd", "chips": 2}));
    let arguments = if shrink == "remove" {
        json!({"target": "odd"})
    } else {
        json!({})
    };
    let shrunk = agent.ok(shrink, &arguments);
    let book = shrunk["state"]["book"].clone();
    let on_felt = shrunk["state"]["total_bet"].as_i64().unwrap_or_default();
    let available = journal_available(&agent.dir);
    let withdrawn = available - on_felt - 100;
    agent.ok("withdraw", &json!({"amount": withdrawn}));
    let lines = journal_lines(&agent.dir);
    let refused = agent.refused("undo", &json!({}), "insufficient_balance");
    assert_eq!(refused["state"]["book"], book, "the book stays as it was");
    assert_eq!(refused["state"]["total_bet"], on_felt);
    assert_eq!(refused["state"]["balance"], 100);
    assert_eq!(journal_lines(&agent.dir), lines);
    agent.ok("deposit", &json!({"amount": withdrawn}));
    let undone = agent.ok("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"odd": 1000}));
    agent.ok("clear", &json!({}));
}

#[test]
fn undo_is_refused_when_a_withdrawal_left_too_little_for_the_restored_book() {
    let (mut agent, server) = Agent::connect("xlr-undo-withdraw");
    agent.ok("open_table", &json!({"game": GAME}));
    undo_after_withdrawal(&mut agent, "clear");
    undo_after_withdrawal(&mut agent, "remove");
    drop(server);
}

/// Favourites (XLR-18; spec "Statistics and favourites", stories 70–71, grill Q172–Q173): a
/// saved book is described by its fewest chips and the numbers it covers in felt order, places
/// as one edit that one undo takes back, and is refused whole, writing nothing, when any of it
/// cannot be placed. A favourite saved at American Roulette is another game's book here.
#[test]
fn a_favourite_places_as_one_undoable_edit_and_a_foreign_one_is_refused_whole() {
    let (mut agent, server) = Agent::connect("xlr-favourites");
    agent.ok("open_table", &json!({"game": GAME}));
    agent.ok("select_chip", &json!({"value": 50}));
    agent.ok("place", &json!({"target": "straight-17", "chips": 7}));
    agent.ok("select_chip", &json!({"value": 10}));
    agent.ok("place", &json!({"target": "corner-17"}));
    agent.ok("place", &json!({"target": "first-four"}));
    let saved = agent.ok("save_favourite", &json!({"name": "Seventeen corner"}));
    let favourite = &saved["ok"]["favourite"];
    assert_eq!(favourite["game"], GAME);
    // 3.50 is 1.00 × 3 and 0.50 (largest first); the corner and the first four one 0.10 each.
    assert_eq!(favourite["chips"], 6, "{favourite}");
    assert_eq!(
        favourite["numbers"],
        json!(["0", "1", "2", "3", "17", "18", "20", "21"]),
        "covered numbers in felt order"
    );
    assert_eq!(favourite["amount"], 370);
    let id = favourite["id"].as_str().unwrap_or_default().to_owned();

    // One edit onto a book already on the felt, and one undo takes it back.
    agent.ok("clear", &json!({}));
    agent.ok("place", &json!({"target": "red"}));
    let journal = journal_lines(&agent.dir);
    let placed = agent.ok("place_favourite", &json!({"id": id}));
    assert_eq!(kinds(&placed), ["book_changed"]);
    assert_eq!(placed["events"][0]["command"], "place_favourite");
    assert_eq!(
        placed["state"]["book"],
        json!({"corner-17": 10, "first-four": 10, "red": 10, "straight-17": 350})
    );
    assert_eq!(placed["state"]["total_bet"], 380);
    assert_eq!(journal_lines(&agent.dir), journal, "placing writes nothing");
    let undone = agent.ok("undo", &json!({}));
    assert_eq!(undone["state"]["book"], json!({"red": 10}));

    // All or nothing: 97.00 on 17 leaves no room for the favourite's 3.50 there, so neither
    // the corner nor the first four is placed either.
    agent.ok("select_chip", &json!({"value": 100}));
    agent.ok("place", &json!({"target": "straight-17", "chips": 97}));
    let before = book_and_money(&agent.ok("state", &json!({}))["state"]);
    let refused = agent.refused("place_favourite", &json!({"id": id}), "target_limit");
    assert_eq!(
        book_and_money(&refused["state"]),
        before,
        "a refused favourite places nothing"
    );

    // A favourite saved at American Roulette, whose split 0/00 this wheel has not got.
    agent.ok("open_table", &json!({"game": "american-roulette"}));
    agent.ok("select_chip", &json!({"value": 10}));
    agent.ok("place", &json!({"target": "split-0-00"}));
    agent.ok("place", &json!({"target": "straight-17"}));
    let foreign = agent.ok("save_favourite", &json!({"name": "Zeros"}));
    let foreign_id = foreign["ok"]["favourite"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    agent.ok("open_table", &json!({"game": GAME}));
    let before = book_and_money(&agent.ok("state", &json!({}))["state"]);
    let journal = journal_lines(&agent.dir);
    // The shared server refuses another game's favourite before the module is asked
    // (`other_game`); the module's own whole refusal of a foreign ID is `unknown_target`
    // (the next test).
    let refused = agent.refused("place_favourite", &json!({"id": foreign_id}), "other_game");
    assert_eq!(
        book_and_money(&refused["state"]),
        before,
        "nothing of a foreign favourite is placed"
    );
    assert_eq!(journal_lines(&agent.dir), journal);
    drop(server);
}

/// What a refusal must leave as it was: the book, its total and the balance.
fn book_and_money(state: &Value) -> Value {
    json!([state["book"], state["total_bet"], state["balance"]])
}

/// At the module seam a favourite's book naming a target this wheel has not got is refused
/// `unknown_target` as a whole: the targets it does share are not placed either.
#[test]
fn a_favourite_with_a_foreign_target_is_refused_unknown_target_whole() {
    let mut table = GameRegistry::standard()
        .open(GAME)
        .unwrap_or_else(|e| unreachable!("open: {e:?}"));
    table.open(OpenContext {
        spendable: 100_000,
        backend: "local".into(),
        unit: unit(),
        seat: None,
    });
    let book = [("corner-17", 10), ("split-0-00", 10), ("straight-17", 10)]
        .into_iter()
        .map(|(id, stake)| (id.to_owned(), stake))
        .collect();
    let refused = table
        .command(&GameCommand::PlaceFavourite { book })
        .err()
        .unwrap_or_else(|| unreachable!("a foreign favourite was placed"));
    assert_eq!(refused.rule, "unknown_target");
    // Nothing went on the felt: there is no book to spin and no edit to undo.
    assert_eq!(
        table.commit().err().map(|refusal| refusal.rule).as_deref(),
        Some("empty_book")
    );
    assert_eq!(
        table
            .command(&GameCommand::Undo)
            .err()
            .map(|refusal| refusal.rule)
            .as_deref(),
        Some("nothing_to_undo")
    );
}

/// A struck hit's receipt (XLR-18; story 72): one 0.10 chip on every straight is spun on the
/// development seed until the pocket is struck. The straight on the pocket returns its stake
/// times the strike the outcome names, every other straight returns nothing, and the
/// per-target returns sum to the settlement. `branches.json`'s struck-hit spin plays red, which
/// carries no straight, so the receipt's strike line needs a book of straights instead.
#[test]
fn a_struck_hit_receipt_returns_the_strike_and_sums_to_the_settlement() {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        protocol::Rate,
        server::{Command, Identity, TableServer},
    };
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let mut run = |command: Command| server.execute("test", command).to_json();
    run(Command::OpenTable { game: GAME.into() });
    run(Command::SetRate { rate: Rate::Normal });
    run(Command::SelectChip { value: 10 });
    for number in 0..=36 {
        run(Command::Place {
            target: format!("straight-{number}"),
            chips: 1,
        });
    }
    let mut spins = 0;
    let (determined, settled) = loop {
        spins += 1;
        assert!(spins <= 60, "no struck hit in 60 spins");
        if spins > 1 {
            run(Command::Rebet);
        }
        let reply = run(Command::Commit { quote_id: None });
        let event = |kind: &str| {
            reply["events"]
                .as_array()
                .and_then(|events| events.iter().find(|e| e["kind"] == kind))
                .cloned()
                .unwrap_or_else(|| unreachable!("no {kind} in {reply}"))
        };
        let determined = event("outcome_determined");
        if !determined["outcome"]["hit"].is_null() {
            break (determined, event("settled"));
        }
    };
    let outcome = &determined["outcome"];
    let pocket = outcome["pocket"].as_str().unwrap_or_default();
    let value = outcome["hit"]["value"].as_i64().unwrap_or_default();
    let struck = outcome["struck"]
        .as_array()
        .and_then(|struck| struck.iter().find(|s| s["pocket"] == pocket))
        .unwrap_or_else(|| unreachable!("the hit is struck: {outcome}"));
    assert_eq!(struck["value"].as_i64(), Some(value));
    assert!(value >= 50, "a strike is at least 50×: {outcome}");
    let returns = determined["returns"]
        .as_object()
        .unwrap_or_else(|| unreachable!("returns: {determined}"));
    assert_eq!(returns.len(), 37);
    assert_eq!(returns[&format!("straight-{pocket}")], json!(10 * value));
    for (target, returned) in returns {
        if *target != format!("straight-{pocket}") {
            assert_eq!(*returned, json!(0), "{target}");
        }
    }
    let sum: i64 = returns.values().filter_map(Value::as_i64).sum();
    assert_eq!(sum, settled["gross"].as_i64().unwrap_or(-1));
}
