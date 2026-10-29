//! `miner_status` through the core's interface: a read-only view of the node's Coremine
//! worker status file (the stub file on the local ledger), with nothing to start or stop.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::json;
use std::path::{Path, PathBuf};

fn stub() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/worker-status-stub.json")
}

fn server(miner: Option<PathBuf>) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger =
        LocalLedger::development(clock.clone(), [5; 32]).unwrap_or_else(|e| unreachable!("{e}"));
    let server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    match miner {
        Some(path) => server.with_miner_status(path),
        None => server,
    }
}

#[test]
fn miner_status_reads_the_workers_status_file_and_changes_nothing() {
    let mut server = server(Some(stub()));
    let reply = server.execute("agent", Command::MinerStatus);
    let miner = reply.outcome.unwrap_or_else(|r| unreachable!("{r:?}"))["miner"].clone();
    assert_eq!(miner["status"], "running");
    assert_eq!(miner["family"], "solana");
    assert_eq!(miner["current_epoch"], 61);
    assert_eq!(miner["epochs_collected"], 3);
    assert_eq!(miner["epochs_expired"], 0);
    // Mined is the worker's reward tokens in Coremine's own 10⁻⁶ units.
    assert_eq!(
        miner["mined"],
        json!({"atomic": "333333333", "atomic_per_unit": 1_000_000})
    );
    assert_eq!(miner["budget_left_lamports"], "132285880");
    assert_eq!(miner["new_epoch_funded"], true);
    assert_eq!(
        miner["recipient"],
        "CMLoca1Wa11et111111111111111111111111111111"
    );
    assert!(miner["updated_at"].as_i64().is_some_and(|t| t > 0));
    assert!(reply.events.is_empty(), "a read emits nothing");
    assert_eq!(reply.seq, 0);
    // A view, not a control: the reply offers no action.
    let text = miner.to_string();
    for control in ["start", "stop", "resume"] {
        assert!(
            !text.contains(&format!("\"{control}")),
            "{control} in {text}"
        );
    }
}

#[test]
fn a_node_without_a_status_file_or_with_a_malformed_one_refuses_as_a_value() {
    let mut none = server(None);
    let refused = none
        .execute("agent", Command::MinerStatus)
        .refusal()
        .cloned();
    assert_eq!(refused.map(|r| r.rule), Some("miner_unavailable".into()));

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("miner-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("{e}"));
    let bad = dir.join("status.json");
    std::fs::write(&bad, "{\"version\": 2}").unwrap_or_else(|e| unreachable!("{e}"));
    let mut malformed = server(Some(bad.clone()));
    let refused = malformed.execute("agent", Command::MinerStatus);
    assert_eq!(
        refused.refusal().cloned().map(|r| r.rule),
        Some("miner_status_unreadable".into())
    );
    assert!(
        refused.events.is_empty(),
        "a refused read is not a public event"
    );
    let missing = dir.join("absent.json");
    let mut absent = server(Some(missing));
    let refused = absent
        .execute("agent", Command::MinerStatus)
        .refusal()
        .cloned();
    assert_eq!(
        refused.map(|r| r.rule),
        Some("miner_status_unreadable".into())
    );
}
