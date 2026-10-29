//! Craps' cadence table and its stamps (CR-06; craps grill Q56–Q61, F3).
//!
//! The Normal profile is the capture's, measured not guessed: every beat of
//! `games/craps/validation/rea-baseline/cadence-bands.json` (profile `normal`, devices
//! `desktop`, `small` and `portrait`) with its band, anchor, branch and tolerance, EDGE's value
//! (the observed median) and the reference bundle's configured camera durations. The table is
//! presentation, never a rule: no commit is refused for pace (Q59).
//!
//! The stamps use the desktop profile (Q60): the Result lies [`RESULT_MS`] after the Commit,
//! drawn from the public intent ID, so every server and every replay agree; bets open
//! [`BETS_OPEN_MS`] after the Result, longer after a net win (Q58).
use craps_terminal::economy::run_pricing::UnavailableReason;
use serde_json::{json, Map, Value};

/// The capture, frozen in the repository.
const BANDS: &str =
    include_str!("../../../../../games/craps/validation/rea-baseline/cadence-bands.json");

/// The Result's window after the Commit, in ms: inside the desktop band 3516–4212 with margin
/// for the browser's frame quantisation (Q57).
pub const RESULT_MS: (u64, u64) = (3550, 4150);

/// Bets open after the Result, in ms: the desktop medians without and with a net win (Q58).
pub const BETS_OPEN_MS: BetsOpen = BetsOpen {
    no_win: 3844,
    win: 4181,
};

/// When bets open after the Result, by the roll's net.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BetsOpen {
    pub no_win: u64,
    pub win: u64,
}

impl BetsOpen {
    /// The offset after the Result for a roll whose net is `net` (positive is a net win).
    #[must_use]
    pub const fn after(self, net: i64) -> u64 {
        if net > 0 {
            self.win
        } else {
            self.no_win
        }
    }
}

const DEVICES: [&str; 3] = ["desktop", "small", "portrait"];

fn capture() -> Value {
    serde_json::from_str(BANDS).unwrap_or_default()
}

/// One capture row as served: its band, EDGE's value (the median) and what it is.
fn beat(row: &Value) -> Value {
    let observed = &row["observed"];
    let mut out = json!({
        "cue": row["cue"],
        "beat": row["beat"],
        "branch": row["branch"],
        "anchor": row["anchor"],
        "kind": row["kind"],
        "ms": observed["median"].as_f64().map(f64::round),
        "band": {"min": observed["min"], "max": observed["max"]},
        "n": observed["n"],
        "tolerance_ms": row["tolerance_ms"],
    });
    if let (Some(map), Some(configured)) = (out.as_object_mut(), row.get("configured_ms")) {
        map.insert("configured_ms".into(), configured.clone());
    }
    out
}

/// The served beat `name` on the `all` branch.
fn find<'a>(beats: &'a [Value], name: &str) -> &'a Value {
    beats
        .iter()
        .find(|b| b["beat"] == name && b["branch"] == "all")
        .unwrap_or(&Value::Null)
}

/// A camera move: when it starts and how long it takes (EDGE's values) and the duration the
/// reference bundle configures.
fn camera(beats: &[Value], start: &str, duration: &str) -> Value {
    json!({
        "at": find(beats, start)["ms"],
        "duration": find(beats, duration)["ms"],
        "configured_ms": find(beats, duration)["configured_ms"],
    })
}

fn device(profile: &Value) -> Value {
    let beats: Vec<Value> = profile["beats"]
        .as_array()
        .map(|rows| rows.iter().map(beat).collect())
        .unwrap_or_default();
    json!({
        "camera": {
            "to_roll_view": camera(&beats, "cam_out_start", "cam_out_duration"),
            "to_betting": camera(&beats, "cam_back_start", "cam_back_duration"),
        },
        "beats": beats,
    })
}

/// `TableInfo.cadence`: the Normal profile per device, the stamps' windows, Turbo pending
/// (CR-11) and Ultra unavailable for the economy's reason.
#[must_use]
pub fn table() -> Value {
    let capture = capture();
    let normal = &capture["profiles"]["normal"];
    let mut devices = Map::new();
    let mut sources = Map::new();
    for name in DEVICES {
        let profile = &normal[name];
        devices.insert(name.into(), device(profile));
        sources.insert(
            name.into(),
            json!({
                "device": profile["device"],
                "sessions": profile["sessions"],
                "rounds": profile["rounds"],
            }),
        );
    }
    devices.insert(
        "stamps".into(),
        json!({
            "profile": "desktop",
            "result": {"min": RESULT_MS.0, "max": RESULT_MS.1, "anchor": "commit"},
            "bets_open": {"no_win": BETS_OPEN_MS.no_win, "win": BETS_OPEN_MS.win, "anchor": "result"},
        }),
    );
    json!({
        "source": {
            "campaign": capture["campaign"],
            "reference": capture["reference"],
            "table": "games/craps/validation/rea-baseline/cadence-bands.json",
            "profile": "normal",
            "clock": capture["clock"],
            "check": capture["check"],
            "devices": sources,
            "note": "each beat's band is the capture's; ms is EDGE's value (the observed median); configured_ms is the reference bundle's camera duration",
        },
        "units": "milliseconds",
        "anchors": "commit: the ROLL press; result: the Result's reveal_at; duration: a span",
        "rates": {
            "normal": {"local": devices},
            "turbo": {"local": {"pending": "CR-11"}},
            "ultra": {"unavailable": UnavailableReason::DecisionOrContract.message()},
        },
    })
}

/// FNV-1a, 64 bits: a cosmetic hash of a public identifier (never an economic seed).
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The Result's offset from the Commit for the roll of public intent `intent`: inside
/// [`RESULT_MS`], the same on every server and every replay.
#[must_use]
pub fn result_offset_ms(intent: &str) -> u64 {
    let (min, max) = RESULT_MS;
    min + fnv1a(format!("craps/reveal/{intent}").as_bytes()) % (max - min + 1)
}
