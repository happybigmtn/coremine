//! Stormglass Roulette's walking skeleton (XLR-01): an MCP client drives the Table Server's
//! real binary through the stdio proxy on the local ledger. It lists the tables, opens
//! Stormglass Roulette, selects a chip, places a straight up and Red, spins and reads the
//! spin's events; the assertions are on the public stream, the served snapshot and the
//! economy's own journal. Set `XLR_EVIDENCE_DIR` to save the MCP exchange and the
//! server's transcript there.
mod support;

use craps_terminal::xxxtreme_lightning_roulette::rules::MODEL_ID;
use edge_table_server::protocol::{PublicEvent, Snapshot};
use serde_json::{json, Value};
use support::{journal_available, serve, state_dir, Client};

const GAME: &str = "xxxtreme-lightning-roulette";
const ROUND: &str = "single-zero roulette; numbers are struck for up to 2,000× before every spin";

/// An MCP client that keeps every call and reply, for the evidence transcript.
struct Recorded {
    client: Client,
    log: Vec<Value>,
}

impl Recorded {
    fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let reply = self.client.call(tool, arguments);
        self.log
            .push(json!({"tool": tool, "arguments": arguments, "reply": reply}));
        reply
    }

    /// The snapshot rebuilt by folding the whole event stream equals the served one.
    fn assert_folds_to_served(&mut self, served: &Value) {
        let reply = self.client.call("events", &json!({"since": 0}));
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events decode: {e}: {reply}"));
        assert_eq!(
            serde_json::to_value(Snapshot::fold(&events)).unwrap_or_default(),
            *served,
            "fold of {} events differs from the served snapshot",
            events.len()
        );
    }
}

fn kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .unwrap_or_else(|| unreachable!("events: {events}"))
        .iter()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The fields that name an outcome: none may appear before `outcome_determined`.
const OUTCOME_KEYS: [&str; 7] = [
    "outcome",
    "pocket",
    "strikes",
    "forks",
    "restrikes",
    "struck",
    "hit",
];

/// Whether `value` names an outcome. The opened table's description is skipped: its cadence
/// names the strike branches' Result rows, which are the same for every spin.
fn has_outcome_key(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, value)| {
            OUTCOME_KEYS.contains(&key.as_str()) || (key != "table" && has_outcome_key(value))
        }),
        Value::Array(items) => items.iter().any(has_outcome_key),
        _ => false,
    }
}

/// Identifier fields (the economy's ledger name, the roster's file name): not displayed text.
const IDENTIFIERS: [&str; 2] = ["game", "artifact"];

/// The reference's marks never appear in a served string other than an identifier.
fn assert_no_marks(value: &Value, path: &str) {
    match value {
        // A research file's path is a citation, not displayed text.
        Value::String(text)
            if std::path::Path::new(text)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json")) => {}
        Value::String(text) => {
            let lower = text.to_lowercase();
            for mark in ["lightning", "xxxtreme", "evolution"] {
                assert!(!lower.contains(mark), "{mark:?} in {path}: {text:?}");
            }
        }
        Value::Object(map) => {
            for (key, value) in map {
                if !IDENTIFIERS.contains(&key.as_str()) {
                    assert_no_marks(value, &format!("{path}.{key}"));
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                assert_no_marks(item, &format!("{path}[{index}]"));
            }
        }
        _ => {}
    }
}

fn save_evidence(dir: &std::path::Path, log: &[Value]) {
    let Some(out) = std::env::var_os("XLR_EVIDENCE_DIR") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap_or_else(|e| unreachable!("evidence dir: {e}"));
    let lines: String = log.iter().map(|entry| entry.to_string() + "\n").collect();
    std::fs::write(out.join("mcp-exchange.jsonl"), lines)
        .unwrap_or_else(|e| unreachable!("write: {e}"));
    std::fs::copy(dir.join("transcript.jsonl"), out.join("transcript.jsonl"))
        .unwrap_or_else(|e| unreachable!("copy transcript: {e}"));
}

/// The lobby lists the table second, open, with its round line.
fn assert_listed(tables: &Value) {
    let listing = &tables["ok"]["tables"][1];
    assert_eq!(listing["game"], GAME, "{tables}");
    assert_eq!(listing["name"], "Stormglass Roulette");
    assert_eq!(listing["round"], ROUND);
    assert_eq!(listing["available"], true);
    assert!(listing["reason"].is_null(), "{listing}");
    assert_eq!(listing["projection"]["available"], true);
    // No Runs until this module reads a Run round's outcome (XLR-21; Codex 0768b8ce B1): the
    // listing says why, and `xxxtreme_lightning_roulette_runs.rs` proves nothing is offered or drawn.
    assert_eq!(listing["runs"]["available"], false, "{listing}");
    assert_eq!(
        listing["runs"]["reason"], "Runs unavailable: Stormglass Runs arrive with XLR-21",
        "{listing}"
    );
}

/// What `open_table` describes.
fn assert_table_info(table: &Value) {
    assert_eq!(table["name"], "Stormglass Roulette");
    // S4's decision vocabulary: a roulette table offers no decisions, so `actions` is omitted.
    assert!(table.get("actions").is_none(), "{table}");
    assert_eq!(
        table["chips"],
        json!([10, 50, 100, 500, 2500, 10000, 50000])
    );
    assert_eq!(
        table["limits"],
        json!({"stake_quantum": 10, "table_limit": 12_500_000})
    );
    assert_eq!(
        table["roster"],
        json!({"artifact": "xxxtreme-lightning-roulette-roster.json", "schema": 1, "targets": 157})
    );
    assert_eq!(
        table["cadence"]["source"]["campaign"],
        "games-local REA deconstruction 2026-10-21"
    );
    // The full cadence table (XLR-07): the shared strike timeline, Normal and Turbo, and
    // Ultra pending.
    let rates = &table["cadence"]["rates"];
    for rate in ["normal", "turbo"] {
        let local = &rates[rate]["local"];
        assert_eq!(local["timeline"]["origin_ms"], 1_780, "{rate}");
        for branch in ["strikes", "forks", "restrike"] {
            assert!(
                local["result"][branch]["min"].is_number(),
                "{rate} {branch}"
            );
        }
        assert!(local["bets_open"]["win"].is_number(), "{rate}");
    }
    assert_eq!(rates["normal"]["local"]["result_model"]["c"], 12.6);
    assert_eq!(rates["turbo"]["local"]["result_model"]["c"], 8.45);
    assert_eq!(rates["ultra"]["local"]["pending"], "CM-51");
}

/// Stream probe: nothing before `outcome_determined` names a pocket or a strike.
fn assert_no_outcome_before_its_event(client: &mut Client) {
    let all = client.call("events", &json!({"since": 0}));
    let before: Vec<&Value> = all["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .take_while(|event| event["kind"] != "outcome_determined")
                .collect()
        })
        .unwrap_or_default();
    assert!(!before.is_empty());
    for event in before {
        assert!(!has_outcome_key(event), "outcome before its event: {event}");
    }
}

/// The public outcome (ADR 0001) and the returns that sum to the settlement, for the book
/// of 1.00 on straight 17 and 1.00 on Red.
fn assert_outcome(outcome_event: &Value, settled: &Value) {
    let outcome = &outcome_event["outcome"];
    for key in ["strikes", "forks", "restrikes", "struck"] {
        assert!(outcome[key].is_array(), "{key}: {outcome}");
    }
    let struck = outcome["struck"].as_array().map_or(0, Vec::len);
    assert!((1..=10).contains(&struck), "{outcome}");
    let pocket = outcome["pocket"].as_str().unwrap_or_default().to_owned();
    let returns = &outcome_event["returns"];
    let sum: i64 = returns
        .as_object()
        .map(|r| r.values().filter_map(Value::as_i64).sum())
        .unwrap_or_default();
    assert_eq!(
        sum,
        settled["gross"].as_i64().unwrap_or(-1),
        "{outcome_event}"
    );
    let straight = match outcome["hit"]["value"].as_i64() {
        Some(value) if pocket == "17" => 100 * value,
        None if pocket == "17" => 2_000,
        _ => 0,
    };
    assert_eq!(returns["straight-17"], straight, "{outcome}");
}

#[test]
fn an_agent_spins_stormglass_roulette_over_mcp_on_the_local_ledger() {
    let dir = state_dir("xlr-skeleton");
    let server = serve(&dir);
    let mut agent = Recorded {
        client: Client::connect(&server),
        log: Vec::new(),
    };

    // The lobby lists the table second, open, with its round line.
    let tables = agent.call("list_tables", &json!({}));
    assert_listed(&tables);
    assert_no_marks(&tables, "list_tables");

    let opened = agent.call("open_table", &json!({"game": GAME}));
    assert_eq!(kinds(&opened["events"]), ["table_opened"]);
    assert_table_info(&opened["state"]["table"]);
    let start = opened["state"]["balance"].as_i64().unwrap_or_default();
    assert_eq!(start, journal_available(&dir), "the journal's balance");
    agent.assert_folds_to_served(&opened["state"]);

    let chip = agent.call("select_chip", &json!({"value": 100}));
    assert_eq!(chip["state"]["chip"], 100, "{chip}");
    agent.call("place", &json!({"target": "straight-17"}));
    let placed = agent.call("place", &json!({"target": "red"}));
    assert_eq!(
        placed["state"]["book"],
        json!({"straight-17": 100, "red": 100})
    );
    assert_eq!(placed["state"]["balance"], start - 200);
    assert_eq!(start, journal_available(&dir), "placing writes nothing");
    agent.assert_folds_to_served(&placed["state"]);
    // S12's ledger-book locks: no Run holds a target here, so `book_changed.locked` is omitted.
    assert_eq!(kinds(&placed["events"]), ["book_changed"], "{placed}");
    assert!(placed["events"][0].get("locked").is_none(), "{placed}");

    // No racetrack here: a value the agent need not retry.
    let neighbours = agent.call("place_neighbours", &json!({"centre": "17", "count": 2}));
    assert_eq!(
        neighbours["refused"]["rule"], "not_at_this_table",
        "{neighbours}"
    );
    assert_eq!(neighbours["state"]["book"], placed["state"]["book"]);

    let committed = agent.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    let events = committed["events"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        kinds(&committed["events"]),
        [
            "committed",
            "accepted",
            "outcome_determined",
            "settled",
            "credited"
        ]
    );
    let (commit, outcome_event, settled) = (&events[0], &events[2], &events[3]);

    // Stream probe: nothing before `outcome_determined` names a pocket or a strike.
    assert_no_outcome_before_its_event(&mut agent.client);

    // The public outcome (ADR 0001) and the returns that sum to the settlement.
    let outcome = &outcome_event["outcome"];
    assert_outcome(outcome_event, settled);

    // The branch-aware Result (XLR-07): inside the Normal desktop row of the spin's branch
    // (strikes only, forks, or a restrike), widened by its tolerance.
    let after = outcome_event["reveal_at"].as_u64().unwrap_or_default()
        - commit["at"].as_u64().unwrap_or_default();
    let count = |key: &str| outcome[key].as_array().map_or(0, Vec::len);
    let row = if count("restrikes") > 0 {
        15_627..=21_986
    } else if count("forks") > 0 {
        16_727..=21_447
    } else {
        14_023..=17_072
    };
    assert!(row.contains(&after), "reveal after {after} ms, row {row:?}");

    // The balance is the economy journal's, and the journal names the exact model.
    let journal = journal_available(&dir);
    assert_eq!(events[4]["balance"].as_i64(), Some(journal));
    assert_eq!(committed["state"]["balance"], journal);
    assert_eq!(
        journal,
        start - 200 + settled["gross"].as_i64().unwrap_or(0)
    );
    let text = std::fs::read_to_string(dir.join("journal.jsonl")).unwrap_or_default();
    assert!(text.contains(MODEL_ID), "the journal names {MODEL_ID}");
    assert_eq!(committed["state"]["history"][0], *outcome);
    agent.assert_folds_to_served(&committed["state"]);
    assert_no_marks(&committed, "commit");

    // Refusals before the full grammar are values that write nothing.
    let journal_before = std::fs::read(dir.join("journal.jsonl")).unwrap_or_default();
    let refused = agent.call("place", &json!({"target": "split-0-00"}));
    assert_eq!(refused["refused"]["rule"], "unknown_target", "{refused}");
    assert_no_marks(&refused, "refused");
    assert_eq!(
        std::fs::read(dir.join("journal.jsonl")).unwrap_or_default(),
        journal_before
    );

    let log = agent.log.clone();
    drop(agent);
    drop(server);
    save_evidence(&dir, &log);
}

fn seed(dir: &std::path::Path) -> [u8; 32] {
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
fn the_transcript_replays_to_the_same_snapshot_and_journal() {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };

    let dir = state_dir("xlr-replay");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 50}));
    let mut last = Value::Null;
    for _ in 0..3 {
        client.call("place", &json!({"target": "straight-7"}));
        client.call("place", &json!({"target": "first-four", "chips": 2}));
        client.call("place_neighbours", &json!({"centre": "7"}));
        last = client.call("commit", &json!({}));
    }
    drop(client);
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

/// Places Red, projects a 10-spin Run and asks to run it: the replies to `run` and every
/// event the stream then carries for a few seconds.
fn ask_for_a_run(client: &mut Client) -> (Value, Vec<Value>) {
    client.call("select_chip", &json!({"value": 100}));
    client.call("place", &json!({"target": "red"}));
    let projected = client.call("project", &json!({"runs": 10}));
    let id = projected["ok"]["projection_id"].clone();
    assert!(id.is_string(), "{projected}");
    let run = client.call("run", &json!({"runs": 10, "projection_id": id}));
    let mut events: Vec<Value> = run["events"].as_array().cloned().unwrap_or_default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline
        && !events.iter().any(|e| e["kind"] == "run_finished")
        && run["refused"].is_null()
    {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let reply = client.call("events", &json!({"since": 0}));
        events = reply["events"].as_array().cloned().unwrap_or_default();
    }
    (run, events)
}

/// An agent's Run over MCP (Codex 0768b8ce B1): the table offers none, the Run is refused
/// `runs_unavailable` at once, and nothing is reserved, drawn or settled: the journal holds no
/// Run book and its balance is the opening one.
#[test]
fn an_agents_run_is_refused_before_anything_moves() {
    let dir = state_dir("xlr-runs-refused");
    let server = serve(&dir);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["state"]["table"]["runs"].is_null(), "{opened}");
    let start = journal_available(&dir);
    let (run, events) = ask_for_a_run(&mut client);
    assert_eq!(run["refused"]["rule"], "runs_unavailable", "{run}");
    assert!(
        !events
            .iter()
            .any(|e| e["kind"] == "run_started" || e["kind"] == "run_finished"),
        "{events:?}"
    );
    let text = std::fs::read_to_string(dir.join("journal.jsonl")).unwrap_or_default();
    assert!(
        !text.contains(r#""run":{"run""#),
        "a Run book reached the ledger: {text}"
    );
    assert!(
        !text.contains(r#""type":"settled""#),
        "something settled: {text}"
    );
    assert_eq!(start, journal_available(&dir), "the journal's balance");
}
