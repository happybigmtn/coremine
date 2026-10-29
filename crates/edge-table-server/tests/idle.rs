//! An idle Table Server costs nothing (CM-50 review): with no Run open the core thread waits
//! for a request instead of waking on the Run executor's 50 ms tick, so a long-lived node on
//! a shared machine does not re-read its session journal and wallet history 20 times a
//! second. Measured as the voluntary context switches of every thread of the real `serve`
//! process, which count each wake from a blocking wait.
#![cfg(target_os = "linux")]
mod support;

use std::{fs, time::Duration};

/// The voluntary context switches of every thread of `pid` so far.
fn wakes(pid: u32) -> u64 {
    let tasks = fs::read_dir(format!("/proc/{pid}/task"))
        .unwrap_or_else(|e| unreachable!("tasks of {pid}: {e}"));
    tasks
        .filter_map(Result::ok)
        .filter_map(|task| fs::read_to_string(task.path().join("status")).ok())
        .filter_map(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"))
                .and_then(|count| count.trim().parse::<u64>().ok())
        })
        .sum()
}

#[test]
fn an_idle_server_with_no_run_open_does_not_wake() {
    let dir = support::state_dir("idle");
    let server = support::serve(&dir);
    let pid = server.process.0.id();
    // Let start-up settle (the projection worker, the listener, the first flush).
    std::thread::sleep(Duration::from_millis(500));
    let before = wakes(pid);
    std::thread::sleep(Duration::from_secs(2));
    let woke = wakes(pid) - before;
    // A 50 ms tick would wake the core thread about 40 times in 2 s.
    assert!(woke <= 4, "an idle server woke {woke} times in 2 s");
}

/// Tournament Mode keeps an idle server asleep too (TM-01, the promotion gate's finding): with
/// the shipped definition there is always an instance registering, but its next transition is
/// its scheduled start, minutes away, so the ticker sleeps until then instead of ticking every
/// second. A one-second ticker would wake the ticker and core threads about 8 times in 4 s.
#[test]
fn an_idle_server_with_tournaments_registering_sleeps_until_the_next_deadline() {
    let dir = support::state_dir("idle-tournaments");
    let server = support::serve(&dir);
    let pid = server.process.0.id();
    // Let start-up settle, the first tick (registration opens for the current slot) included.
    std::thread::sleep(Duration::from_millis(1_000));
    let before = wakes(pid);
    std::thread::sleep(Duration::from_secs(4));
    let woke = wakes(pid) - before;
    // At most one deadline (a 15-minute slot boundary) can fall in the window: one tick.
    assert!(
        woke <= 2,
        "an idle server with tournaments registering woke {woke} times in 4 s"
    );
}
