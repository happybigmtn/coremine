//! The journey-only fault hook (MB-57, part 1): `serve --fault-file FILE` arms the same
//! in-call clock fault the recovery tests use, once the file reads `settle-after-accept`,
//! and clears it when the file is removed. The economy accepts the draw and cannot settle
//! it; the table holds the round; the writer's next read settles it once the file is gone.
//! Off by default, refused beside any public host, and recorded in the transcript header.
mod support;

use serde_json::{json, Value};
use std::process::{Command, Stdio};
use support::{journal, serve_with, state_dir, Client};

const GAME: &str = "mega-ball";

fn kinds(dir: &std::path::Path) -> Vec<String> {
    journal(dir)
        .0
        .iter()
        .map(|row| row.event.kind().to_owned())
        .filter(|kind| matches!(kind.as_str(), "accepted" | "settled" | "finalized"))
        .collect()
}

fn event_kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn an_armed_file_holds_the_round_and_removing_it_lets_the_next_read_settle() {
    let dir = state_dir("fault-hook");
    let fault = dir.with_extension("fault");
    let _ = std::fs::remove_file(&fault);
    let server = serve_with(
        &dir,
        &[
            "--funded-local",
            "--fault-file",
            fault.to_str().unwrap_or_default(),
        ],
    );
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");
    client.call("select_chip", &json!({"value": 1}));
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert!(bought["ok"].is_object(), "{bought}");
    // MB-63: the round is committed at Turbo, the rate its recovery must keep.
    let turbo = client.call("set_rate", &json!({"rate": "turbo"}));
    assert!(turbo["ok"].is_object(), "{turbo}");

    // Armed after the table is set: acceptance goes through, settlement fails in the call.
    std::fs::write(&fault, "settle-after-accept\n").unwrap_or_else(|e| unreachable!("{e}"));
    let committed = client.call("commit", &json!({}));
    assert!(committed["ok"].is_object(), "{committed}");
    assert_eq!(committed["state"]["phase"], "committed", "{committed}");
    assert_eq!(kinds(&dir), ["accepted"], "held: one stake, no settlement");

    // Still armed: a read cannot settle it, and journals nothing.
    let held = client.call("events", &json!({"since": 0}));
    assert!(
        !event_kinds(&held).contains(&"settled".to_owned()),
        "{held}"
    );
    assert_eq!(kinds(&dir), ["accepted"]);

    // Cleared: the writer's next read settles the same round.
    std::fs::remove_file(&fault).unwrap_or_else(|e| unreachable!("{e}"));
    let after = client.call("events", &json!({"since": 0}));
    assert!(
        event_kinds(&after).contains(&"settled".to_owned()),
        "{after}"
    );
    assert_eq!(kinds(&dir), ["accepted", "settled", "finalized"]);
    // MB-61: the recovered draw is revealed from the recovery's own anchor, published with the
    // outcome, not from the held Commit's: a browser counts the cadence from it, so the held
    // wait is never replayed before the draw.
    let committed_at = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "committed")
        .and_then(|event| event["at"].as_u64())
        .unwrap_or_default();
    let outcome = after["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("{after}"));
    // MB-63: the recovery also publishes the held round's committed rate and accepted book ID,
    // so a page that never saw the Commit still times the draw at the round's own rate.
    let accepted_id = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "accepted")
        .and_then(|event| event["book_id"].as_str())
        .unwrap_or_default();
    assert!(!accepted_id.is_empty(), "{committed}");
    assert_eq!(outcome["recovered_rate"], "turbo", "{outcome}");
    assert_eq!(outcome["recovered_book_id"], accepted_id, "{outcome}");
    let anchor = outcome["reveal_from"].as_u64().unwrap_or_default();
    let reveal = outcome["reveal_at"].as_u64().unwrap_or_default();
    assert!(
        committed_at > 0 && anchor >= committed_at,
        "{committed} {outcome}"
    );
    assert!(reveal >= anchor, "{outcome}");
    assert!(
        reveal - anchor < 60_000,
        "the Result is one cadence after the recovery anchor, not after the Commit: {outcome}"
    );
    let state = client.call("state", &json!({}));
    assert_eq!(state["state"]["phase"], "open", "{state}");
}

#[test]
fn the_transcript_header_records_the_hook() {
    let dir = state_dir("fault-hook-header");
    let fault = dir.with_extension("fault");
    let _server = serve_with(
        &dir,
        &[
            "--funded-local",
            "--fault-file",
            fault.to_str().unwrap_or_default(),
        ],
    );
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let header: Value =
        serde_json::from_str(transcript.lines().next().unwrap_or("{}")).unwrap_or_default();
    assert_eq!(header["fault_hook"], true, "{header}");
}

#[test]
fn without_the_flag_the_header_says_nothing_of_it() {
    let dir = state_dir("fault-hook-off");
    let _server = serve_with(&dir, &["--funded-local"]);
    let transcript = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let header: Value =
        serde_json::from_str(transcript.lines().next().unwrap_or("{}")).unwrap_or_default();
    assert!(header.get("fault_hook").is_none(), "{header}");
}

#[test]
fn the_hook_is_refused_beside_a_public_host() {
    let dir = state_dir("fault-hook-public");
    let status = Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(["serve", "--port", "0", "--state-dir"])
        .arg(&dir)
        .args([
            "--fault-file",
            "x",
            "--public-host",
            "box.example.ts.net:8743",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .unwrap_or_else(|e| unreachable!("spawn: {e}"));
    assert!(!status.status.success());
    assert!(String::from_utf8_lossy(&status.stderr).contains("--fault-file"));
}
