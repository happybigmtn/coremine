//! The Lantern Wheel's cadence table (grill Q37, Q62–Q63, Q146; ADR DC-0003): the reference's
//! measured Normal beats from `games/dream-catcher/validation/cadence-bands.json` (profile
//! `normal`, desktop and portrait rows), served in seconds in `TableInfo.cadence`, and the
//! Result time of each round. Turbo (the bands' `fast` profile) arrives with DC-08; Ultra with
//! CM-51; Relax only through CR-DC1.
//!
//! Point beats are the band's median; durations the bundle's configured value where it
//! states one (`rea-20261021/bundle-facts.json`), else the median; chain beats were seen once
//! per device and are served as that sample (or the configured countdown).
use super::outcome::fnv1a;
use crate::protocol::Rate;
use serde_json::{json, Value};

/// The first stop's window, in milliseconds after the Commit: EDGE's, inside the measured
/// desktop Normal `stop` band (5,876–8,136 ms over 40 single-stop rounds).
pub const NORMAL_STOP_MS: (u64, u64) = (5_900, 8_100);

/// From a bonus stop to the lantern spin starting on its own (desktop Normal `mult_respin`,
/// one sample: 6,326.5 ms), rounded to the millisecond.
pub const NORMAL_RESPIN_AFTER_STOP_MS: u64 = 6_327;

/// From the lantern spin starting to its stop (desktop Normal `mult_second_spin`, one sample).
pub const NORMAL_CONTINUATION_STOP_MS: u64 = 6_134;

/// How long a Run holds each round's Result before its next round commits (CM-50): the
/// desktop Normal win beats, `win_in` + `win_hold` (1.32 s + 2.76 s, rounded up). A Run
/// round's chain is shown in that hold; DC-13 owns the Run's own choreography.
pub const NORMAL_RUN_HOLD_MS: u64 = 4_100;

/// The Run hold of `rate`, 0 for a rate the table has not got.
#[must_use]
pub fn run_hold_ms(rate: Rate) -> u64 {
    stop_ms(rate).map_or(0, |_| NORMAL_RUN_HOLD_MS)
}

/// The first stop's window of `rate`, if the table has that rate.
#[must_use]
pub fn stop_ms(rate: Rate) -> Option<(u64, u64)> {
    match rate {
        Rate::Normal => Some(NORMAL_STOP_MS),
        Rate::Turbo | Rate::Ultra => None,
    }
}

/// The Result's offset from the Commit for round `round` (the ledger's public book ID) with
/// `bonus_stops` ×2/×7 stops before its number, at `rate` (ADR DC-0003):
/// `first_stop + k × (respin_after_stop + continuation_stop)`, `first_stop` chosen inside the
/// stop window by FNV-1a of `dream-catcher/reveal/{round}`. 0 for a rate the table has not got.
#[must_use]
pub fn reveal_after_ms(round: &str, bonus_stops: usize, rate: Rate) -> u64 {
    let Some((min, max)) = stop_ms(rate) else {
        return 0;
    };
    let first = min + fnv1a(&format!("dream-catcher/reveal/{round}")) % (max - min + 1);
    let chain = NORMAL_RESPIN_AFTER_STOP_MS + NORMAL_CONTINUATION_STOP_MS;
    first + u64::try_from(bonus_stops).unwrap_or(u64::MAX) * chain
}

#[expect(clippy::cast_precision_loss, reason = "a few seconds in milliseconds")]
fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

/// The cadence table the module serves.
#[must_use]
pub fn table() -> Value {
    let (stop_min, stop_max) = NORMAL_STOP_MS;
    json!({
        "source": {
            "campaign": "games-dream-catcher-rea (2026-10-21), REA 6.5.0",
            "table": "games/dream-catcher/validation/cadence-bands.json",
            "configured": "games/dream-catcher/validation/rea-20261021/bundle-facts.json",
            "profiles": {"normal": "normal", "turbo": "fast"},
            "devices": {"desktop": "desktop", "portrait": "portrait"},
            "note": "point beats are the band's median; durations the configured value where the \
                     bundle states one; chain beats are single samples (the countdown configured); \
                     chips_home and result_clear have no measured row and follow REA §2 (grill Q62); \
                     the stop window and the chain terms are the desktop row's, one Result per round \
                     on every device",
        },
        "units": "seconds",
        "anchors": "push_in, board_drop and stop from the Commit; pull_back, bets_open, win_in, \
                    chips_home, result_clear, board_return from the final stop; ring_on, \
                    respin_after_stop and multiply_overview from a bonus stop; continuation_stop \
                    from the lantern spin's start. reveal_at stamps the final stop",
        "rates": {
            "normal": {"local": {
                "hurry": true,
                "desktop": {
                    "push_in": {"at": 0.473, "duration": 3.0},
                    "board_drop": {"at": 0.409, "end": 1.278},
                    "stop": {"min": seconds(stop_min), "max": seconds(stop_max)},
                    "pull_back": {"at": 0.264, "duration": 1.55},
                    "bets_open": 1.2,
                    "win_in": 1.32,
                    "win_hold": 2.76,
                    "chips_home": 2.0,
                    "result_clear": {"win": 3.4, "loss": 2.0},
                    "board_return": {"at": 1.377, "end": 2.259},
                    "ring_on": 1.493,
                    "countdown": 5.0,
                    "respin_after_stop": seconds(NORMAL_RESPIN_AFTER_STOP_MS),
                    "continuation_stop": seconds(NORMAL_CONTINUATION_STOP_MS),
                    "multiply_overview": {"at": 0.405, "duration": 1.2},
                },
                "portrait": {
                    "push_in": {"at": 0.473, "duration": 3.0},
                    "board_drop": {"at": 0.61, "end": 1.273},
                    "pull_back": {"at": 0.264, "duration": 1.55},
                    "bets_open": 1.2,
                    "win_in": 1.366,
                    "win_hold": 2.762,
                    "chips_home": 2.0,
                    "result_clear": {"win": 3.4, "loss": 2.0},
                    "board_return": {"at": 1.49, "end": 2.373},
                    "ring_on": 2.243,
                    "countdown": 5.0,
                    "respin_after_stop": 6.487,
                    "continuation_stop": 8.303,
                    "multiply_overview": {"at": 0.405, "duration": 0.8},
                },
            }},
            "turbo": {"local": {"pending": "DC-08"}},
            "ultra": {"local": {"pending": "CM-51"}},
        },
    })
}
