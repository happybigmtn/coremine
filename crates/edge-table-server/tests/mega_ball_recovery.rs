//! Ball draw after a failure that follows acceptance (seam S2 follow-up, Codex review
//! codex-87151575 finding 2). The economy can accept a purchase, debit its stake and freeze
//! its draw, and then fail to settle it (`Wallet::play_recoverable` returns an error after
//! `resume_draw` fails). The table must not reopen those cards as if nothing happened: it
//! publishes the acceptance, holds the frozen draw, refuses any new commit `round_unsettled`
//! while the economy cannot settle it, and settles that same draw once it can. The journal
//! shows one stake for the purchase.
//!
//! The fault is the economy's own armed clock (`tests/economy_native_mega_recovery.rs`):
//! once armed and once the journal holds the purchase's acceptance, economic time falls back
//! three days, so the settlement that follows acceptance fails in the same call.
mod support;

use craps_terminal::economy::{
    clock::{Clock, ScriptedClock, UnixTime},
    journal::events::{EconomicEvent, Envelope},
    owner::Economy,
    quote::{policy::PolicyVersion, types::GameId},
    run_draw::NativeRound,
    units::{AtomicPerChip, Cents},
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

const NOW: i64 = 1_792_000_000;
const GAME: &str = "mega-ball";
/// The journeys' opt-in development house donation (CR-MB1), so A1 admits one card.
const DONATION: i64 = 1_000_000_000;

/// Economic time that falls back three days once armed and once the durable journal at
/// `path` holds a Mega Ball acceptance: the settlement after acceptance fails.
#[derive(Clone)]
struct AfterAccepted {
    path: PathBuf,
    armed: Arc<AtomicBool>,
}

impl Clock for AfterAccepted {
    fn now(&self) -> UnixTime {
        let accepted = self.armed.load(Ordering::SeqCst)
            && std::fs::read_to_string(&self.path)
                .unwrap_or_default()
                .lines()
                .skip(1)
                .filter_map(|line| serde_json::from_str::<Envelope>(line).ok())
                .any(|row| {
                    matches!(row.event, EconomicEvent::Accepted(accepted)
                        if accepted.table == GameId::MegaBall)
                });
        if accepted {
            UnixTime(NOW - 3 * 86_400)
        } else {
            UnixTime(NOW)
        }
    }
}

fn journal_path(name: &str) -> PathBuf {
    let folder = std::env::var_os("EDGE_SEAT_RECOVERY_EVIDENCE")
        .map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from);
    std::fs::create_dir_all(&folder).unwrap_or_else(|e| unreachable!("evidence dir: {e}"));
    let dir = folder.join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("journal dir: {e}"));
    dir.join("journal.jsonl")
}

struct Table {
    server: TableServer,
    /// The durable economy log's folder (`journal.jsonl`).
    dir: PathBuf,
    journal: edge_table_server::backend::local::JournalHandle,
    armed: Arc<AtomicBool>,
}

fn table(name: &str) -> Table {
    let armed = Arc::new(AtomicBool::new(false));
    let clock = AfterAccepted {
        path: journal_path(name),
        armed: Arc::clone(&armed),
    };
    let economy = Economy::open_under(
        &clock.path,
        PolicyVersion::COREMINE,
        AtomicPerChip::CENTS,
        clock.clone(),
    )
    .unwrap_or_else(|e| unreachable!("durable economy: {e}"));
    let ledger = LocalLedger::on_economy(economy, [5; 32])
        .with_house_donation(Cents(DONATION))
        .unwrap_or_else(|e| unreachable!("donation: {e}"));
    let journal = ledger.journal_handle();
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(ScriptedClock::at(UnixTime(NOW))),
    );
    Table {
        dir: clock.path.parent().map(PathBuf::from).unwrap_or_default(),
        server,
        journal,
        armed,
    }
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

fn economy_kinds(table: &Table, since: usize) -> Vec<String> {
    table
        .journal
        .envelopes_since(since)
        .iter()
        .map(|row| row.event.kind().to_owned())
        .collect()
}

fn buy_one_card(server: &mut TableServer) {
    let chip = run(server, Command::SelectChip { value: 1 });
    assert!(chip["ok"].is_object(), "{chip}");
    let bought = run(
        server,
        Command::Place {
            target: "cards".into(),
            chips: 1,
        },
    );
    assert!(bought["ok"].is_object(), "{bought}");
}

fn served(server: &TableServer) -> Value {
    serde_json::to_value::<&Snapshot>(server.snapshot())
        .unwrap_or_else(|e| unreachable!("snapshot: {e}"))
}

/// The snapshot folded from the whole public stream equals the served one.
fn assert_folds(server: &mut TableServer) {
    let reply = run(server, Command::Events { since: Some(0) });
    let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
        .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"));
    assert!(!events.is_empty(), "{reply}");
    assert_eq!(
        serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
        served(server)
    );
}

/// The outcome revealed in `events` is the draw the `accepted` row froze.
fn assert_reveals_frozen_draw(accepted: &Envelope, events: &[Value]) {
    let EconomicEvent::Accepted(frozen) = &accepted.event else {
        unreachable!("the first row is the acceptance")
    };
    let plan = frozen
        .draw_plan
        .as_ref()
        .unwrap_or_else(|| unreachable!("durable native chance"));
    let resolved = plan
        .resolve(plan.request())
        .unwrap_or_else(|e| unreachable!("resolve: {e}"));
    let NativeRound::Mega(original) = resolved.round() else {
        unreachable!("a card purchase freezes a ball draw")
    };
    let outcome = events
        .iter()
        .find(|event| event["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("an outcome"));
    assert_eq!(outcome["outcome"]["balls"], json!(original.balls));
}

#[test]
fn a_draw_that_fails_after_acceptance_is_held_and_settled_once_the_economy_catches_up() {
    let mut table = table("after-acceptance");
    let opened = run(&mut table.server, Command::OpenTable { game: GAME.into() });
    assert!(opened["ok"].is_object(), "{opened}");
    let start = table.server.snapshot().balance;
    buy_one_card(&mut table.server);
    let cards = served(&table.server)["game"]["cards"].clone();
    assert_eq!(cards.as_array().map(Vec::len), Some(1), "{cards}");

    // Accepted and debited, then the settlement fails inside the same economy call.
    let before = table.journal.envelopes().len();
    table.armed.store(true, Ordering::SeqCst);
    let committed = run(&mut table.server, Command::Commit { quote_id: None });
    assert!(committed["ok"].is_object(), "{committed}");
    assert_eq!(kinds(&committed), ["committed", "accepted"], "{committed}");
    assert_eq!(economy_kinds(&table, before), ["accepted"]);
    let intent = committed["ok"]["intent"].clone();
    let accepted = &committed["events"][1];
    assert_eq!(accepted["stake"], 1);
    let snapshot = served(&table.server);
    assert_eq!(snapshot["phase"], "committed", "the book is not reopened");
    assert_eq!(snapshot["intent"], intent);
    assert_eq!(snapshot["game"]["cards"], cards, "the frozen cards stay");
    assert_folds(&mut table.server);

    // While the economy still cannot settle it: no new book, no new stake.
    let held = table.journal.envelopes().len();
    let blocked = run(&mut table.server, Command::Commit { quote_id: None });
    assert_eq!(blocked["refused"]["rule"], "round_unsettled", "{blocked}");
    assert_eq!(table.journal.envelopes().len(), held, "nothing journaled");
    let more = run(
        &mut table.server,
        Command::Place {
            target: "cards".into(),
            chips: 1,
        },
    );
    assert!(
        more["refused"].is_object(),
        "no purchase while held: {more}"
    );
    assert_eq!(served(&table.server)["phase"], "committed");
    assert_folds(&mut table.server);

    // Once it can, the commit settles that same frozen draw instead of a new one.
    table.armed.store(false, Ordering::SeqCst);
    let caught = run(&mut table.server, Command::Commit { quote_id: None });
    assert!(caught["ok"].is_object(), "{caught}");
    assert_eq!(caught["ok"]["intent"], intent);
    let caught_kinds = kinds(&caught);
    assert_eq!(
        caught_kinds
            .iter()
            .filter(|kind| *kind != "game_state")
            .collect::<Vec<_>>(),
        ["outcome_determined", "settled", "credited"],
        "{caught}"
    );
    let events = caught["events"].as_array().cloned().unwrap_or_default();
    assert!(events
        .iter()
        .all(|event| event.get("intent").is_none_or(|i| *i == intent)));
    let economy = table.journal.envelopes();
    let rows = &economy[before..];
    assert_eq!(
        rows.iter().map(|row| row.event.kind()).collect::<Vec<_>>(),
        ["accepted", "settled", "finalized"],
        "one stake for one purchase"
    );

    // The outcome revealed is the draw frozen at acceptance.
    assert_reveals_frozen_draw(&rows[0], &events);
    let settled = events
        .iter()
        .find(|event| event["kind"] == "settled")
        .unwrap_or_else(|| unreachable!("a settlement"));
    let gross = settled["gross"].as_i64().unwrap_or(-1);
    assert_eq!(settled["net"], gross - 1);

    let after = served(&table.server);
    assert_eq!(after["phase"], "open");
    assert_eq!(after["balance"], start - 1 + gross);
    assert_eq!(
        table.server.snapshot().balance,
        support::journal_available(table.dir.as_path()),
        "the balance equals the economy journal's"
    );
    assert_folds(&mut table.server);

    // The table is open again: a new purchase is a new book.
    buy_one_card(&mut table.server);
    let next = table.journal.envelopes().len();
    let played = run(&mut table.server, Command::Commit { quote_id: None });
    assert!(played["ok"].is_object(), "{played}");
    assert_ne!(played["ok"]["intent"], intent);
    assert_eq!(
        economy_kinds(&table, next),
        ["accepted", "settled", "finalized"]
    );
}

/// MB-51 (Codex review codex-088f562e finding 2): a browser player holds no recovery
/// control, and its shell refuses to commit while the round is committed. The session's
/// own next read (`events`, as the shell polls, or `state`, as it loads) tries the held
/// round's catch-up: nothing is journaled while the economy still cannot settle it, and
/// once it can, that read's reply carries the settlement and the table reopens.
#[test]
fn the_sessions_next_read_settles_a_held_round_once_the_economy_can() {
    let mut table = table("read-recovers");
    let opened = run(&mut table.server, Command::OpenTable { game: GAME.into() });
    assert!(opened["ok"].is_object(), "{opened}");
    let start = table.server.snapshot().balance;
    buy_one_card(&mut table.server);
    let before = table.journal.envelopes().len();
    table.armed.store(true, Ordering::SeqCst);
    let committed = run(&mut table.server, Command::Commit { quote_id: None });
    assert_eq!(kinds(&committed), ["committed", "accepted"], "{committed}");
    let intent = committed["ok"]["intent"].clone();

    // Reads while the economy still cannot settle it: no write anywhere, still held.
    let held = (
        table.journal.envelopes().len(),
        table.server.transcript().len(),
    );
    for command in [Command::Events { since: None }, Command::State] {
        let read = run(&mut table.server, command);
        assert!(read["ok"].is_object(), "a read is answered: {read}");
        assert_eq!(kinds(&read), Vec::<String>::new(), "{read}");
        assert_eq!(read["state"]["phase"], "committed");
    }
    assert_eq!(table.journal.envelopes().len(), held.0, "no economy row");
    assert_eq!(
        table.server.transcript().len(),
        held.1 + 2,
        "only the two reads are recorded"
    );

    // The fault clears: the browser's next poll receives the held round's settlement.
    table.armed.store(false, Ordering::SeqCst);
    let polled = run(&mut table.server, Command::Events { since: None });
    assert!(polled["ok"].is_object(), "{polled}");
    assert_eq!(
        kinds(&polled)
            .iter()
            .filter(|kind| *kind != "game_state")
            .collect::<Vec<_>>(),
        ["outcome_determined", "settled", "credited"],
        "{polled}"
    );
    let events = polled["events"].as_array().cloned().unwrap_or_default();
    assert!(events
        .iter()
        .all(|event| event.get("intent").is_none_or(|i| *i == intent)));
    let rows = table.journal.envelopes()[before..].to_vec();
    assert_eq!(
        rows.iter().map(|row| row.event.kind()).collect::<Vec<_>>(),
        ["accepted", "settled", "finalized"],
        "one stake and one settlement"
    );
    assert_reveals_frozen_draw(&rows[0], &events);
    let gross = events
        .iter()
        .find(|event| event["kind"] == "settled")
        .and_then(|event| event["gross"].as_i64())
        .unwrap_or_else(|| unreachable!("a settlement: {polled}"));
    assert_eq!(polled["state"]["phase"], "open", "the table reopens");
    assert_eq!(polled["state"]["balance"], start - 1 + gross);
    assert_eq!(
        table.server.snapshot().balance,
        support::journal_available(table.dir.as_path())
    );
    assert_folds(&mut table.server);

    // A later read settles nothing more.
    let journaled = table.journal.envelopes().len();
    let again = run(&mut table.server, Command::State);
    assert_eq!(kinds(&again), Vec::<String>::new(), "{again}");
    assert_eq!(table.journal.envelopes().len(), journaled);
}

/// MB-74 (Codex review codex-a2f79954 finding 2): browser A has read the held Commit and
/// Accepted. Another transport of the same writer recovers the round, then buys and commits
/// round B before A's next poll. The recovery is a round of its own on a page: A's next page
/// is the recovery whole (Outcome, Settled, Credited and what the recovery emitted with them)
/// and B's purchase and round open the page after it.
#[test]
fn a_recovery_another_transport_made_is_a_page_of_its_own_and_b_starts_the_next() {
    let mut table = table("two-transports");
    run(&mut table.server, Command::OpenTable { game: GAME.into() });
    buy_one_card(&mut table.server);
    table.armed.store(true, Ordering::SeqCst);
    let held = table
        .server
        .execute("a", Command::Commit { quote_id: None })
        .to_json();
    assert_eq!(kinds(&held), ["committed", "accepted"], "{held}");
    let intent_a = held["ok"]["intent"].clone();

    // The other transport recovers (its read settles the held round), then plays round B.
    table.armed.store(false, Ordering::SeqCst);
    let recovered = table.server.execute("b", Command::State).to_json();
    assert_eq!(recovered["state"]["phase"], "open", "{recovered}");
    buy_one_card(&mut table.server);
    let played = table
        .server
        .execute("b", Command::Commit { quote_id: None })
        .to_json();
    assert!(played["ok"].is_object(), "{played}");
    let intent_b = played["ok"]["intent"].clone();
    assert_ne!(intent_a, intent_b);

    let first = table
        .server
        .execute("a", Command::Events { since: None })
        .to_json();
    let first_kinds = kinds(&first);
    assert_eq!(
        first_kinds
            .iter()
            .filter(|k| *k != "game_state")
            .collect::<Vec<_>>(),
        ["outcome_determined", "settled", "credited"],
        "A's page is the recovery whole: {first}"
    );
    let events = first["events"].as_array().cloned().unwrap_or_default();
    assert!(
        events
            .iter()
            .all(|e| e.get("intent").is_none_or(|i| *i == intent_a)),
        "no event of B on A's page: {first}"
    );
    assert!(
        first["page_state"].is_object(),
        "the page ends short of the head and carries its own state: {first}"
    );

    let second = table
        .server
        .execute("a", Command::Events { since: None })
        .to_json();
    let second_kinds = kinds(&second);
    assert!(second_kinds.contains(&"committed".to_owned()), "{second}");
    assert!(second_kinds.contains(&"credited".to_owned()), "{second}");
    let events = second["events"].as_array().cloned().unwrap_or_default();
    assert!(
        events
            .iter()
            .all(|e| e.get("intent").is_none_or(|i| *i == intent_b)),
        "B's page holds only B's round: {second}"
    );
    assert_folds(&mut table.server);
}

/// The browser's recovery (a read) and MCP's (a commit) write the same canonical journal:
/// the catch-up is recorded as the session's recovery commit, whichever command found it.
/// Each economy draws its own chance, so the journals are compared by their commands, their
/// outcomes and the kinds of event each wrote.
#[test]
fn recovery_by_a_read_journals_as_recovery_by_a_commit() {
    let recovered = |name: &str, by: Command| {
        let mut table = table(name);
        run(&mut table.server, Command::OpenTable { game: GAME.into() });
        buy_one_card(&mut table.server);
        table.armed.store(true, Ordering::SeqCst);
        run(&mut table.server, Command::Commit { quote_id: None });
        table.armed.store(false, Ordering::SeqCst);
        let reply = run(&mut table.server, by);
        assert_eq!(reply["state"]["phase"], "open", "{reply}");
        edge_table_server::transcript::canonical_journal(table.server.transcript())
            .iter()
            .map(|entry| {
                let kinds: Vec<Value> = entry["events"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|event| event["kind"].clone())
                    .collect();
                json!([entry["command"], entry["ok"], entry["refused"], kinds])
            })
            .collect::<Vec<_>>()
    };
    let by_commit = recovered("journal-commit", Command::Commit { quote_id: None });
    let by_read = recovered("journal-read", Command::Events { since: None });
    assert_eq!(by_read, by_commit);
    assert_eq!(
        by_read.last().map(|entry| entry[0].clone()),
        Some(json!({"commit": {"quote_id": null}})),
        "the recovery is the last journaled command"
    );
}

/// The node in front of a recovery table: one writer whose budget allows `books` books an
/// EDGE hour, served over MCP in process (the transport gate a direct `TableServer` call
/// bypasses). Codex review codex-978cfbb4 finding 1; MB-39.
mod through_the_node {
    use super::{journal_path, AfterAccepted, DONATION, GAME, NOW};
    use craps_terminal::economy::{
        clock::{ScriptedClock, UnixTime},
        owner::Economy,
        quote::policy::PolicyVersion,
        units::{AtomicPerChip, Cents},
    };
    use edge_table_server::{
        backend::{
            local::{JournalHandle, LocalLedger},
            LedgerBackend,
        },
        game::GameRegistry,
        http,
        identity::{Budgets, Label, Registry, Request, Role},
        node::Node,
    };
    use serde_json::{json, Value};
    use std::{
        collections::BTreeMap,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::{Duration, Instant},
    };

    struct Served {
        node: Node,
        token: String,
        session: String,
        next: u64,
        now: Instant,
    }

    impl Served {
        fn post(&mut self, body: &Value) -> edge_table_server::mcp::Response {
            let mut headers =
                BTreeMap::from([("authorization".to_owned(), format!("Bearer {}", self.token))]);
            if !self.session.is_empty() {
                headers.insert("mcp-session-id".into(), self.session.clone());
            }
            let request = http::Message {
                first: "POST".into(),
                second: "/mcp".into(),
                headers,
                body: body.to_string().into_bytes(),
            };
            // Commands well inside the rate: the budget is the only gate in play.
            self.now += Duration::from_millis(100);
            self.node.mcp(&request, self.now)
        }

        fn call(&mut self, tool: &str, arguments: &Value) -> Value {
            self.next += 1;
            let body = json!({"jsonrpc": "2.0", "id": self.next, "method": "tools/call",
                "params": {"name": tool, "arguments": arguments}});
            let response = self.post(&body);
            assert_eq!(response.status, 200, "{tool}");
            let reply = response.body.unwrap_or_default();
            reply["result"]["structuredContent"].clone()
        }
    }

    /// The economy's journal and the fault's switch, beside the node that serves them.
    struct Economics {
        journal: JournalHandle,
        armed: Arc<AtomicBool>,
    }

    fn economy_kinds(table: &Economics, since: usize) -> Vec<String> {
        table
            .journal
            .envelopes_since(since)
            .iter()
            .map(|row| row.event.kind().to_owned())
            .collect()
    }

    fn served(name: &str, books: u64) -> (Served, Economics) {
        let armed = Arc::new(AtomicBool::new(false));
        let clock = AfterAccepted {
            path: journal_path(name),
            armed: Arc::clone(&armed),
        };
        let dir = clock
            .path
            .parent()
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let economy = Economy::open_under(
            &clock.path,
            PolicyVersion::COREMINE,
            AtomicPerChip::CENTS,
            clock.clone(),
        )
        .unwrap_or_else(|e| unreachable!("durable economy: {e}"));
        let mut root = LocalLedger::on_economy(economy, [5; 32])
            .with_house_donation(Cents(DONATION))
            .unwrap_or_else(|e| unreachable!("donation: {e}"));
        let journal = root.journal_handle();
        let state = dir.join("state");
        std::fs::create_dir_all(&state).unwrap_or_else(|e| unreachable!("state: {e}"));
        let (_, token) = Registry::issue(
            &state,
            Request {
                name: "player".into(),
                label: Label::Agent,
                role: Role::Writer,
                budgets: Budgets {
                    books_per_edge_hour: books,
                    ..Budgets::default()
                },
            },
            NOW,
        )
        .unwrap_or_else(|e| unreachable!("identity: {e}"));
        let registry = Registry::open(&state).unwrap_or_else(|e| unreachable!("registry: {e}"));
        let seats = Box::new(move |identity| {
            root.seat_for(identity)
                .map(|ledger| Box::new(ledger) as Box<dyn LedgerBackend>)
        });
        let node = Node::new(
            registry,
            seats,
            GameRegistry::standard,
            ScriptedClock::at(UnixTime(NOW)),
            "local",
            None,
            None,
        );
        let mut served = Served {
            node,
            token,
            session: String::new(),
            next: 1,
            now: Instant::now(),
        };
        let init = served
            .post(&serde_json::from_str::<Value>(super::support::reach::INIT).unwrap_or_default());
        assert_eq!(init.status, 200);
        served.session = init
            .session
            .unwrap_or_else(|| unreachable!("an MCP session"));
        (served, Economics { journal, armed })
    }

    #[test]
    fn a_held_round_settles_over_mcp_when_its_acceptance_used_the_last_book_of_the_hour() {
        let (mut mcp, table) = served("node-budget", 1);
        let opened = mcp.call("open_table", &json!({"game": GAME}));
        assert!(opened["ok"].is_object(), "{opened}");
        mcp.call("select_chip", &json!({"value": 1}));
        let bought = mcp.call("place", &json!({"target": "cards", "chips": 1}));
        assert!(bought["ok"].is_object(), "{bought}");
        let start = bought["state"]["balance"].as_i64().unwrap_or_default() + 1;

        // The one book of the hour is accepted, then its settlement fails.
        let before = table.journal.envelopes().len();
        table.armed.store(true, Ordering::SeqCst);
        let committed = mcp.call("commit", &json!({}));
        assert!(committed["ok"].is_object(), "{committed}");
        let intent = committed["ok"]["intent"].clone();
        assert_eq!(economy_kinds(&table, before), ["accepted"]);
        assert_eq!(committed["state"]["phase"], "committed");

        // Once the economy can settle it, resuming the held round is no new book: the
        // budget does not refuse it, and the same intent settles.
        table.armed.store(false, Ordering::SeqCst);
        let caught = mcp.call("commit", &json!({}));
        assert!(
            caught.get("budget").is_none(),
            "recovery is not a book: {}",
            caught["budget"]
        );
        assert!(caught["ok"].is_object(), "{caught}");
        assert_eq!(caught["ok"]["intent"], intent);
        let rows: Vec<String> = economy_kinds(&table, before);
        assert_eq!(
            rows,
            ["accepted", "settled", "finalized"],
            "one stake and its settlement"
        );
        let gross = caught["events"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["kind"] == "settled")
            .and_then(|event| event["gross"].as_i64())
            .unwrap_or_else(|| unreachable!("a settlement: {caught}"));
        assert_eq!(caught["state"]["phase"], "open");
        assert_eq!(caught["state"]["balance"], start - 1 + gross);

        // A genuinely new book is still refused by the budget, and journals nothing.
        mcp.call("place", &json!({"target": "cards", "chips": 1}));
        let journaled = table.journal.envelopes().len();
        let refused = mcp.call("commit", &json!({}));
        assert_eq!(
            refused["budget"]["rule"], "books_per_edge_hour",
            "{refused}"
        );
        assert_eq!(
            (
                refused["budget"]["used"].as_u64(),
                refused["budget"]["remaining"].as_u64()
            ),
            (Some(1), Some(0))
        );
        assert_eq!(table.journal.envelopes().len(), journaled);
    }

    /// MB-51: through the node, as the browser reaches it, the writer's next `events` read
    /// settles the held round: no commit, no budget, one stake and one settlement.
    #[test]
    fn a_held_round_settles_on_the_writers_next_events_read_through_the_node() {
        let (mut mcp, table) = served("node-read", 1);
        mcp.call("open_table", &json!({"game": GAME}));
        mcp.call("select_chip", &json!({"value": 1}));
        mcp.call("place", &json!({"target": "cards", "chips": 1}));
        let before = table.journal.envelopes().len();
        table.armed.store(true, Ordering::SeqCst);
        let committed = mcp.call("commit", &json!({}));
        assert_eq!(committed["state"]["phase"], "committed", "{committed}");
        let still = mcp.call("events", &json!({}));
        assert_eq!(still["state"]["phase"], "committed", "{still}");
        assert_eq!(economy_kinds(&table, before), ["accepted"]);

        table.armed.store(false, Ordering::SeqCst);
        let read = mcp.call("events", &json!({}));
        assert!(read.get("budget").is_none(), "{read}");
        let kinds: Vec<&str> = read["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|event| event["kind"].as_str())
            .filter(|kind| *kind != "game_state")
            .collect();
        assert_eq!(
            kinds,
            ["outcome_determined", "settled", "credited"],
            "{read}"
        );
        assert_eq!(read["state"]["phase"], "open");
        assert_eq!(
            economy_kinds(&table, before),
            ["accepted", "settled", "finalized"]
        );
    }
}
