//! `edge-table-server audit`: what the browser journeys check a run against, computed by the
//! economy's own projection of the exported journal and the transcript's canonical journal.
mod support;

use edge_table_server::transcript::{self, canonical_journal};
use serde_json::{json, Value};
use support::{journal_available, serve, state_dir, Client};

#[test]
fn the_audit_reports_the_journals_balance_typed_events_settlements_and_canonical_journal() {
    let dir = state_dir("audit");
    {
        let server = serve(&dir);
        let mut client = Client::connect(&server);
        client.call("open_table", &json!({"game": "american-roulette"}));
        client.call("select_chip", &json!({"value": 100}));
        client.call("place", &json!({"target": "straight-17"}));
        client.call("place", &json!({"target": "red", "chips": 3}));
        client.call("commit", &json!({}));
    }
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["audit", "--state-dir"])
        .arg(&dir)
        .output()
        .unwrap_or_else(|e| unreachable!("spawn: {e}"));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let audit: Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|e| unreachable!("audit JSON: {e}"));

    assert_eq!(audit["available"], journal_available(&dir));
    let kinds: Vec<&str> = audit["journal"]
        .as_array()
        .unwrap_or_else(|| unreachable!("journal: {audit}"))
        .iter()
        .filter_map(|entry| entry["kind"].as_str())
        .collect();
    let accepted = kinds.iter().position(|kind| *kind == "accepted");
    let settled = kinds.iter().position(|kind| *kind == "settled");
    assert!(accepted.is_some() && settled > accepted, "{kinds:?}");
    let gross = audit["settlements"][0]["gross"].as_i64().unwrap_or(-1);
    assert!(
        [0, 600, 3600].contains(&gross),
        "1.00 on 17 (black) and 3.00 on red return nothing, 6.00 (red) or 36.00 (17): {gross}"
    );

    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (_, records) = transcript::parse(&text).unwrap_or_else(|e| unreachable!("parse: {e}"));
    assert_eq!(
        audit["canonical_journal"],
        Value::Array(canonical_journal(&records))
    );
}
