//! D130's measured resources (CM-50 box 7): what a flat ×10,000 Run costs the local ledger,
//! printed, not asserted, so the numbers behind the economy's fixed Run budgets can be
//! reproduced. Ignored by default (it plays 10,000 rounds); run it in a release build:
//!
//! ```text
//! cargo test --release -p edge-table-server --test run_measure -- --ignored --nocapture
//! ```
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    quote::types::QuoteRequest,
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT, MINED_OPENING},
        AccountOp, LedgerBackend, RunRoundStep,
    },
    game::{GameCommand, GameRegistry, OpenContext},
};
use std::{io::Write as _, time::Instant};

/// Writes one measurement line to stderr (the crate denies `eprintln!`).
fn report(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

const START: UnixTime = UnixTime(1_792_000_000);

fn book(chip: i64, targets: &[&str]) -> QuoteRequest {
    let mut table = GameRegistry::standard()
        .open("american-roulette")
        .unwrap_or_else(|e| unreachable!("american roulette: {e:?}"));
    let unit = edge_table_server::protocol::Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    };
    table.open(OpenContext {
        spendable: 100_000_000,
        backend: "local".into(),
        unit,
        seat: None,
    });
    table
        .command(&GameCommand::SelectChip { value: chip })
        .unwrap_or_else(|e| unreachable!("chip: {e:?}"));
    for target in targets {
        table
            .command(&GameCommand::Place {
                target: (*target).into(),
                chips: 1,
            })
            .unwrap_or_else(|e| unreachable!("place {target}: {e:?}"));
    }
    table
        .quote_request()
        .unwrap_or_else(|e| unreachable!("request: {e:?}"))
}

/// The process's resident and peak resident memory, in kB (Linux).
fn memory() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find(|line| line.starts_with(name))
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|kb| kb.parse().ok())
            .unwrap_or(0)
    };
    (field("VmRSS"), field("VmHWM"))
}

#[test]
#[ignore = "a measurement: plays 10,000 rounds; run in release with --ignored --nocapture"]
fn measure_a_flat_x10000_run_on_the_local_ledger() {
    let mut backend = LocalLedger::development(ScriptedClock::at(START), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let _ = backend.account(
        DEVELOPMENT,
        AccountOp::Deposit {
            amount: MINED_OPENING,
        },
    );
    let request = book(10, &["red"]);
    let clock = Instant::now();
    let quoted = backend
        .quote_run(DEVELOPMENT, &request, 10_000)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    let admissibility = &quoted.admissibility;
    report(&format!(
        "quote_run ×10,000: {:?} ({admissibility:?})",
        clock.elapsed()
    ));
    let clock = Instant::now();
    backend
        .start_run(DEVELOPMENT, &request, 10_000)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"))
        .unwrap_or_else(|r| unreachable!("refused: {r:?}"));
    let (rss, peak) = memory();
    report(&format!(
        "start_run: {:?}; RSS {rss} kB, peak {peak} kB",
        clock.elapsed()
    ));
    let (run, mut lap, mut played) = (Instant::now(), Instant::now(), 0_u32);
    loop {
        match backend
            .run_round(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("run_round: {e}"))
        {
            RunRoundStep::Played { .. } => {
                played += 1;
                if played.is_multiple_of(1_000) {
                    report(&format!("  rounds to {played}: {:?}", lap.elapsed()));
                    lap = Instant::now();
                }
            }
            RunRoundStep::Complete => break,
            RunRoundStep::Stopped { refusal, .. } => unreachable!("stopped: {refusal:?}"),
        }
    }
    let journal = backend.journal();
    let bytes: usize = journal
        .iter()
        .map(|envelope| serde_json::to_vec(envelope).map_or(0, |encoded| encoded.len()))
        .sum();
    let (rss, peak) = memory();
    report(&format!(
        "played {played} in {:?}; journal {} envelopes, {bytes} bytes; RSS {rss} kB, peak {peak} kB",
        run.elapsed(),
        journal.len()
    ));
}
