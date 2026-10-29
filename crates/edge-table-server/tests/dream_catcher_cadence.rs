//! DC-01, the Lantern Wheel's Normal cadence as assertions (grill Q65–Q66, F6; ADR DC-0003):
//! every beat the module serves lies inside its measured band of
//! `games/dream-catcher/validation/cadence-bands.json` (profile `normal`, desktop and portrait
//! rows), widened only by the row's own tolerance; and every committed round's Result lies in
//! the stop band plus one chain term per bonus stop. The bands file is read here, never
//! copied, so a re-measured band re-checks every served beat. Widening a band is not allowed.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const BANDS: &str = include_str!("../../../games/dream-catcher/validation/cadence-bands.json");

fn bands() -> Value {
    serde_json::from_str(BANDS).unwrap_or_else(|e| unreachable!("bands: {e}"))
}

/// The row of `beat` in the `normal` profile's `device` rows.
fn row(device: &str, beat: &str) -> Value {
    bands()["profiles"]["normal"][device]["beats"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["beat"] == beat))
        .cloned()
        .unwrap_or_else(|| unreachable!("no {device} row {beat}"))
}

fn ms(seconds: &Value) -> f64 {
    seconds
        .as_f64()
        .unwrap_or_else(|| unreachable!("not seconds: {seconds}"))
        * 1000.0
}

/// A served value (seconds) lies in the row's `[min − tol, max + tol]` (ms). A row seen
/// once has no width: it is the sample ± (tolerance + 10%), the one widening Q66 allows,
/// because the capture ran on a loaded machine (REA §1, "Capture quality").
fn assert_in(device: &str, beat: &str, served: &Value) {
    let row = row(device, beat);
    let observed = &row["observed"];
    let tol = row["tolerance_ms"].as_f64().unwrap_or_default();
    let (min, max) = (
        observed["min"].as_f64().unwrap_or_default(),
        observed["max"].as_f64().unwrap_or_default(),
    );
    let slack = if observed["n"] == 1 {
        tol + 0.1 * min.abs()
    } else {
        tol
    };
    let value = ms(served);
    assert!(
        (min - slack..=max + slack).contains(&value),
        "{device} {beat}: served {value} ms outside {min}–{max} ± {slack}"
    );
}

/// A served value equals the reference bundle's configured value (ms) where it states one.
fn assert_configured(device: &str, beat: &str, served: &Value) {
    let configured = row(device, beat)["configured"]
        .as_f64()
        .unwrap_or_else(|| unreachable!("{beat} has no configured value"));
    assert!(
        (ms(served) - configured).abs() < 0.5,
        "{device} {beat}: {served} vs {configured} ms"
    );
}

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [0x2a; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    )
}

fn cadence(server: &mut TableServer) -> Value {
    let opened = server
        .execute(
            "t",
            Command::OpenTable {
                game: "dream-catcher".into(),
            },
        )
        .to_json();
    opened["state"]["table"]["cadence"].clone()
}

#[test]
fn the_cadence_names_its_source_and_maps_normal_and_turbo() {
    let cadence = cadence(&mut server());
    let source = &cadence["source"];
    assert_eq!(
        source["table"],
        "games/dream-catcher/validation/cadence-bands.json"
    );
    assert_eq!(source["profiles"]["normal"], "normal");
    assert_eq!(source["profiles"]["turbo"], "fast");
    assert_eq!(cadence["units"], "seconds");
    assert_eq!(cadence["rates"]["normal"]["local"]["hurry"], true);
    assert_eq!(cadence["rates"]["turbo"]["local"]["pending"], "DC-08");
}

#[test]
fn every_served_normal_desktop_beat_lies_in_its_measured_band() {
    let cadence = cadence(&mut server());
    let d = &cadence["rates"]["normal"]["local"]["desktop"];
    let device = "desktop";
    assert_in(device, "cam_to_wheel_start", &d["push_in"]["at"]);
    assert_in(device, "cam_to_wheel_duration", &d["push_in"]["duration"]);
    assert_configured(device, "cam_to_wheel_duration", &d["push_in"]["duration"]);
    assert_in(device, "grid_out_start", &d["board_drop"]["at"]);
    assert_in(device, "grid_out_end", &d["board_drop"]["end"]);
    assert_in(device, "stop", &d["stop"]["min"]);
    assert_in(device, "stop", &d["stop"]["max"]);
    assert_in(device, "cam_to_overview_start", &d["pull_back"]["at"]);
    assert_in(
        device,
        "cam_to_overview_duration",
        &d["pull_back"]["duration"],
    );
    assert_configured(
        device,
        "cam_to_overview_duration",
        &d["pull_back"]["duration"],
    );
    assert_in(device, "rebet", &d["bets_open"]);
    assert_configured(device, "rebet", &d["bets_open"]);
    assert_in(device, "win_on", &d["win_in"]);
    assert_in(device, "win_visible", &d["win_hold"]);
    assert_in(device, "win_off", &d["result_clear"]["win"]);
    assert_in(device, "grid_back_start", &d["board_return"]["at"]);
    assert_in(device, "grid_back_end", &d["board_return"]["end"]);
    assert_in(device, "mult_timer_on", &d["ring_on"]);
    assert_configured(device, "mult_countdown", &d["countdown"]);
    assert_in(device, "mult_respin", &d["respin_after_stop"]);
    assert_in(device, "mult_second_spin", &d["continuation_stop"]);
    // The chain terms are the measured stop to stop, 12,460.5 ms, within its single sample.
    let chain = serde_json::json!(
        d["respin_after_stop"].as_f64().unwrap_or_default()
            + d["continuation_stop"].as_f64().unwrap_or_default()
    );
    assert_in(device, "mult_stop_to_stop", &chain);
    // The camera's move to the multiply overview has no band row: its start is the one
    // observed Normal chain's (cam move at 6,972.2 ms after a stop at 6,567.5 ms), its
    // duration the bundle's configured `FocusOnMultiplyOverView` 1.2 s.
    let round = bands()["multiplier_rounds"]
        .as_array()
        .and_then(|r| r.iter().find(|r| r["session"] == "desktop-normal-c2"))
        .cloned()
        .unwrap_or_default();
    let observed_at = round["cam_moves"][1][0].as_f64().unwrap_or_default()
        - round["stops_ms_from_commit"][0]
            .as_f64()
            .unwrap_or_default();
    let at = ms(&d["multiply_overview"]["at"]);
    assert!(
        (at - observed_at).abs() <= 100.0 + 0.1 * observed_at,
        "{at} vs {observed_at}"
    );
    assert_eq!(d["multiply_overview"]["duration"], 1.2);
    // No measured row for the chips' return or a losing round's clear (REA §2, grill Q62):
    // they keep their order between the bets reopening and the win message leaving.
    let bets_open = d["bets_open"].as_f64().unwrap_or_default();
    let chips_home = d["chips_home"].as_f64().unwrap_or_default();
    let win_clear = d["result_clear"]["win"].as_f64().unwrap_or_default();
    let loss_clear = d["result_clear"]["loss"].as_f64().unwrap_or_default();
    assert!(bets_open < chips_home && chips_home < win_clear, "{d}");
    assert!(bets_open < loss_clear && loss_clear < win_clear, "{d}");
}

#[test]
fn every_served_normal_portrait_beat_lies_in_its_measured_band() {
    let cadence = cadence(&mut server());
    let p = &cadence["rates"]["normal"]["local"]["portrait"];
    let device = "portrait";
    assert_in(device, "grid_out_start", &p["board_drop"]["at"]);
    assert_in(device, "grid_out_end", &p["board_drop"]["end"]);
    assert_in(device, "rebet", &p["bets_open"]);
    assert_in(device, "win_on", &p["win_in"]);
    assert_in(device, "win_visible", &p["win_hold"]);
    assert_in(device, "win_off", &p["result_clear"]["win"]);
    assert_in(device, "grid_back_start", &p["board_return"]["at"]);
    assert_in(device, "grid_back_end", &p["board_return"]["end"]);
    assert_in(device, "mult_timer_on", &p["ring_on"]);
    assert_configured(device, "mult_countdown", &p["countdown"]);
    assert_in(device, "mult_respin", &p["respin_after_stop"]);
    assert_in(device, "mult_second_spin", &p["continuation_stop"]);
    // The phone's camera was not measured (REA §3.4): configured values only.
    assert_eq!(p["push_in"]["duration"], 3.0);
    assert_eq!(p["pull_back"]["duration"], 1.55);
    assert_eq!(p["multiply_overview"]["duration"], 0.8);
}

#[test]
fn every_committed_rounds_result_lies_in_the_stop_band_plus_its_chain_terms() {
    let mut server = server();
    cadence(&mut server);
    server.execute("t", Command::SelectChip { value: 10 });
    let stop = row("desktop", "stop");
    let tol = stop["tolerance_ms"].as_f64().unwrap_or_default();
    let (min, max) = (
        stop["observed"]["min"].as_f64().unwrap_or_default() - tol,
        stop["observed"]["max"].as_f64().unwrap_or_default() + tol,
    );
    // Each chain term is a single sample: ± (50 ms + 10%) each (grill Q66).
    let respin = row("desktop", "mult_respin")["observed"]["min"]
        .as_f64()
        .unwrap_or_default();
    let second = row("desktop", "mult_second_spin")["observed"]["min"]
        .as_f64()
        .unwrap_or_default();
    let mut chains = 0;
    for _ in 0..12 {
        server.execute(
            "t",
            Command::Place {
                target: "two".into(),
                chips: 1,
            },
        );
        let reply = server
            .execute("t", Command::Commit { quote_id: None })
            .to_json();
        let events = reply["events"].as_array().cloned().unwrap_or_default();
        let at = events[0]["at"].as_f64().unwrap_or_default();
        let reveal_at = events[2]["reveal_at"].as_f64().unwrap_or_default();
        let k = events[2]["outcome"]["spins"].as_array().map_or(1, Vec::len) - 1;
        chains += usize::from(k > 0);
        #[expect(clippy::cast_precision_loss, reason = "a handful of bonus stops")]
        let k = k as f64;
        let low = min + k * ((respin - 50.0) * 0.9 + (second - 50.0) * 0.9);
        let high = max + k * ((respin + 50.0) * 1.1 + (second + 50.0) * 1.1);
        let offset = reveal_at - at;
        assert!(
            (low..=high).contains(&offset),
            "{offset} ms for {k} bonus stops"
        );
    }
    assert!(chains > 0, "the development seed's ninth round is a chain");
}

#[test]
fn the_table_has_normal_only_until_turbo_arrives() {
    let mut server = server();
    cadence(&mut server);
    let turbo = server
        .execute(
            "t",
            Command::SetRate {
                rate: edge_table_server::protocol::Rate::Turbo,
            },
        )
        .to_json();
    assert!(
        turbo.get("refused").is_some(),
        "Turbo arrives with DC-08: {turbo}"
    );
}
