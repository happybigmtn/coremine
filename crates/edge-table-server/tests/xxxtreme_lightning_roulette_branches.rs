//! Stormglass Roulette's branch fixtures (XLR-07; spec "Testing Decisions", "Branch
//! fixtures"): a search over a development ledger's spins finds one spin of each strike
//! branch and freezes its public book ID in
//! `fixtures/xxxtreme-lightning-roulette/branches.json`. There is no test-only draw path:
//! each frozen ID replays to its branch on a fresh server by playing the same spins, and its
//! Result is stamped inside its branch's row at Normal and Turbo.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    games::xxxtreme_lightning_roulette::cadence::{self, Plan},
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GAME: &str = "xxxtreme-lightning-roulette";
const PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/xxxtreme-lightning-roulette/branches.json"
);
/// The development ledger's seed and the one book every spin plays.
const SEED: u8 = 7;
const TARGET: &str = "red";
const CHIP: i64 = 10;
/// How far the search looks before it gives up on a branch.
const MAX_SPINS: usize = 3_000;

/// Whether a public outcome is of a branch.
type Holds = fn(&Value) -> bool;

/// The branches the reveal must be shown on, each a predicate on the public outcome.
const BRANCHES: [(&str, Holds); 8] = [
    ("strikes_only", |o| forks(o) == 0 && restrikes(o) == 0),
    ("one_fork", |o| forks(o) == 1 && restrikes(o) == 0),
    ("three_forks", |o| forks(o) == 3 && restrikes(o) == 0),
    ("five_forks", |o| forks(o) == 5 && restrikes(o) == 0),
    ("restrike", |o| forks(o) == 0 && restrikes(o) > 0),
    ("forks_and_restrike", |o| forks(o) > 0 && restrikes(o) > 0),
    ("struck_hit", |o| !o["hit"].is_null()),
    ("struck_zero", |o| {
        o["struck"]
            .as_array()
            .is_some_and(|s| s.iter().any(|n| n["pocket"] == "0"))
    }),
];

fn forks(outcome: &Value) -> usize {
    outcome["forks"].as_array().map_or(0, Vec::len)
}

fn restrikes(outcome: &Value) -> usize {
    outcome["restrikes"].as_array().map_or(0, Vec::len)
}

fn server(rate: Rate) -> TableServer {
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
    server.execute("test", Command::SetRate { rate });
    server.execute("test", Command::SelectChip { value: CHIP });
    server
}

fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .and_then(|events| events.iter().find(|e| e["kind"] == kind))
        .unwrap_or_else(|| unreachable!("no {kind} in {reply}"))
}

/// One spin of the fixed book: its book ID, public outcome and Result offset in ms.
fn spin(server: &mut TableServer) -> (String, Value, u64) {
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
    let outcome = event(&reply, "outcome_determined");
    let after = outcome["reveal_at"].as_u64().unwrap_or_default()
        - event(&reply, "committed")["at"]
            .as_u64()
            .unwrap_or_default();
    (id, outcome["outcome"].clone(), after)
}

/// The generator: the first spin of each branch on the seeded ledger.
fn search() -> Value {
    let mut table = server(Rate::Normal);
    let mut found: Vec<Option<Value>> = vec![None; BRANCHES.len()];
    for index in 1..=MAX_SPINS {
        let (id, outcome, _) = spin(&mut table);
        for ((name, holds), slot) in BRANCHES.iter().zip(found.iter_mut()) {
            if slot.is_none() && holds(&outcome) {
                *slot = Some(json!({
                    "branch": name,
                    "spin": index,
                    "book_id": id,
                    "pocket": outcome["pocket"],
                    "forks": forks(&outcome),
                    "restrikes": restrikes(&outcome),
                    "struck": outcome["struck"].as_array().map_or(0, Vec::len),
                    "hit": outcome["hit"],
                }));
            }
        }
        if found.iter().all(Option::is_some) {
            break;
        }
    }
    let spins: Vec<Value> = found
        .into_iter()
        .zip(BRANCHES)
        .map(|(slot, (name, _))| {
            slot.unwrap_or_else(|| unreachable!("no {name} spin in {MAX_SPINS} spins"))
        })
        .collect();
    json!({
        "schema": 1,
        "generator": "tests/xxxtreme_lightning_roulette_branches.rs search()",
        "ledger": {"backend": "local development", "seed": format!("{SEED:02x} × 32"), "clock": 1_792_000_000},
        "book": {"chip": CHIP, "target": TARGET, "note": "every spin plays one chip on red; spin n is the n-th commit after open_table"},
        "spins": spins,
    })
}

fn fixture() -> Value {
    serde_json::from_str(&std::fs::read_to_string(PATH).unwrap_or_default())
        .unwrap_or_else(|e| unreachable!("{PATH}: {e}"))
}

#[test]
fn the_branch_fixture_equals_its_generator() {
    let generated = serde_json::to_string_pretty(&search()).unwrap_or_default() + "\n";
    if std::env::var_os("XLR_WRITE_FIXTURES").is_some() {
        std::fs::write(PATH, &generated).unwrap_or_else(|e| unreachable!("write: {e}"));
        return;
    }
    let file = std::fs::read_to_string(PATH).unwrap_or_default();
    assert!(
        file == generated,
        "{PATH} is stale: rerun with XLR_WRITE_FIXTURES=1"
    );
}

/// The bands' Result row (widened by its tolerance) for a branch, in ms, at Normal and Fast
/// desktop (spec "The reveal plan").
fn result_row(rate: Rate, outcome: &Value) -> (u64, u64) {
    let rows = match rate {
        Rate::Normal => [(14_023, 17_072), (16_727, 21_447), (15_627, 21_986)],
        _ => [(10_186, 13_294), (14_408, 16_296), (14_195, 17_356)],
    };
    let branch = if restrikes(outcome) > 0 {
        2
    } else {
        usize::from(forks(outcome) > 0)
    };
    rows[branch]
}

#[test]
fn each_frozen_book_id_replays_to_its_branch_on_a_fresh_server_at_both_rates() {
    let fixture = fixture();
    let frozen = fixture["spins"].as_array().cloned().unwrap_or_default();
    assert_eq!(frozen.len(), BRANCHES.len());
    let last = frozen
        .iter()
        .filter_map(|s| s["spin"].as_u64())
        .max()
        .unwrap_or(0);
    for rate in [Rate::Normal, Rate::Turbo] {
        let mut table = server(rate);
        let mut played = Vec::new();
        for _ in 0..last {
            played.push(spin(&mut table));
        }
        for entry in &frozen {
            let name = entry["branch"].as_str().unwrap_or_default();
            let index = usize::try_from(entry["spin"].as_u64().unwrap_or(0)).unwrap_or(0);
            let (id, outcome, after) = &played[index - 1];
            assert_eq!(entry["book_id"], json!(id), "{name}: book ID");
            assert_eq!(entry["pocket"], outcome["pocket"], "{name}");
            let (_, holds) = BRANCHES
                .iter()
                .find(|(branch, _)| *branch == name)
                .unwrap_or_else(|| unreachable!("unknown branch {name}"));
            assert!(holds(outcome), "{name} replays to {outcome}");
            let (lo, hi) = result_row(rate, outcome);
            assert!(
                (lo..=hi).contains(after),
                "{name} at {rate:?}: Result after {after} ms, row [{lo}, {hi}]"
            );
            // The stamp read this spin's plan: never less than the post-strike floor (8.0 s
            // Normal, 4.0 s Turbo) after this spin's board rise, which a strikes-only stamp
            // misses on a spin with forks and a restrike.
            let board = cadence::planned(Plan {
                forks: forks(outcome),
                restrikes: restrikes(outcome),
            })
            .board_ms;
            let floor = if rate == Rate::Normal { 8_000 } else { 4_000 };
            assert!(
                *after >= board + floor,
                "{name} at {rate:?}: {after} after board {board}"
            );
        }
    }
}
