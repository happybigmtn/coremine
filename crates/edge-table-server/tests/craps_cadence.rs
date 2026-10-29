//! Craps' Normal cadence and its stamps (CR-06; craps grill Q56–Q61, F3): the timing
//! `TableInfo.cadence` serves is the capture's (`games/craps/validation/rea-baseline/
//! cadence-bands.json`, profile `normal`, devices desktop, small and portrait), every served
//! number lies inside its observed band widened by its tolerance, and a drawn roll's steps are
//! stamped from the public intent ID alone: the Result in [3550, 4150] ms after the Commit,
//! bets open 3844 ms after it, or 4181 ms after a net win.
use craps_terminal::economy::{
    adapter::Wallet,
    clock::{ScriptedClock, UnixTime},
    journal::events::TransferSource,
    owner::Economy,
    run_pricing::UnavailableReason,
    units::Cents,
};
use edge_table_server::{
    game::GameCommand,
    games::craps::{book::CrapsTable, cadence, roll::Rolled},
};
use serde_json::Value;
use std::collections::BTreeSet;

const BANDS: &str = include_str!("../../../games/craps/validation/rea-baseline/cadence-bands.json");
const DEVICES: [&str; 3] = ["desktop", "small", "portrait"];

/// The capture's file, read independently of the module.
fn capture() -> Value {
    serde_json::from_str(BANDS).unwrap_or_else(|e| unreachable!("cadence-bands.json: {e}"))
}

fn number(v: &Value) -> f64 {
    v.as_f64()
        .unwrap_or_else(|| unreachable!("not a number: {v}"))
}

/// The capture's row `beat`/`branch` for `device`, widened by its tolerance, in ms.
fn band(device: &str, beat: &str, branch: &str) -> (f64, f64) {
    let table = capture();
    let rows = table["profiles"]["normal"][device]["beats"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let row = rows
        .iter()
        .find(|r| r["beat"] == beat && r["branch"] == branch)
        .unwrap_or_else(|| unreachable!("no capture row {device}/{beat}/{branch}"));
    let tol = number(&row["tolerance_ms"]);
    (
        number(&row["observed"]["min"]) - tol,
        number(&row["observed"]["max"]) + tol,
    )
}

fn within(value: f64, (lo, hi): (f64, f64), what: &str) {
    assert!(
        value >= lo && value <= hi,
        "{what}: {value} ms outside the capture's [{lo}, {hi}]"
    );
}

fn served() -> Value {
    cadence::table()
}

fn normal(device: &str) -> Value {
    served()["rates"]["normal"]["local"][device].clone()
}

#[test]
fn the_cadence_is_labelled_with_its_capture() {
    let cadence = served();
    assert_eq!(cadence["units"], "milliseconds");
    let source = &cadence["source"];
    assert_eq!(
        source["table"],
        "games/craps/validation/rea-baseline/cadence-bands.json"
    );
    assert_eq!(source["campaign"], "games-craps-rea (2026-10-21)");
    assert_eq!(source["profile"], "normal");
    for device in DEVICES {
        let served_sessions = source["devices"][device]["sessions"].clone();
        assert_eq!(
            served_sessions,
            capture()["profiles"]["normal"][device]["sessions"],
            "{device} names its capture sessions"
        );
        assert!(source["devices"][device]["device"].is_string(), "{device}");
    }
    // Turbo is EDGE's own table (CR-11); Ultra never comes to Craps.
    assert_eq!(cadence["rates"]["turbo"]["local"]["pending"], "CR-11");
    assert_eq!(
        cadence["rates"]["ultra"]["unavailable"],
        UnavailableReason::DecisionOrContract.message()
    );
}

#[test]
fn every_served_normal_beat_lies_in_its_widened_band_on_every_device() {
    for device in DEVICES {
        let beats = normal(device)["beats"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let rows = capture()["profiles"]["normal"][device]["beats"]
            .as_array()
            .map_or(0, Vec::len);
        assert_eq!(
            beats.len(),
            rows,
            "{device}: one served beat per capture row"
        );
        let mut seen = BTreeSet::new();
        for beat in &beats {
            let name = beat["beat"].as_str().unwrap_or_default();
            let branch = beat["branch"].as_str().unwrap_or_default();
            assert!(
                seen.insert((name, branch)),
                "{device}/{name}/{branch} twice"
            );
            for key in ["cue", "anchor", "kind", "tolerance_ms", "band"] {
                assert!(!beat[key].is_null(), "{device}/{name}/{branch}: no {key}");
            }
            within(
                number(&beat["ms"]),
                band(device, name, branch),
                &format!("{device}/{name}/{branch}"),
            );
        }
    }
}

#[test]
fn the_configured_camera_durations_are_the_reference_bundles() {
    // Desktop and small (landscape) fly to the roll view in 1.2 s, the phone in 0.8 s; back to
    // betting in 1.5 s on every device (cadence-bands.json's configured_note).
    for (device, to_roll) in [("desktop", 1200), ("small", 1200), ("portrait", 800)] {
        let camera = &normal(device)["camera"];
        assert_eq!(camera["to_roll_view"]["configured_ms"], to_roll, "{device}");
        assert_eq!(camera["to_betting"]["configured_ms"], 1500, "{device}");
    }
}

#[test]
fn each_camera_move_ends_inside_the_captured_arrival_band() {
    for device in DEVICES {
        let camera = &normal(device)["camera"];
        for (key, end) in [
            ("to_roll_view", "cam_out_end"),
            ("to_betting", "cam_back_end"),
        ] {
            within(
                number(&camera[key]["at"]) + number(&camera[key]["duration"]),
                band(device, end, "all"),
                &format!("{device} camera {key} arrival"),
            );
        }
    }
}

#[test]
fn the_stamps_windows_lie_in_the_desktop_capture() {
    // Q60: the server stamps with the desktop profile.
    let stamps = &normal("stamps");
    assert_eq!(stamps["profile"], "desktop");
    assert_eq!(stamps["result"]["min"], 3550);
    assert_eq!(stamps["result"]["max"], 4150);
    assert_eq!(stamps["bets_open"]["no_win"], 3844);
    assert_eq!(stamps["bets_open"]["win"], 4181);
    within(3550.0, band("desktop", "result", "all"), "earliest Result");
    within(4150.0, band("desktop", "result", "all"), "latest Result");
    within(
        3844.0,
        band("desktop", "bets_open", "no-win"),
        "bets open, no win",
    );
    within(
        4181.0,
        band("desktop", "bets_open", "win"),
        "bets open, net win",
    );
    // The whole cycle, Commit to bets open, stays inside the captured cycle on each branch.
    within(
        3550.0 + 3844.0,
        band("desktop", "cycle_commit_to_bets_open", "no-win"),
        "shortest no-win cycle",
    );
    within(
        4150.0 + 3844.0,
        band("desktop", "cycle_commit_to_bets_open", "no-win"),
        "longest no-win cycle",
    );
    within(
        3550.0 + 4181.0,
        band("desktop", "cycle_commit_to_bets_open", "win"),
        "shortest win cycle",
    );
    // The latest Result plus the win hold is 8331 ms, 43 ms past the widened win cycle
    // (8288): both decided offsets lie in their own bands but the reference's were not
    // additive. Kept as decided (CR-06 Comments); bounded here so it cannot grow.
    let (_, win_cycle_max) = band("desktop", "cycle_commit_to_bets_open", "win");
    assert!(4150.0 + 4181.0 - win_cycle_max <= 50.0, "longest win cycle");
}

#[test]
fn the_result_offset_lies_in_its_window_for_many_intents_and_is_stable_for_one() {
    let mut seen = BTreeSet::new();
    for n in 0..2000 {
        let intent = format!("intent-{n}");
        let offset = cadence::result_offset_ms(&intent);
        assert!((3550..=4150).contains(&offset), "{intent}: {offset}");
        assert_eq!(
            offset,
            cadence::result_offset_ms(&intent),
            "{intent} is stable"
        );
        seen.insert(offset);
    }
    // Spread across the window, not one value.
    assert!(seen.len() > 400, "only {} distinct offsets", seen.len());
    assert!(seen.iter().any(|o| *o < 3700) && seen.iter().any(|o| *o > 4000));
}

fn wallet() -> Wallet {
    let mut economy =
        Economy::genesis(ScriptedClock::at(UnixTime(0))).unwrap_or_else(|e| unreachable!("{e:?}"));
    let player = economy.player();
    economy
        .deposit(player, Cents(100_000), TransferSource::External)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    Wallet::new(economy)
}

/// A Pass line of 5.00 rolled once with `dice`: each step's name and offset from the Commit.
fn pass_roll(dice: [u8; 2], intent: &str) -> (Vec<(&'static str, u64)>, i64) {
    let mut table = CrapsTable::new(wallet());
    for command in [
        GameCommand::SelectChip { value: 500 },
        GameCommand::Place {
            target: "craps.pass".into(),
            chips: 1,
        },
    ] {
        table
            .command(&command)
            .unwrap_or_else(|r| unreachable!("{command:?}: {r:?}"));
    }
    let Rolled::Drawn(report) = table.roll(|| dice) else {
        unreachable!("not drawn")
    };
    let paced = report
        .paced(intent)
        .into_iter()
        .map(|p| (p.step.kind(), p.offset_ms))
        .collect();
    (paced, report.last_net)
}

fn expected(result: u64, bets_open: u64, settled: usize) -> Vec<(&'static str, u64)> {
    let mut out = vec![("accepted", 0), ("outcome", result)];
    out.extend(std::iter::repeat_n(("settled", result), settled));
    out.extend([
        ("credited", result),
        ("game_state", result),
        ("carried", result + bets_open),
    ]);
    out
}

#[test]
fn a_net_win_holds_bets_closed_4181_ms_after_the_result() {
    let intent = "7f3a-natural";
    let result = cadence::result_offset_ms(intent);
    // 4 + 3, a natural: the Pass wins even money.
    let (paced, net) = pass_roll([4, 3], intent);
    assert_eq!(net, 500);
    assert_eq!(paced, expected(result, 4181, 1));
}

#[test]
fn a_roll_without_a_net_win_opens_bets_3844_ms_after_the_result() {
    let intent = "7f3a-craps";
    let result = cadence::result_offset_ms(intent);
    // 1 + 1, craps on the come-out: the Pass loses.
    let (paced, net) = pass_roll([1, 1], intent);
    assert_eq!(net, -500);
    assert_eq!(paced, expected(result, 3844, 1));
    // A point set settles nothing and has no net win: bets open at the shorter hold.
    let (paced, net) = pass_roll([3, 3], intent);
    assert_eq!(net, 0);
    assert_eq!(paced, expected(result, 3844, 0));
}

#[test]
fn the_same_intent_is_stamped_the_same_on_two_tables() {
    assert_eq!(pass_roll([4, 3], "same"), pass_roll([4, 3], "same"));
}

// ---- At the Table Server's core: what a session is served and stamped. ----

use craps_terminal::economy::clock::ScriptedClock as Clock;
use edge_table_server::{
    backend::local::LocalLedger,
    game::GameRegistry,
    server::{Command, Identity, TableServer},
    transcript,
};

fn server(seed: u8) -> TableServer {
    server_on(seed, &Clock::at(UnixTime(1_792_000_000)))
}

fn server_on(seed: u8, clock: &Clock) -> TableServer {
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: edge_table_server::backend::local::DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    )
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

#[test]
fn the_opened_table_serves_crapss_cadence_table() {
    let mut s = server(3);
    let opened = run(
        &mut s,
        Command::OpenTable {
            game: "craps".into(),
        },
    );
    let cadence = &opened["state"]["table"]["cadence"];
    assert_eq!(cadence, &cadence::table(), "{opened}");
    // Read independently: the served desktop Result band is the capture's.
    let result = cadence["rates"]["normal"]["local"]["stamps"]["result"].clone();
    assert_eq!(result["min"], 3550, "{result}");
    assert_eq!(result["max"], 4150, "{result}");
}

fn events_of<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == kind)
        .collect()
}

/// Rolls a Pass line and the Field until both branches of bets open were served; returns
/// the server for its transcript.
fn served_rolls(seed: u8) -> (TableServer, BTreeSet<&'static str>) {
    let mut s = server(seed);
    run(
        &mut s,
        Command::OpenTable {
            game: "craps".into(),
        },
    );
    run(&mut s, Command::SelectChip { value: 500 });
    let mut seen = BTreeSet::new();
    for _ in 0..40 {
        if !s.snapshot().book.contains_key("craps.pass") {
            run(
                &mut s,
                Command::Place {
                    target: "craps.pass".into(),
                    chips: 1,
                },
            );
        }
        if !s.snapshot().book.contains_key("craps.field") {
            run(
                &mut s,
                Command::Place {
                    target: "craps.field".into(),
                    chips: 1,
                },
            );
        }
        let reply = run(&mut s, Command::Commit { quote_id: None });
        assert!(reply["ok"].is_object(), "{reply}");
        let committed = events_of(&reply, "committed");
        let at = committed[0]["at"]
            .as_u64()
            .unwrap_or_else(|| unreachable!("{reply}"));
        let intent = committed[0]["intent"].to_string();
        // Independent of the module: the window and holds are the ticket's numbers.
        let result = at + cadence::result_offset_ms(&intent);
        assert!((at + 3550..=at + 4150).contains(&result));
        for kind in ["outcome_determined", "game_state", "credited"] {
            let stamped = events_of(&reply, kind);
            assert_eq!(stamped.len(), 1, "{kind}: {reply}");
            assert_eq!(stamped[0]["reveal_at"], result, "{kind}: {reply}");
        }
        // Every book the roll settles is stamped at the same Result (CR-18).
        let settled = events_of(&reply, "settled");
        assert!(!settled.is_empty(), "{reply}");
        for e in settled {
            assert_eq!(e["reveal_at"], result, "settled: {reply}");
        }
        let net: i64 = events_of(&reply, "settled")
            .iter()
            .map(|e| e["net"].as_i64().unwrap_or_default())
            .sum();
        let (branch, hold) = if net > 0 {
            ("win", 4181)
        } else {
            ("no_win", 3844)
        };
        let carry: Vec<_> = events_of(&reply, "book_changed")
            .into_iter()
            .filter(|e| e["command"] == "carry")
            .collect();
        if let [carry] = carry.as_slice() {
            assert_eq!(carry["reveal_at"], result + hold, "{branch}: {reply}");
            seen.insert(branch);
        }
        if seen.len() == 2 {
            break;
        }
    }
    (s, seen)
}

#[test]
fn a_served_roll_is_stamped_from_its_intent_at_the_commit_for_a_win_and_a_no_win() {
    let (_, seen) = served_rolls(5);
    assert_eq!(seen, BTreeSet::from(["no_win", "win"]));
}

fn has_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map.contains_key(key) || map.values().any(|v| has_key(v, key)),
        Value::Array(items) => items.iter().any(|v| has_key(v, key)),
        _ => false,
    }
}

#[test]
fn the_canonical_journal_drops_the_stamps_and_a_transcript_replays_unchanged() {
    let (served, _) = served_rolls(5);
    let records = served.transcript().to_vec();
    let carried_stamp = records.iter().flat_map(|r| &r.events).any(|e| {
        let e = serde_json::to_value(e).unwrap_or_default();
        e["kind"] == "book_changed" && e["command"] == "carry" && e["reveal_at"].is_u64()
    });
    assert!(carried_stamp, "the served stream stamps the carry");
    let settled_stamp = records.iter().flat_map(|r| &r.events).any(|e| {
        let e = serde_json::to_value(e).unwrap_or_default();
        (e["kind"] == "settled" || e["kind"] == "credited") && e["reveal_at"].is_u64()
    });
    assert!(
        settled_stamp,
        "the served stream stamps settlement and credit"
    );
    let canonical = transcript::canonical_journal(&records);
    assert!(!has_key(&Value::Array(canonical.clone()), "reveal_at"));

    let clock = Clock::at(UnixTime(1_792_000_000));
    let mut replayed = server_on(5, &clock);
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(
        transcript::canonical_journal(replayed.transcript()),
        canonical
    );
    assert_eq!(
        serde_json::to_value(replayed.snapshot()).unwrap_or_default(),
        serde_json::to_value(served.snapshot()).unwrap_or_default()
    );
}
