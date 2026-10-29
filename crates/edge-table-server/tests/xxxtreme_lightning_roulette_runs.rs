//! Runs at Stormglass Roulette (XLR-21; Codex review 5ec56541 B2). The economy prices this
//! game's Runs, but Stormglass does not yet read a Run round's outcome
//! (`GameModule::run_outcome` keeps the seam's refusing default until XLR-21 builds the Run's
//! strike reveal). Until then the table offers no Runs, and `run` is refused before the ledger
//! reserves, draws or settles anything.
//!
//! The seam has no per-game way to say so yet: both tests stay ignored until seam request
//! SR-11 lands (the diagnosis is in XLR-21's Comments). Run them with `--ignored` to see it.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    projection::{Projector, ProjectorConfig},
    server::{Command, Identity, ProjectArgs, TableServer},
};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};

const GAME: &str = "xxxtreme-lightning-roulette";
/// The economy clock's start, Unix seconds.
const START: UnixTime = UnixTime(1_792_000_000);
/// The presentation clock's start, Unix milliseconds.
const T0: u64 = 1_792_000_000_000;

/// A table server on the local ledger with Stormglass open, and its presentation clock.
fn opened() -> (TableServer, Rc<Cell<u64>>) {
    let economy = ScriptedClock::at(START);
    let ledger = LocalLedger::development(economy.clone(), [21; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let projector = Projector::spawn(ledger.quote_service(), ProjectorConfig::default())
        .unwrap_or_else(|e| unreachable!("projector: {e}"));
    let now = Rc::new(Cell::new(T0));
    let clock = Rc::clone(&now);
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "human".into(),
        },
        Box::new(economy),
    )
    .with_projection(projector, 600_000)
    .with_presentation_clock(Box::new(move || clock.get()));
    ok(&call(&mut server, Command::OpenTable { game: GAME.into() }));
    (server, now)
}

fn call(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

/// The reply's `ok` value; anything else fails the test.
fn ok(reply: &Value) -> Value {
    reply
        .get("ok")
        .cloned()
        .unwrap_or_else(|| unreachable!("not ok: {reply}"))
}

fn state(server: &TableServer) -> Value {
    serde_json::to_value(server.snapshot()).unwrap_or_else(|e| unreachable!("snapshot: {e}"))
}

fn available(server: &mut TableServer) -> i64 {
    let account = ok(&call(server, Command::Account));
    account["account"]["available"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("no balance: {account}"))
}

#[test]
fn stormglass_opens_with_no_runs_offered() {
    let (server, _) = opened();
    let runs = &state(&server)["table"]["runs"];
    assert!(
        runs.is_null(),
        "Stormglass offers Runs before it can reveal a Run round: {runs}"
    );
}

#[test]
fn stormglass_refuses_run_before_anything_is_reserved_or_settled() {
    let (mut server, now) = opened();
    ok(&call(&mut server, Command::SelectChip { value: 100 }));
    ok(&call(
        &mut server,
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    ));
    let before = available(&mut server);
    let projected = ok(&call(
        &mut server,
        Command::Project(ProjectArgs {
            runs: 5,
            book: None,
        }),
    ));
    let projection_id = projected["projection_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("no projection: {projected}"))
        .to_owned();
    let run = call(
        &mut server,
        Command::Run {
            runs: 5,
            projection_id,
        },
    );
    assert_eq!(
        run["refused"]["rule"],
        "runs_unavailable",
        "run: {}",
        run.get("refused").unwrap_or(&run["events"])
    );

    // Nothing reserved, drawn or settled, even once the executor has had its chance.
    now.set(now.get() + 60_000);
    server.tick();
    let after = state(&server);
    assert!(after["run"].is_null(), "{}", after["run"]);
    assert_eq!(after["phase"], "open", "the chips stay unlocked");
    assert_eq!(available(&mut server), before, "nothing was charged");
}
