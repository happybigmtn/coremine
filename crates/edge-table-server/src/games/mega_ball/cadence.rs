//! Gilt Ball's cadence (MB-05, MB-40; spec "Cadence (server)", grill Q82–Q90, F10, F23, F27):
//! the reference's Normal and Fast beats served in `TableInfo.cadence` as EDGE's Normal and
//! Turbo under EDGE's beat names, EDGE's two adaptations beside them, and the Result offset of
//! a draw committed at either rate.
//!
//! The served shape is the shell's (`cadence.rates[rate][backend]`, as American Roulette's):
//! each rate's entry for the table's backend holds the three layouts' rows, which share their
//! timings (the fixture's `device_note`: only camera poses differ).
//!
//! Every reference figure is read from the baseline fixtures, embedded at build time; none is
//! written here. The fixture's row names and reference strings stay in this file: what is served
//! carries only EDGE's names, the fixture's repository path and its date.
use crate::protocol::Rate;
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

/// The baseline's repository path, served as the cadence's source.
const BANDS_PATH: &str = "games/mega-ball/validation/rea-baseline/cadence-bands.json";
const BANDS: &str =
    include_str!("../../../../../games/mega-ball/validation/rea-baseline/cadence-bands.json");
const FACTS: &str =
    include_str!("../../../../../games/mega-ball/validation/rea-baseline/bundle-facts.json");

/// EDGE's timed rates in the control's order, each with the fixture profile it plays: Normal
/// is the reference's Normal and Turbo its Fast (grill F10). Ultra (MB-14) is not timed.
const PROFILES: [(Rate, &str); 2] = [(Rate::Normal, "normal"), (Rate::Turbo, "fast")];
/// The layouts that share the timings (the fixture's `device_note`: only camera poses differ).
const DEVICES: [&str; 3] = ["desktop", "small", "portrait"];

/// One served beat: EDGE's name, the fixture row it reads, what it is timed from (in EDGE's
/// words), and the gilt counts it occurs in.
struct Beat {
    edge: &'static str,
    row: &'static str,
    anchor: &'static str,
    gilt: &'static [u8],
}

const ANY: &[u8] = &[1, 2];
const TWO: &[u8] = &[2];

/// The spec's normative table, EDGE beat → fixture row (spec "Cadence (server)").
const BEATS: [Beat; 24] = [
    Beat {
        edge: "outcome_latency",
        row: "ws_game_result",
        anchor: "commit",
        gilt: ANY,
    },
    Beat {
        edge: "hud_aside",
        row: "panel_hidden",
        anchor: "commit",
        gilt: ANY,
    },
    Beat {
        edge: "first_ball",
        row: "ball_1",
        anchor: "commit",
        gilt: ANY,
    },
    Beat {
        edge: "camera_push_in",
        row: "camera_draw_duration",
        anchor: "draw_start",
        gilt: ANY,
    },
    Beat {
        edge: "ball_interval",
        row: "interval_balls_2_to_16",
        anchor: "previous_ball",
        gilt: ANY,
    },
    Beat {
        edge: "ball_interval_17",
        row: "interval_ball_17",
        anchor: "ball_16",
        gilt: ANY,
    },
    Beat {
        edge: "ball_interval_18",
        row: "interval_ball_18",
        anchor: "ball_17",
        gilt: ANY,
    },
    Beat {
        edge: "ball_interval_19",
        row: "interval_ball_19",
        anchor: "ball_18",
        gilt: ANY,
    },
    Beat {
        edge: "ball_interval_20",
        row: "interval_ball_20",
        anchor: "ball_19",
        gilt: ANY,
    },
    Beat {
        edge: "first_to_last_ball",
        row: "ball_1_to_ball_20",
        anchor: "first_ball",
        gilt: ANY,
    },
    Beat {
        edge: "last_ball_to_dial",
        row: "powerball_phase_after_last_ball",
        anchor: "last_ball",
        gilt: ANY,
    },
    Beat {
        edge: "camera_to_dial",
        row: "camera_mega_multiplier_duration",
        anchor: "dial_start",
        gilt: ANY,
    },
    Beat {
        edge: "dial_spin",
        row: "reel_spin",
        anchor: "dial_start",
        gilt: ANY,
    },
    Beat {
        edge: "last_ball_to_dial_landed",
        row: "counter_start_after_last_ball",
        anchor: "last_ball",
        gilt: ANY,
    },
    Beat {
        edge: "dial_landed_to_gilt_number",
        row: "counter_run",
        anchor: "dial_landed",
        gilt: ANY,
    },
    Beat {
        edge: "last_ball_to_gilt_number",
        row: "mega_number_after_last_ball",
        anchor: "last_ball",
        gilt: ANY,
    },
    Beat {
        edge: "gilt_to_second_dial_landed",
        row: "second_counter_after_first_number",
        anchor: "first_gilt_number",
        gilt: TWO,
    },
    Beat {
        edge: "gilt_to_second_gilt",
        row: "second_number_after_first_number",
        anchor: "first_gilt_number",
        gilt: TWO,
    },
    Beat {
        edge: "gilt_to_result",
        row: "result_tile_in_after_mega_number",
        anchor: "last_gilt_number",
        gilt: ANY,
    },
    Beat {
        edge: "result_fade",
        row: "result_tile_fade_in",
        anchor: "result_tile",
        gilt: ANY,
    },
    Beat {
        edge: "camera_home",
        row: "camera_resolve_duration",
        anchor: "result",
        gilt: ANY,
    },
    Beat {
        edge: "result_hold",
        row: "bets_reopen_after_result",
        anchor: "result_tile",
        gilt: ANY,
    },
    Beat {
        edge: "camera_settle",
        row: "camera_bets_opened",
        anchor: "bets_open",
        gilt: ANY,
    },
    // The fixture's row is the one-gilt round; a second gilt ball adds `gilt_to_second_gilt`.
    Beat {
        edge: "first_ball_to_bets_open",
        row: "ball_1_to_bets_open",
        anchor: "first_ball",
        gilt: &[1],
    },
];

/// EDGE's adapted values (grill F27; the reference's are unmeasured), in ms.
///
/// `rail_travel`: a ball's time from its release at the crown to its cup, so the plan releases
/// ball k at `arrive(k) − rail_travel`. Long enough that a roll reads, short enough that at most
/// three balls share the rail at the configured interval of balls 2–16 (`ball_draw_delays.
/// normal_ms[0]`; the spec's window is 400–1200 ms).
pub const RAIL_TRAVEL_MS: u64 = 750;
/// The facts' computation ceiling at the largest book (spec "Draw facts": 250 ms, release).
pub const FACTS_CEILING_MS: u64 = 250;
/// The HUD's bet controls stepping aside before the first ball rolls (EDGE's choice; the
/// reference's `panel_hidden` is unmeasured).
pub const HUD_ASIDE_MS: u64 = 450;
/// Headroom for a slow frame between the commit's reply and the plan's start.
pub const MARGIN_MS: u64 = 150;
/// PLAY → the first ball in its cup (1.6 s): the facts' ceiling, then the HUD stepping aside
/// while the first ball rolls the rail, with a frame's headroom. The reported result latency
/// (`ws_game_result`'s `reported.value_ms`) is a lower bound, and this sits above its top.
pub const PLAY_TO_FIRST_BALL_MS: u64 = FACTS_CEILING_MS + HUD_ASIDE_MS + RAIL_TRAVEL_MS + MARGIN_MS;

fn parse(text: &str, what: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|e| unreachable!("{what} is the baseline: {e}"))
}

/// The fixture profile `rate` plays, if the rate is timed.
fn profile(rate: Rate) -> Option<&'static str> {
    PROFILES.iter().find(|(r, _)| *r == rate).map(|(_, p)| *p)
}

/// Whether the cadence times `rate` (Normal and Turbo; Ultra is MB-14's).
#[must_use]
pub fn has_rate(rate: Rate) -> bool {
    profile(rate).is_some()
}

/// The baseline's rows of fixture profile `profile`.
fn rows(profile: &str) -> &'static [Value] {
    static ROWS: OnceLock<Value> = OnceLock::new();
    ROWS.get_or_init(|| parse(BANDS, "cadence-bands.json"))["profiles"][profile]["beats"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

fn row(profile: &str, name: &str) -> &'static Value {
    rows(profile)
        .iter()
        .find(|row| row["beat"] == name)
        .unwrap_or_else(|| unreachable!("the baseline has the {profile} row {name}"))
}

/// The baseline's bundle facts.
fn bundle() -> &'static Value {
    static FACTS_VALUE: OnceLock<Value> = OnceLock::new();
    FACTS_VALUE.get_or_init(|| parse(FACTS, "bundle-facts.json"))
}

fn ms(value: &Value) -> Option<u64> {
    value.as_u64()
}

/// A configured or derived row's band `(lo, hi)` in ms; `None` for reported and unmeasured rows.
fn band(row: &Value) -> Option<(u64, u64)> {
    match row["source"].as_str() {
        Some("configured") => ms(&row["configured_ms"]).map(|v| (v, v)),
        Some("derived") => Some((ms(&row["derived_ms"]["lo"])?, ms(&row["derived_ms"]["hi"])?)),
        _ => None,
    }
}

/// The band of EDGE beat `edge` (a configured or derived row) in fixture profile `profile`.
fn beat_band(profile: &str, edge: &str) -> (u64, u64) {
    BEATS
        .iter()
        .find(|beat| beat.edge == edge)
        .and_then(|beat| band(row(profile, beat.row)))
        .unwrap_or_else(|| unreachable!("{edge} is a configured or derived {profile} beat"))
}

/// A reported figure: one value or a `[lo, hi]` pair.
fn reported(row: &Value) -> Option<(u64, u64)> {
    let value = &row["reported"]["value_ms"];
    match value {
        Value::Array(pair) => Some((ms(pair.first()?)?, ms(pair.get(1)?)?)),
        _ => ms(value).map(|v| (v, v)),
    }
}

/// One served beat of fixture profile `profile`: its band where the baseline gives one, the
/// source label, the anchor, the branch and, for a configured row, the configured value beside
/// the band. `None` for a beat the profile does not have (a camera that does not move at
/// Turbo: the row is `not_applicable`), which the rate's cadence leaves out.
fn served(profile: &str, beat: &Beat) -> Option<Value> {
    let row = row(profile, beat.row);
    if row["source"] == "not_applicable" {
        return None;
    }
    let branch = json!({ "gilt": beat.gilt, "result": ["win", "none"] });
    let tolerance = row["tolerance_ms"].clone();
    if let Some((lo, hi)) = band(row) {
        let mut served = json!({
            "lo": lo, "hi": hi, "source": row["source"], "anchor": beat.anchor,
            "branch": branch, "tolerance": tolerance,
        });
        if row["source"] == "configured" {
            served["configured"] = json!(lo);
        }
        if let Some((lo, hi)) = reported(row) {
            served["reported"] = json!([lo, hi]);
        }
        return Some(served);
    }
    // A row the baseline only reports: served as `reported` when the figure is the beat itself
    // (the result's network latency); a beat whose own row is unmeasured stays `unmeasured`.
    Some(match (beat.edge, reported(row)) {
        ("outcome_latency", Some((lo, hi))) => json!({
            "lo": lo, "hi": hi, "source": "reported", "anchor": beat.anchor, "branch": branch,
            "tolerance": tolerance, "reported": [lo, hi],
            "note": "network latency, not a timer",
        }),
        (_, figure) => {
            let mut served = json!({
                "lo": null, "hi": null, "source": "unmeasured", "anchor": beat.anchor,
                "branch": branch, "tolerance": tolerance,
            });
            if let Some((lo, hi)) = figure {
                served["reported"] = json!([lo, hi]);
            }
            if matches!(beat.edge, "first_ball" | "hud_aside") {
                served["note"] = json!("EDGE serves play_to_first_ball (adapted)");
            }
            served
        }
    })
}

fn adapted(value: u64, anchor: &str, reason: &str) -> Value {
    json!({
        "lo": value, "hi": value, "source": "adapted", "anchor": anchor,
        "branch": { "gilt": ANY, "result": ["win", "none"] }, "reason": reason,
    })
}

/// The dial's configured spin keys (`mega_multiplier_reel.spin.keys_s`): each key's time from
/// the spin's start and where the plaque strip sits against its landing, in whole strips or in
/// plaques (`"target-3 strips"`, `"target+0.005 (overshoot)"`, `"target"`).
fn dial_keys() -> Vec<Value> {
    let keys = bundle()["mega_multiplier_reel"]["spin"]["keys_s"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    keys.iter()
        .filter_map(|key| {
            let seconds = key.get(0)?.as_f64()?;
            let text = key.get(1)?.as_str()?;
            let offset = text
                .strip_prefix("target")?
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<f64>().ok())
                .unwrap_or(0.0);
            let strips = text.contains("strips");
            let at = u64::try_from(std::time::Duration::from_secs_f64(seconds).as_millis()).ok()?;
            Some(json!({
                "at": at,
                "strips": if strips { offset } else { 0.0 },
                "plaques": if strips { 0.0 } else { offset },
            }))
        })
        .collect()
}

/// The configured delay after each of the twenty balls in fixture profile `profile`
/// (`ball_draw_delays.<profile>_ms`): the plan's ball clock.
fn ball_intervals(profile: &str) -> Value {
    bundle()["ball_draw_delays"][format!("{profile}_ms")].clone()
}

/// The gilt close-up: the camera's move to the crown when a dial lands, configured per rate
/// (`timing_table.powerBallPosition`; 2500 ms at Normal and Fast). It sits inside
/// `dial_landed_to_gilt_number` (the close-up plus the counter's last 400 ms; spec "Cadence
/// (server)"), so the plan takes it from here instead of deriving it (MB-40 decision 3).
fn gilt_close_up(profile: &str) -> Value {
    let configured = bundle()["timing_table"]["powerBallPosition"][profile]
        .as_u64()
        .unwrap_or_else(|| unreachable!("the bundle configures the {profile} gilt close-up"));
    json!({
        "lo": configured, "hi": configured, "configured": configured, "source": "configured",
        "anchor": "dial_landed", "branch": { "gilt": ANY, "result": ["win", "none"] },
    })
}

/// The Result's band after the commit at `rate` for `gilt` gilt balls, in ms: EDGE's PLAY →
/// first ball plus the derived ball 1 → result tile (the sum of the baseline's rows; spec
/// "Cadence (server)"). An untimed rate (Ultra) has Normal's band; the core never commits at
/// a rate the table has not got.
#[must_use]
pub fn result_band(rate: Rate, gilt: usize) -> (u64, u64) {
    let profile = profile(rate).unwrap_or("normal");
    let mut parts = vec![
        beat_band(profile, "first_to_last_ball"),
        beat_band(profile, "last_ball_to_gilt_number"),
        beat_band(profile, "gilt_to_result"),
    ];
    if gilt >= 2 {
        parts.push(beat_band(profile, "gilt_to_second_gilt"));
    }
    parts.iter().fold(
        (PLAY_TO_FIRST_BALL_MS, PLAY_TO_FIRST_BALL_MS),
        |(lo, hi), (a, b)| (lo + a, hi + b),
    )
}

/// FNV-1a, 64 bits: a cosmetic hash of a public identifier (never an economic seed).
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The Result's offset from the commit of round `book_id` (the ledger's public book ID),
/// committed at `rate`, with `gilt` gilt balls: inside [`result_band`], the same on every
/// server and every replay.
#[must_use]
pub fn result_offset(book_id: &str, rate: Rate, gilt: usize) -> u64 {
    let (lo, hi) = result_band(rate, gilt);
    lo + fnv1a(format!("mega-ball/reveal/{book_id}").as_bytes()) % (hi - lo + 1)
}

/// Rate `rate`'s cadence, playing fixture profile `profile`, for one layout.
fn rate_cadence(rate: Rate, profile: &str) -> Value {
    let mut beats: Map<String, Value> = BEATS
        .iter()
        .filter_map(|beat| Some((beat.edge.to_owned(), served(profile, beat)?)))
        .collect();
    beats.insert("gilt_close_up".into(), gilt_close_up(profile));
    beats.insert(
        "play_to_first_ball".into(),
        adapted(
            PLAY_TO_FIRST_BALL_MS,
            "commit",
            "EDGE's choice, the reference's is unmeasured: the facts' computation ceiling, the \
             HUD stepping aside and the first ball's rail travel, with a frame's headroom; above \
             the reported result latency, its lower bound",
        ),
    );
    beats["play_to_first_ball"]["parts"] = json!({
        "facts_ceiling": FACTS_CEILING_MS,
        "hud_aside": HUD_ASIDE_MS,
        "rail_travel": RAIL_TRAVEL_MS,
        "margin": MARGIN_MS,
    });
    beats.insert(
        "rail_travel".into(),
        adapted(
            RAIL_TRAVEL_MS,
            "release",
            "EDGE's choice: a ball leaves the crown this long before it shows in its cup, so a \
             roll reads; a ball is released at its arrival less this",
        ),
    );
    let result = |gilt| {
        let (lo, hi) = result_band(rate, gilt);
        json!({ "lo": lo, "hi": hi })
    };
    json!({
        "beats": beats,
        "dial_keys": dial_keys(),
        "ball_intervals": ball_intervals(profile),
        "result": { "1": result(1), "2": result(2) },
    })
}

/// `TableInfo.cadence` on backend `backend`, in the shell's shape (`rates[rate][backend]`):
/// Normal and Turbo, each for every layout, labelled with the baseline they reproduce. Ultra
/// (MB-14) is absent until it is timed.
#[must_use]
pub fn table_cadence(backend: &str) -> Value {
    let bands = parse(BANDS, "cadence-bands.json");
    let rates: Map<String, Value> = PROFILES
        .iter()
        .map(|(rate, profile)| {
            let layouts = rate_cadence(*rate, profile);
            let devices: Map<String, Value> = DEVICES
                .iter()
                .map(|device| ((*device).to_owned(), layouts.clone()))
                .collect();
            (rate.name().to_owned(), json!({ backend: devices }))
        })
        .collect();
    let date = bands["campaign"]
        .as_str()
        .and_then(|c| c.split('(').nth(1))
        .and_then(|d| d.split(')').next())
        .unwrap_or_default();
    json!({
        "source": {
            "table": BANDS_PATH,
            "date": date,
            "rounds_measured": bands["profiles"]["normal"]["rounds_measured"],
            "status": "specified from configuration; no round was timed",
        },
        "rates": rates,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value `TableInfo.cadence` carries, checked without the module (which serves it
    /// under CR-MB6): at Normal and Turbo, every configured and derived beat inside its fixture
    /// row's band widened by its tolerance, in every layout under the backend; the label is the
    /// row's; a `not_applicable` row absent; Ultra absent.
    #[test]
    fn the_cadence_value_holds_every_configured_and_derived_beat_inside_its_fixture_row() {
        let cadence = table_cadence("local");
        let rates: Vec<&String> = cadence["rates"]
            .as_object()
            .map(|o| o.keys().collect())
            .unwrap_or_default();
        assert_eq!(rates, ["normal", "turbo"]);
        for ((rate, profile), device) in PROFILES
            .iter()
            .flat_map(|p| DEVICES.iter().map(move |d| (p, *d)))
        {
            let beats = &cadence["rates"][rate.name()]["local"][device]["beats"];
            for beat in &BEATS {
                let row = row(profile, beat.row);
                let served = &beats[beat.edge];
                if row["source"] == "not_applicable" {
                    assert!(served.is_null(), "{profile} {device} {}", beat.edge);
                    continue;
                }
                let tol = row["tolerance_ms"].as_f64().unwrap_or(0.0);
                let source = row["source"].as_str().unwrap_or_default();
                if matches!(source, "configured" | "derived") {
                    assert_eq!(served["source"], source, "{device} {}", beat.edge);
                    let (lo, hi) = match source {
                        "configured" => {
                            let v = row["configured_ms"].as_f64().unwrap_or(f64::NAN);
                            (v - tol, v + tol)
                        }
                        _ => (
                            row["derived_ms"]["lo"].as_f64().unwrap_or(f64::NAN) - tol,
                            row["derived_ms"]["hi"].as_f64().unwrap_or(f64::NAN) + tol,
                        ),
                    };
                    for end in ["lo", "hi"] {
                        let v = served[end].as_f64().unwrap_or(f64::NAN);
                        assert!(v >= lo && v <= hi, "{device} {}.{end} = {v}", beat.edge);
                    }
                } else {
                    assert!(
                        matches!(served["source"].as_str(), Some("reported" | "unmeasured")),
                        "{device} {}: {served}",
                        beat.edge
                    );
                }
            }
            for edge in ["rail_travel", "play_to_first_ball"] {
                assert_eq!(beats[edge]["source"], "adapted", "{device} {edge}");
            }
        }
        for (rate, gilt) in [
            (Rate::Normal, 1),
            (Rate::Normal, 2),
            (Rate::Turbo, 1),
            (Rate::Turbo, 2),
        ] {
            let (lo, hi) = result_band(rate, gilt);
            assert!(lo <= hi && lo > PLAY_TO_FIRST_BALL_MS, "{gilt}: {lo}..{hi}");
        }
    }
}
