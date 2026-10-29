//! The funded local profile (CR-MB1 "Decision for local play"): `serve --funded-local` is the
//! development house donation the table-drawn games play with, by name instead of a raw
//! number. Game-agnostic: the tables it opens are the game slots' own journeys.
mod support;

use std::{path::Path, process::Command};
use support::{serve_with, state_dir};

/// The donation the profile names: 10,000,000.00 CMLOC in atomic units.
const FUNDED_LOCAL: i64 = 1_000_000_000;

fn header(dir: &Path) -> edge_table_server::transcript::Header {
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    edge_table_server::transcript::parse(&text)
        .unwrap_or_else(|e| unreachable!("transcript: {e}"))
        .0
}

fn run(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_edge-table-server"))
        .args(args)
        .output()
        .unwrap_or_else(|e| unreachable!("run: {e}"));
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.success(), text)
}

#[test]
fn the_funded_local_profile_donates_its_amount_and_the_header_records_it() {
    let dir = state_dir("funded-local");
    let server = serve_with(&dir, &["--funded-local"]);
    assert!(server.log().contains("listening"));
    assert_eq!(header(&dir).house_donation, Some(FUNDED_LOCAL));
}

#[test]
fn a_stock_start_makes_no_donation() {
    let dir = state_dir("funded-local-stock");
    let _server = serve_with(&dir, &[]);
    assert_eq!(header(&dir).house_donation, None);
}

#[test]
fn the_profile_and_an_explicit_donation_are_refused_together() {
    let dir = state_dir("funded-local-both");
    let dir = dir.to_string_lossy();
    for args in [
        ["--funded-local", "--house-donation", "5"],
        ["--house-donation", "5", "--funded-local"],
    ] {
        let mut all = vec!["serve", "--port", "0", "--state-dir", &dir];
        all.extend(args);
        let (ok, text) = run(&all);
        assert!(!ok, "started with {args:?}: {text}");
        assert!(
            text.contains("--funded-local") && text.contains("--house-donation"),
            "{text}"
        );
        assert!(!text.contains("listening"), "{text}");
    }
}

#[test]
fn help_names_the_profile() {
    let (ok, text) = run(&["--help"]);
    assert!(ok, "{text}");
    assert!(text.contains("--funded-local"), "{text}");
}
