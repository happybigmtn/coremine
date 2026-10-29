//! Stormglass Roulette's branch outcomes (XLR-13): the full public outcome of every frozen
//! branch spin in `fixtures/xxxtreme-lightning-roulette/branches.json`, replayed on a fresh
//! development ledger and frozen in `branch-outcomes.json`. The browser's strike light, its
//! harness page and its unit tests draw these outcomes, so every bolt they show is one the
//! server dealt; the browser never invents a strike. There is no test-only draw path: the
//! spins are the branch fixture's own (seed 07 × 32, one chip on red per spin).
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GAME: &str = "xxxtreme-lightning-roulette";
const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/xxxtreme-lightning-roulette/"
);
const SEED: u8 = 7;
const TARGET: &str = "red";
const CHIP: i64 = 10;

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [SEED; 32])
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
    server.execute("test", Command::OpenTable { game: GAME.into() });
    server.execute("test", Command::SetRate { rate: Rate::Normal });
    server.execute("test", Command::SelectChip { value: CHIP });
    server
}

fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .and_then(|events| events.iter().find(|e| e["kind"] == kind))
        .unwrap_or_else(|| unreachable!("no {kind} in {reply}"))
}

/// One spin of the fixed book: its book ID and public outcome.
fn spin(server: &mut TableServer) -> (String, Value) {
    server.execute(
        "test",
        Command::Place {
            target: TARGET.into(),
            chips: 1,
        },
    );
    let reply = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    let id = event(&reply, "accepted")["book_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    (id, event(&reply, "outcome_determined")["outcome"].clone())
}

fn read(name: &str) -> Value {
    let path = format!("{DIR}{name}");
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default())
        .unwrap_or_else(|e| unreachable!("{path}: {e}"))
}

/// The generator: each branch's frozen spin, replayed, with its whole public outcome.
fn generate() -> Value {
    let branches = read("branches.json");
    let frozen = branches["spins"].as_array().cloned().unwrap_or_default();
    let last = frozen
        .iter()
        .filter_map(|s| s["spin"].as_u64())
        .max()
        .unwrap_or(0);
    let mut table = server();
    let played: Vec<(String, Value)> = (0..last).map(|_| spin(&mut table)).collect();
    let spins: Vec<Value> = frozen
        .iter()
        .map(|entry| {
            let index = usize::try_from(entry["spin"].as_u64().unwrap_or(0)).unwrap_or(0);
            let (id, outcome) = &played[index - 1];
            assert_eq!(entry["book_id"], json!(id), "{entry}: book ID");
            json!({
                "branch": entry["branch"],
                "spin": index,
                "book_id": id,
                "book": {TARGET: CHIP},
                "outcome": outcome,
            })
        })
        .collect();
    json!({
        "schema": 1,
        "generator": "tests/xxxtreme_lightning_roulette_branch_outcomes.rs generate()",
        "source": "branches.json (the same ledger, seed and book)",
        "spins": spins,
    })
}

#[test]
fn the_branch_outcomes_fixture_equals_its_generator() {
    let path = format!("{DIR}branch-outcomes.json");
    let generated = serde_json::to_string_pretty(&generate()).unwrap_or_default() + "\n";
    if std::env::var_os("XLR_WRITE_FIXTURES").is_some() {
        std::fs::write(&path, &generated).unwrap_or_else(|e| unreachable!("write: {e}"));
        return;
    }
    let file = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        file == generated,
        "{path} is stale: rerun with XLR_WRITE_FIXTURES=1"
    );
}
