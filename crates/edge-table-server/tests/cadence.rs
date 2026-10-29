//! American Roulette's cadence table and `reveal_at` stamps (CM-46, CM-47): the Normal and
//! Turbo timings the table publishes fall inside CM-36's frozen ranges for the reference's
//! Normal and Fast profiles (each row's [min − tol, max + tol]), are labelled with the capture
//! they come from, and every committed round is stamped with the server-clock time its Result
//! is revealed, chosen inside the measured Result range of the Playback Rate it was committed
//! at, from the round's public identifier alone.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    protocol::Rate,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;
use std::collections::BTreeSet;

const CM36: &str =
    include_str!("../../../games/american-roulette/validation/cm36-rea-baseline/cadence.json");

fn cm36() -> Value {
    serde_json::from_str(CM36).unwrap_or_else(|e| unreachable!("cadence.json: {e}"))
}

/// One Playback Rate with a cadence, and the CM-36 profile it reproduces.
#[derive(Clone, Copy)]
struct Profile {
    rate: Rate,
    name: &'static str,
    cm36: &'static str,
}

const RATES: [Profile; 2] = [
    Profile {
        rate: Rate::Normal,
        name: "normal",
        cm36: "normal",
    },
    Profile {
        rate: Rate::Turbo,
        name: "turbo",
        cm36: "fast",
    },
];

impl Profile {
    /// CM-36's row `beat` for `device` in this profile, widened by its tolerance, in seconds.
    fn band(self, device: &str, beat: &str) -> (f64, f64) {
        let table = cm36();
        let rows = table["profiles"][self.cm36][device]["beats"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let row = rows
            .iter()
            .find(|row| row["beat"] == beat)
            .unwrap_or_else(|| unreachable!("no CM-36 row {}/{device}/{beat}", self.cm36));
        let number = |v: &Value| v.as_f64().unwrap_or_else(|| unreachable!("{v}"));
        let tol = number(&row["tolerance_ms"]);
        (
            (number(&row["observed"]["min"]) - tol) / 1000.0,
            (number(&row["observed"]["max"]) + tol) / 1000.0,
        )
    }

    /// The served local-ledger beat at `path` for this rate, in seconds.
    fn s(self, path: &[&str]) -> f64 {
        let cadence = served();
        let mut v = &cadence["rates"][self.name]["local"];
        for key in path {
            v = &v[*key];
        }
        v.as_f64().unwrap_or_else(|| {
            unreachable!("{}.{} is not a number: {v}", self.name, path.join("."))
        })
    }
}

fn within(value: f64, (lo, hi): (f64, f64), what: &str) {
    assert!(
        value >= lo - 1e-9 && value <= hi + 1e-9,
        "{what}: {value} s outside CM-36's [{lo}, {hi}]"
    );
}

fn server(seed: u8) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [seed; 32])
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
    server.execute(
        "test",
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    server
}

/// The served cadence table.
fn served() -> Value {
    server(3)
        .snapshot()
        .table
        .as_ref()
        .map(|t| t.cadence.clone())
        .unwrap_or_default()
}

#[test]
fn the_cadence_is_labelled_with_its_capture() {
    let cadence = served();
    let source = &cadence["source"];
    assert_eq!(source["campaign"], "CM-36");
    assert_eq!(
        source["table"],
        "games/american-roulette/validation/cm36-rea-baseline/cadence.json"
    );
    for p in RATES {
        assert_eq!(
            source["profiles"][p.name], p.cm36,
            "{} is CM-36's {}",
            p.name, p.cm36
        );
        let devices = &source["devices"][p.name];
        assert!(
            devices["desktop"]
                .as_str()
                .is_some_and(|d| d.contains(&format!("desktop-{}-c1", p.cm36))),
            "{}: {devices}",
            p.name
        );
        assert!(
            devices["ball"]
                .as_str()
                .is_some_and(|d| d.contains("portrait")),
            "{devices}"
        );
    }
    // Ultra has no cadence of its own until CM-51; the table says so.
    assert!(cadence["rates"]["ultra"]["local"]["pending"].is_string());
}

#[test]
fn the_reveal_to_the_result_is_cm36s_measured_reference_at_each_rate() {
    for p in RATES {
        let (s, band) = (|path: &[&str]| p.s(path), |d: &str, b: &str| p.band(d, b));
        within(
            s(&["camera_to_wheel", "at"]),
            band("desktop", "cam_to_wheel_start"),
            "camera to wheel",
        );
        within(
            s(&["camera_to_wheel", "duration"]),
            band("desktop", "cam_to_wheel_duration"),
            "camera to wheel duration",
        );
        within(
            s(&["camera_to_wheel", "at"]) + s(&["camera_to_wheel", "duration"]),
            band("desktop", "cam_to_wheel_end"),
            "camera at the wheel",
        );
        within(
            s(&["launch"]),
            band("desktop", "ball_roll_sound_start"),
            "launch",
        );
        within(
            s(&["result", "min"]),
            band("desktop", "result"),
            "earliest Result",
        );
        within(
            s(&["result", "max"]),
            band("desktop", "result"),
            "latest Result",
        );
    }
}

#[test]
fn the_portrait_camera_to_the_wheel_is_cm36s_phone_reference_at_each_rate() {
    for p in RATES {
        let (s, band) = (|path: &[&str]| p.s(path), |d: &str, b: &str| p.band(d, b));
        within(
            s(&["camera_to_wheel_portrait", "at"]),
            band("portrait", "cam_to_wheel_start"),
            "portrait camera to wheel",
        );
        within(
            s(&["camera_to_wheel_portrait", "duration"]),
            band("portrait", "cam_to_wheel_duration"),
            "portrait camera to wheel duration",
        );
        within(
            s(&["camera_to_wheel_portrait", "at"]) + s(&["camera_to_wheel_portrait", "duration"]),
            band("portrait", "cam_to_wheel_end"),
            "portrait camera at the wheel",
        );
    }
    // The phone's Turbo move is the reference's 0.99 s, shorter than Normal's 1.51 s; the
    // desktop's is 1.78 s at both rates.
    let turbo = RATES[1].s(&["camera_to_wheel_portrait", "duration"]);
    let normal = RATES[0].s(&["camera_to_wheel_portrait", "duration"]);
    assert!((turbo - 0.99).abs() < 0.011, "{turbo}");
    assert!((normal - 1.51).abs() < 0.011, "{normal}");
    assert!((RATES[1].s(&["camera_to_wheel", "duration"]) - 1.78).abs() < 0.011);
}

#[test]
fn the_result_collection_and_rebet_window_are_cm36s_measured_reference_at_each_rate() {
    for p in RATES {
        let (s, band) = (|path: &[&str]| p.s(path), |d: &str, b: &str| p.band(d, b));
        within(s(&["credit"]), band("desktop", "credit"), "credit");
        within(
            s(&["tile", "in"]),
            band("desktop", "tile_in_start"),
            "tile in",
        );
        within(
            s(&["tile", "in_duration"]),
            band("desktop", "tile_in_duration"),
            "tile rise",
        );
        within(
            s(&["tile", "out_duration"]),
            band("desktop", "tile_out_duration"),
            "tile out",
        );
        within(
            s(&["losing_chips", "at"]),
            band("desktop", "losing_chip_fade_start"),
            "losing fade",
        );
        within(
            s(&["losing_chips", "at"]) + s(&["losing_chips", "duration"]),
            band("desktop", "losing_chip_fade_end"),
            "losing fade end",
        );
        within(
            s(&["winning_chips_collected"]),
            band("desktop", "winning_chips_removed"),
            "collection",
        );
        within(
            s(&["rebet_pills", "in"]),
            band("desktop", "rebet_pills_in_start"),
            "pills in",
        );
        within(
            s(&["rebet_pills", "in_duration"]),
            band("desktop", "rebet_pills_in_duration"),
            "pills rise",
        );
        within(
            s(&["rebet_pills", "out"]),
            band("desktop", "rebet_pills_out_start"),
            "pills out",
        );
        within(
            s(&["rebet_pills", "out"]) + s(&["rebet_pills", "out_duration"]),
            band("desktop", "rebet_pills_out_end"),
            "pills gone",
        );
        within(
            s(&["rebet_pills", "out"])
                - s(&["rebet_pills", "in"])
                - s(&["rebet_pills", "in_duration"]),
            band("desktop", "rebet_pills_hold"),
            "pills hold",
        );
    }
    // The rebet window's pills: 4 s at Normal, 3 s at Turbo (spec "Gestures").
    assert!((RATES[0].s(&["rebet_pills", "out"]) - 4.0).abs() < 0.05);
    assert!((RATES[1].s(&["rebet_pills", "out"]) - 3.0).abs() < 0.05);
}

#[test]
fn the_return_and_bets_open_are_cm36s_measured_reference_at_each_rate() {
    for p in RATES {
        let (s, band) = (|path: &[&str]| p.s(path), |d: &str, b: &str| p.band(d, b));
        for (branch, start, duration, tile, open) in [
            (
                "win",
                "leave_wheel_start_win",
                "leave_wheel_duration_win",
                "tile_out_start_win",
                "bets_open_win",
            ),
            (
                "loss",
                "leave_wheel_start_loss",
                "leave_wheel_duration_loss",
                "tile_out_start_loss",
                "bets_open_loss",
            ),
        ] {
            within(
                s(&["camera_to_grid", branch, "at"]),
                band("desktop", start),
                start,
            );
            within(
                s(&["camera_to_grid", branch, "duration"]),
                band("desktop", duration),
                duration,
            );
            within(s(&["tile", "out", branch]), band("desktop", tile), tile);
            within(s(&["bets_open", branch]), band("desktop", open), open);
            within(
                s(&["tile", "out", branch]) + s(&["tile", "out_duration"]),
                band("desktop", open),
                "the tile is gone at Bets open",
            );
            // The cycle, from Commit to Bets open, at the earliest and the latest Result.
            let cycle = if branch == "win" {
                "cycle_win"
            } else {
                "cycle_loss"
            };
            let (lo, hi) = band("desktop", cycle);
            assert!(
                s(&["result", "min"]) + s(&["bets_open", branch]) >= lo,
                "{} {cycle} too short",
                p.name
            );
            assert!(
                s(&["result", "max"]) + s(&["bets_open", branch]) <= hi,
                "{} {cycle} too long",
                p.name
            );
        }
    }
}

#[test]
fn the_balls_beats_are_cm36s_measured_reference_at_each_rate() {
    for p in RATES {
        let (s, band) = (|path: &[&str]| p.s(path), |d: &str, b: &str| p.band(d, b));
        // The ball's beats are measured on the phone's top-down wheel (the desktop view
        // occludes the track): it reaches the pocket ring a measured time before Result and
        // leaves the track within the measured window whatever the Result.
        let ring = (
            s(&["ball", "ring_before_result", "min"]),
            s(&["ball", "ring_before_result", "max"]),
        );
        within(
            ring.0,
            band("portrait", "ball_settled_to_result"),
            "ring entry before Result (latest)",
        );
        within(
            ring.1,
            band("portrait", "ball_settled_to_result"),
            "ring entry before Result (earliest)",
        );
        let descent = (
            s(&["ball", "descent", "min"]),
            s(&["ball", "descent", "max"]),
        );
        let leaves = band("portrait", "ball_leaves_track");
        let settles = band("portrait", "ball_settled_in_pocket");
        for result in [s(&["result", "min"]), s(&["result", "max"])] {
            for lead in [ring.0, ring.1] {
                within(result - lead, settles, "ring entry");
                // Some descent in the published range leaves the track in the measured window.
                let (earliest, latest) = (result - lead - descent.1, result - lead - descent.0);
                let window = (
                    s(&["ball", "leave_track", "min"]),
                    s(&["ball", "leave_track", "max"]),
                );
                assert!(
                    latest >= window.0 && earliest <= window.1 && latest >= leaves.0 && earliest <= leaves.1,
                    "{}: no descent leaves the track in [{}, {}] for Result {result} s, ring lead {lead} s",
                    p.name,
                    leaves.0,
                    leaves.1
                );
            }
        }
        within(
            s(&["ball", "leave_track", "min"]),
            leaves,
            "leave window opens",
        );
        within(
            s(&["ball", "leave_track", "max"]),
            leaves,
            "leave window closes",
        );
        within(
            s(&["ball", "rest_before_result", "min"]),
            band("portrait", "last_impact_sound_to_result"),
            "rest",
        );
        within(
            s(&["ball", "rest_before_result", "max"]),
            band("portrait", "last_impact_sound_to_result"),
            "rest",
        );
        // The orbit's shape: revolutions from launch, the speed as it leaves the track and
        // the track's decay, inside CM-36's measured motion for the profile.
        let motion = &cm36()["profiles"][p.cm36]["portrait"]["motion"];
        let stat = |key: &str| {
            let n = |k: &str| {
                motion[key][k]
                    .as_f64()
                    .unwrap_or_else(|| unreachable!("{key}.{k}"))
            };
            (n("min"), n("max"))
        };
        for (path, key) in [
            ("revolutions", "ball_revs_on_track_from_launch_est"),
            ("speed_at_leave", "ball_w_at_leave"),
            ("decay", "ball_track_decay_per_s"),
        ] {
            within(s(&["ball", path, "min"]), stat(key), path);
            within(s(&["ball", path, "max"]), stat(key), path);
        }
    }
}

/// The Result's offset from the Commit, in seconds, of the next spin on `server`.
fn spin(server: &mut TableServer) -> (f64, String) {
    server.execute(
        "test",
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    let reply = server
        .execute("test", Command::Commit { quote_id: None })
        .to_json();
    let events = reply["events"].as_array().cloned().unwrap_or_default();
    let find = |kind: &str| {
        events
            .iter()
            .find(|e| e["kind"] == kind)
            .cloned()
            .unwrap_or_else(|| unreachable!("no {kind} in {reply}"))
    };
    let at = find("committed")["at"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("committed.at"));
    let reveal = find("outcome_determined")["reveal_at"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("outcome_determined.reveal_at"));
    let book = find("accepted")["book_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(reveal >= at);
    #[expect(clippy::cast_precision_loss, reason = "milliseconds of one round")]
    let offset = (reveal - at) as f64 / 1000.0;
    (offset, book)
}

#[test]
fn every_round_is_stamped_with_its_reveal_inside_the_measured_result_range() {
    for p in RATES {
        let (lo, hi) = p.band("desktop", "result");
        let mut first = server(3);
        first.execute("test", Command::SetRate { rate: p.rate });
        let mut offsets = Vec::new();
        for _ in 0..12 {
            let (offset, _) = spin(&mut first);
            within(offset, (lo, hi), "reveal_at after commit");
            within(
                offset,
                (p.s(&["result", "min"]), p.s(&["result", "max"])),
                "published window",
            );
            offsets.push(offset);
        }
        let distinct: BTreeSet<String> = offsets.iter().map(|o| format!("{o:.3}")).collect();
        assert!(
            distinct.len() > 6,
            "the Result varies from round to round: {offsets:?}"
        );

        // The offset is a function of the round's public identifier and the rate only: the
        // same book IDs on another ledger with another seed (other pockets) reveal at the
        // same offsets.
        let mut second = server(9);
        second.execute("test", Command::SetRate { rate: p.rate });
        for expected in &offsets {
            let (offset, _) = spin(&mut second);
            assert!((offset - expected).abs() < 0.0015, "{offset} != {expected}");
        }
    }
}

#[test]
fn the_browsers_test_fixture_is_the_served_table() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../web/src/games/american-roulette/fixtures/cadence.json"
    ))
    .unwrap_or_else(|e| unreachable!("fixture: {e}"));
    assert_eq!(
        served(),
        fixture,
        "web/src/games/american-roulette/fixtures/cadence.json drifted"
    );
}
