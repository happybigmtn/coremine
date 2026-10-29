//! Stormglass Roulette's cadence (XLR-07; spec "Cadence and the Result stamp", ADRs 0002 and
//! 0004): the served cadence table (`TableInfo.cadence`), the strike timeline every reveal
//! plans against, and the branch-aware Result stamp `C(rate) + T + A + jitter`.
//!
//! Every served number is a value of the research's `cadence-bands.json` (campaign
//! [`CAMPAIGN`]), held here as data, never as a rule of the code: the afterglow holds, the
//! origin and the floors are cadence values a quiet-machine rerun may refit (grill F3), and
//! `tests/xxxtreme_lightning_roulette_cadence.rs` checks each against the bands.
//!
//! The strike timeline is the same at every Playback Rate; only C, the floors and the
//! post-result beats differ (ADR 0004). Normal is the bands' `normal` desktop profile and
//! Turbo the reference's Fast (`fast` desktop).
use super::outcome::Outcome;
use crate::protocol::Rate;
use craps_terminal::xxxtreme_lightning_roulette::rules::CHAIN_COUNT_WEIGHTS;
use serde_json::{json, Value};

/// The research file every served number comes from.
pub const BANDS: &str =
    "games/xxxtreme-lightning-roulette/validation/rea-baseline/cadence-bands.json";

/// The campaign that measured the bands.
pub const CAMPAIGN: &str = "games-local REA deconstruction 2026-10-21";

/// The game's identifier in the jitter's hash key.
const REVEAL_KEY: &str = "xxxtreme-lightning-roulette/reveal/";

/// A spin's shape as the timeline reads it: how many forks and restrikes it plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub forks: usize,
    pub restrikes: usize,
}

/// The bands' three strike branches: `base` (strikes only), `chain` (forks, no restrike)
/// and `double` (a restrike, with or without forks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Strikes,
    Forks,
    Restrike,
}

impl Branch {
    pub const ALL: [Self; 3] = [Self::Strikes, Self::Forks, Self::Restrike];

    /// The branch's name in the served table.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Strikes => "strikes",
            Self::Forks => "forks",
            Self::Restrike => "restrike",
        }
    }

    /// The branch's name in the bands (`branches.lightning`).
    #[must_use]
    pub fn band(self) -> &'static str {
        match self {
            Self::Strikes => "base",
            Self::Forks => "chain",
            Self::Restrike => "double",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Strikes => 0,
            Self::Forks => 1,
            Self::Restrike => 2,
        }
    }
}

/// The most restrikes the authored law draws in one spin (`Round::doubles` is drawn once).
pub const LAW_MAX_RESTRIKES: usize = 1;

impl Plan {
    /// The plan of a folded spin.
    #[must_use]
    pub fn of(outcome: &Outcome) -> Self {
        Self {
            forks: outcome.forks.len(),
            restrikes: outcome.restrikes.len(),
        }
    }

    /// The bands' branch of this spin.
    #[must_use]
    pub fn branch(self) -> Branch {
        if self.restrikes > 0 {
            Branch::Restrike
        } else if self.forks > 0 {
            Branch::Forks
        } else {
            Branch::Strikes
        }
    }

    /// Whether the authored law can draw this spin (at most the fork table's largest count
    /// and one restrike); beyond it the model and floors apply, not the bands' rows.
    #[must_use]
    pub fn within_law(self) -> bool {
        let max_forks = CHAIN_COUNT_WEIGHTS
            .iter()
            .map(|(count, _)| usize::from(*count))
            .max()
            .unwrap_or(0);
        self.forks <= max_forks && self.restrikes <= LAW_MAX_RESTRIKES
    }
}

/// One event of the bundle's strike timeline: its name, the bundle key it reads, its
/// duration and its delay after the previous event's end, in ms.
#[derive(Clone, Copy, Debug)]
struct Step {
    event: &'static str,
    bundle: &'static str,
    duration: i64,
    delay: i64,
}

const fn step(event: &'static str, bundle: &'static str, duration: i64, delay: i64) -> Step {
    Step {
        event,
        bundle,
        duration,
        delay,
    }
}

/// The bundle's `configured.xxxtreme_lightning_timeline_ms`, in the research's sequence
/// (`tools/analyse.py` `planned`): each event starts at the previous event's end plus its delay.
const OPENING: [Step; 5] = [
    step("camera_focus", "", 0, 0),
    step("gathering", "yellowGatheringDuration", 1_500, 0),
    step(
        "strike",
        "yellowStrikeDuration/yellowStrikeDelay",
        500,
        -250,
    ),
    step("highlight", "yellowBetSpotHighlightDelay", 0, -400),
    step("multiplier", "yellowMultiplierShowDelay", 1, 50),
];
const FORK_LEAD: [Step; 2] = [
    step("before_forks", "beforeChainAnimationDelay", 1_500, 0),
    step("fork_warning", "beforePreChainSoundDelay", 0, -500),
];
const FORK: [Step; 3] = [
    step(
        "fork_strike",
        "redChainStrikeDuration/redChainStrikeDelay",
        400,
        -100,
    ),
    step("fork_multiplier", "redChainShowMultiplierDelay", 0, -50),
    step(
        "fork_highlight",
        "redChainHighlightBetSpotDuration/redChainHighlightBetSpotDelay",
        400,
        -300,
    ),
];
/// The first fork starts straight after the warning (no `redChainStrikeDelay`).
const FIRST_FORK_DELAY: i64 = 0;
const RESTRIKE: [Step; 4] = [
    step(
        "restrike_gathering",
        "doubleGatheringDuration/doubleGatheringDelay",
        1_500,
        1_500,
    ),
    step(
        "restrike_strike",
        "doubleStrikeDuration/doubleStrikeDelay",
        500,
        250,
    ),
    step(
        "restrike_highlight",
        "doublesBetSpotHighlightDelay",
        0,
        -300,
    ),
    step("restrike_multiplier", "doublesShowMultiplierDelay", 1, 50),
];
/// The board's event: 1 ms after `tombstoneDelayWhenNoDoubles` or `tombstoneDelayWithDoubles`.
const BOARD_DURATION: i64 = 1;
const BOARD_DELAY: i64 = 2_000;
const BOARD_DELAY_AFTER_RESTRIKE: i64 = 200;

/// The timeline's origin: the strikes-only board residual against the planned timeline
/// (`tombstone_minus_planned.base` median 1,784 ms, Normal desktop).
const ORIGIN_MS: i64 = 1_780;
/// The afterglow holds (grill Q62–Q63, F3): the fork and restrike residuals less the
/// strikes-only one (3,407 − 1,784 and 2,981 − 1,784 ms, Normal desktop, n 6 and 9), summed
/// when a spin has both.
const HOLD_AFTER_FORKS_MS: i64 = 1_620;
const HOLD_AFTER_RESTRIKE_MS: i64 = 1_200;
/// No fork spin boards before the sample's earliest fork board (8,594–8,604 ms).
const FORK_BOARD_FLOOR_MS: i64 = 8_600;
/// The board's flap (spec "The reveal plan"): 1.1 s for up to three modules, 90 ms a module
/// more, at most 1.75 s.
const FLAP: (i64, usize, i64, i64) = (1_100, 3, 90, 1_750);

/// The Result model's allowance on a spin with a fork or a restrike (grill Q65).
const ALLOWANCE_MS: u64 = 900;
/// The jitter's half-width around the model.
const JITTER_MS: u64 = 300;
/// What the ball launches after the board rise (an adaptation, grill Q64).
const LAUNCH_AFTER_BOARD_MS: i64 = 300;

/// A bands row: observed min, median and max in ms, its sample size and its tolerance.
#[derive(Clone, Copy, Debug)]
struct Row {
    min: f64,
    median: f64,
    max: f64,
    n: u32,
    tolerance: f64,
}

const fn row(min: f64, median: f64, max: f64, n: u32, tolerance: f64) -> Row {
    Row {
        min,
        median,
        max,
        n,
        tolerance,
    }
}

impl Row {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a Result row of a few seconds, positive"
    )]
    fn widened(self) -> (u64, u64) {
        (
            (self.min - self.tolerance).round() as u64,
            (self.max + self.tolerance).round() as u64,
        )
    }

    fn json(self) -> Value {
        json!({
            "min": round_ms(self.min) / 1000.0,
            "median": round_ms(self.median) / 1000.0,
            "max": round_ms(self.max) / 1000.0,
            "n": self.n,
            "tolerance": self.tolerance / 1000.0,
        })
    }
}

/// A rate's cadence: its profile in the bands and every per-rate number, in ms.
struct RateCadence {
    profile: &'static str,
    sessions: u32,
    rounds: u32,
    /// C: the strikes-only Result median less the strikes-only timeline total.
    c: u64,
    /// The shortest post-strike spin (board rise to Result).
    floor: u64,
    /// Rows per branch, in [`Branch::ALL`] order.
    result: [Row; 3],
    board: [Row; 3],
    first_impact: [Row; 3],
    last_impact: i64,
    credit: i64,
    result_sound: i64,
    rebet: [i64; 5],
    winning_chips: i64,
    losing_chips: i64,
    camera_to_grid: [(i64, i64); 2],
    bets_open: [i64; 2],
    portrait: Phone,
    landscape: Option<Phone>,
    planner: Planner,
}

/// The roulette kit's ball planner bands (S11's `BallTiming`, less `leave_track`): CM-36's
/// measured wheel, as American Roulette serves them; seconds, revolutions, degrees a second
/// and a decay rate a second. An adaptation until XLR-14 compares the run with this
/// reference's motion.
#[derive(Clone, Copy)]
struct Planner {
    ring_before_result: (f64, f64),
    descent: (f64, f64),
    rest_before_result: (f64, f64),
    revolutions: (f64, f64),
    speed_at_leave: (f64, f64),
    decay: (f64, f64),
}

impl Planner {
    fn json(self) -> Value {
        let window = |(min, max): (f64, f64)| json!({"min": min, "max": max});
        json!({
            "ring_before_result": window(self.ring_before_result),
            "descent": window(self.descent),
            "rest_before_result": window(self.rest_before_result),
            "revolutions": window(self.revolutions),
            "speed_at_leave": window(self.speed_at_leave),
            "decay": window(self.decay),
            "source": "CM-36's measured wheel (the roulette kit's planner bands, as American Roulette serves them); the ball leaves the track a solved interval before each spin's Result",
        })
    }
}

/// A phone row: the board-to-wheel flight (at, duration) and the payout overview (at,
/// duration), in ms.
#[derive(Clone, Copy)]
struct Phone {
    flight: (i64, i64),
    payout: (i64, i64),
}

const DOM: f64 = 100.0;
const VIDEO: f64 = 150.0;
const AUDIO: f64 = 150.0;

const NORMAL: RateCadence = RateCadence {
    profile: "normal",
    sessions: 3,
    rounds: 30,
    c: 12_600,
    floor: 8_000,
    result: [
        row(14_122.6, 15_992.2, 16_971.6, 15, DOM),
        row(16_827.0, 19_429.9, 21_347.0, 6, DOM),
        row(15_726.7, 18_052.1, 21_885.8, 9, DOM),
    ],
    board: [
        row(4_952.0, 5_185.3, 6_106.6, 15, VIDEO),
        row(8_603.8, 9_133.0, 12_542.6, 6, VIDEO),
        row(7_029.6, 8_082.9, 13_448.1, 9, VIDEO),
    ],
    first_impact: [
        row(9_441.0, 12_373.0, 13_606.0, 15, AUDIO),
        row(14_867.3, 15_689.5, 18_395.0, 6, AUDIO),
        row(13_750.0, 14_839.0, 19_043.0, 9, AUDIO),
    ],
    last_impact: -571,
    credit: -145,
    result_sound: -46,
    // in, in duration, hold, out, out end
    rebet: [96, 276, 3_709, 4_160, 4_467],
    winning_chips: 2_144,
    // configured `losingChipsFadeOutDelay`
    losing_chips: 3_000,
    // win, loss: (at, duration)
    camera_to_grid: [(8_074, 566), (4_035, 449)],
    bets_open: [8_530, 5_970],
    portrait: Phone {
        flight: (6_360, 1_462),
        payout: (4_278, 1_354),
    },
    landscape: Some(Phone {
        flight: (7_867, 3_149),
        payout: (2_808, 2_746),
    }),
    planner: Planner {
        ring_before_result: (1.5, 2.35),
        descent: (0.3, 1.1),
        rest_before_result: (0.22, 0.45),
        revolutions: (9.4, 11.3),
        speed_at_leave: (140.0, 166.0),
        decay: (0.085, 0.135),
    },
};

const TURBO: RateCadence = RateCadence {
    profile: "fast",
    sessions: 2,
    rounds: 20,
    c: 8_450,
    floor: 4_000,
    result: [
        row(10_285.8, 11_847.2, 13_193.5, 10, DOM),
        row(14_508.0, 14_606.7, 16_195.9, 3, DOM),
        row(14_294.7, 15_036.9, 17_256.1, 7, DOM),
    ],
    board: [
        row(4_755.3, 5_146.7, 5_584.9, 10, VIDEO),
        row(8_594.1, 9_741.1, 9_843.4, 3, VIDEO),
        row(7_614.6, 11_111.5, 12_815.7, 7, VIDEO),
    ],
    first_impact: [
        row(5_879.4, 8_597.0, 8_968.0, 10, AUDIO),
        row(10_978.0, 12_014.0, 12_210.3, 3, AUDIO),
        row(10_229.0, 11_278.5, 14_024.0, 7, AUDIO),
    ],
    last_impact: -582,
    credit: -220,
    result_sound: -86,
    rebet: [95, 286, 2_786, 3_223, 3_544],
    winning_chips: 1_446,
    losing_chips: 2_000,
    camera_to_grid: [(4_004, 277), (3_244, 450)],
    bets_open: [4_418, 4_863],
    portrait: Phone {
        flight: (7_997, 1_366),
        payout: (3_565, 809),
    },
    landscape: None,
    planner: Planner {
        ring_before_result: (1.5, 2.35),
        descent: (0.3, 1.1),
        rest_before_result: (0.22, 0.45),
        revolutions: (2.6, 3.4),
        speed_at_leave: (145.0, 178.0),
        decay: (0.085, 0.2),
    },
};

/// The strike beats shared by every rate (Normal desktop medians): the charge's sound and
/// visible start, and the camera's flight to the overview (at, duration).
const CHARGE_SOUND_MS: i64 = 710;
const CHARGE_VISIBLE_MS: i64 = 870;
const CAMERA_TO_OVERVIEW: (i64, i64) = (760, 2_066);

fn rate_cadence(rate: Rate) -> Option<&'static RateCadence> {
    match rate {
        Rate::Normal => Some(&NORMAL),
        Rate::Turbo => Some(&TURBO),
        Rate::Ultra => None,
    }
}

/// Whether the cadence has Playback Rate `rate`: Normal and Turbo (Ultra with XLR-22).
#[must_use]
pub fn has_rate(rate: Rate) -> bool {
    rate_cadence(rate).is_some()
}

/// One planned event, in ms from the Commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub event: &'static str,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// A spin's planned strike timeline: its events, the board rise (from the Commit) and the
/// timeline total T (the bundle's end, from the timeline's start).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timeline {
    pub events: Vec<Planned>,
    pub board_ms: u64,
    pub total_ms: u64,
}

fn ms(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// The strike timeline of a spin of `plan`, the same at every rate.
#[must_use]
pub fn planned(plan: Plan) -> Timeline {
    let mut events = Vec::new();
    let mut end = 0_i64;
    let mut play = |step: &Step, delay: i64, end: &mut i64| {
        let start = *end + delay;
        *end = start + step.duration;
        events.push(Planned {
            event: step.event,
            start_ms: ms(ORIGIN_MS + start),
            end_ms: ms(ORIGIN_MS + *end),
        });
    };
    for step in &OPENING {
        play(step, step.delay, &mut end);
    }
    if plan.forks > 0 {
        for step in &FORK_LEAD {
            play(step, step.delay, &mut end);
        }
        for fork in 0..plan.forks {
            for (index, step) in FORK.iter().enumerate() {
                let delay = if fork == 0 && index == 0 {
                    FIRST_FORK_DELAY
                } else {
                    step.delay
                };
                play(step, delay, &mut end);
            }
        }
    }
    for _ in 0..plan.restrikes {
        for step in &RESTRIKE {
            play(step, step.delay, &mut end);
        }
    }
    let board_delay = if plan.restrikes > 0 {
        BOARD_DELAY_AFTER_RESTRIKE
    } else {
        BOARD_DELAY
    };
    let board = end + board_delay;
    let total = board + BOARD_DURATION;
    let mut rise = ORIGIN_MS + board;
    if plan.forks > 0 {
        rise += HOLD_AFTER_FORKS_MS;
    }
    if plan.restrikes > 0 {
        rise += HOLD_AFTER_RESTRIKE_MS;
    }
    if plan.forks > 0 {
        rise = rise.max(FORK_BOARD_FLOOR_MS);
    }
    Timeline {
        events,
        board_ms: ms(rise),
        total_ms: ms(total),
    }
}

/// The Result's unjittered model for a spin of `plan` at `rate`: C(rate) + T + A, in ms from
/// the Commit; `None` for a rate the table has not got.
#[must_use]
pub fn result_model_ms(plan: Plan, rate: Rate) -> Option<u64> {
    let cadence = rate_cadence(rate)?;
    let allowance = if plan.forks > 0 || plan.restrikes > 0 {
        ALLOWANCE_MS
    } else {
        0
    };
    Some(cadence.c + planned(plan).total_ms + allowance)
}

/// FNV-1a, 64 bits: a cosmetic hash of a public identifier (never an economic seed).
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The Result's offset from the Commit for round `round` (the ledger's public book ID) at
/// `rate`, for a spin of `plan`: the model ± a jitter from the round's ID, clamped into the
/// branch's Result row widened by its tolerance (within the authored law), and never less
/// than the rate's floor after the board rise. Without a plan it answers a strikes-only
/// spin. 0 for a rate the table has not got.
#[must_use]
pub fn reveal_after_ms(round: &str, rate: Rate, plan: Option<Plan>) -> u64 {
    let Some(cadence) = rate_cadence(rate) else {
        return 0;
    };
    let plan = plan.unwrap_or_default();
    let model = result_model_ms(plan, rate).unwrap_or(0);
    let hash = fnv1a(format!("{REVEAL_KEY}{round}").as_bytes());
    let jittered = model - JITTER_MS + hash % (2 * JITTER_MS + 1);
    let stamped = if plan.within_law() {
        let (low, high) = cadence.result[plan.branch().index()].widened();
        jittered.clamp(low, high)
    } else {
        jittered
    };
    stamped.max(planned(plan).board_ms + cadence.floor)
}

#[expect(clippy::cast_precision_loss, reason = "a few seconds in milliseconds")]
fn seconds(value: i64) -> f64 {
    value as f64 / 1000.0
}

fn round_ms(value: f64) -> f64 {
    value.round()
}

fn steps(steps: &[Step]) -> Vec<Value> {
    steps
        .iter()
        .map(|s| {
            json!({
                "event": s.event,
                "bundle": s.bundle,
                "duration_ms": s.duration,
                "delay_ms": s.delay,
            })
        })
        .collect()
}

fn rows(rows: &[Row; 3]) -> Value {
    Branch::ALL
        .iter()
        .map(|branch| (branch.name().to_owned(), rows[branch.index()].json()))
        .collect::<serde_json::Map<String, Value>>()
        .into()
}

fn at(value: (i64, i64)) -> Value {
    json!({"at": seconds(value.0), "duration": seconds(value.1)})
}

fn phone(row: Option<Phone>) -> Value {
    row.map_or_else(
        || json!({"pending": "no session of this profile was captured on this device"}),
        |phone| json!({"board_to_wheel": at(phone.flight), "payout_overview": at(phone.payout)}),
    )
}

fn local(cadence: &RateCadence) -> Value {
    json!({
        "timeline": timeline(),
        "board_rise": rows(&cadence.board),
        "result_model": {
            "c": seconds(i64::try_from(cadence.c).unwrap_or(0)),
            "allowance": seconds(i64::try_from(ALLOWANCE_MS).unwrap_or(0)),
            "jitter": seconds(i64::try_from(JITTER_MS).unwrap_or(0)),
            "post_strike_floor": seconds(i64::try_from(cadence.floor).unwrap_or(0)),
            "law": {"forks": CHAIN_COUNT_WEIGHTS.iter().map(|(c, _)| *c).max(), "restrikes": LAW_MAX_RESTRIKES},
            "rule": "C + T + A (A on a spin with a fork or a restrike) ± jitter from FNV-1a of the table's reveal key and the book ID; clamped into the branch's result row widened by its tolerance within the law; never less than the post-strike floor after the board rise",
        },
        "result": rows(&cadence.result),
        "charge": {"sound": seconds(CHARGE_SOUND_MS), "visible": seconds(CHARGE_VISIBLE_MS)},
        "camera_to_overview": at(CAMERA_TO_OVERVIEW),
        "launch_after_board": seconds(LAUNCH_AFTER_BOARD_MS),
        "ball": {
            "first_impact": rows(&cadence.first_impact),
            "last_impact_before_result": seconds(cadence.last_impact),
            "planner": cadence.planner.json(),
        },
        "credit": seconds(cadence.credit),
        "result_sound": seconds(cadence.result_sound),
        "tile": {"in": 0.0, "out": {"win": seconds(cadence.bets_open[0]), "loss": seconds(cadence.bets_open[1])}},
        "losing_chips": {"at": seconds(cadence.losing_chips)},
        "winning_chips_collected": seconds(cadence.winning_chips),
        "rebet_pills": {
            "in": seconds(cadence.rebet[0]),
            "in_duration": seconds(cadence.rebet[1]),
            "hold": seconds(cadence.rebet[2]),
            "out": seconds(cadence.rebet[3]),
            "out_end": seconds(cadence.rebet[4]),
        },
        "camera_to_grid": {"win": at(cadence.camera_to_grid[0]), "loss": at(cadence.camera_to_grid[1])},
        "bets_open": {"win": seconds(cadence.bets_open[0]), "loss": seconds(cadence.bets_open[1])},
        "phone": {"portrait": phone(Some(cadence.portrait)), "landscape": phone(cadence.landscape)},
    })
}

/// The strike timeline block, the same at every rate.
fn timeline() -> Value {
    json!({
        "units": "ms",
        "rule": "each event starts at the previous event's end plus its delay; the first fork has no delay; forks repeat per fork and the restrike block per restrike; the board follows the last event by its delay",
        "origin_ms": ORIGIN_MS,
        "opening": steps(&OPENING),
        "forks": {"lead": steps(&FORK_LEAD), "each": steps(&FORK), "first_delay_ms": FIRST_FORK_DELAY},
        "restrike": steps(&RESTRIKE),
        "board": {
            "duration_ms": BOARD_DURATION,
            "delay_ms": BOARD_DELAY,
            "delay_after_restrike_ms": BOARD_DELAY_AFTER_RESTRIKE,
        },
        "holds_ms": {
            "after_forks": HOLD_AFTER_FORKS_MS,
            "after_restrike": HOLD_AFTER_RESTRIKE_MS,
            "fit": "tombstone_minus_planned medians, Normal desktop: chain (n 6) and double (n 9) less base (n 15); summed when both",
        },
        "fork_board_floor_ms": FORK_BOARD_FLOOR_MS,
        "flap": {"ms": FLAP.0, "modules": FLAP.1, "per_module_ms": FLAP.2, "max_ms": FLAP.3},
    })
}

/// The cadence table `TableInfo` serves.
#[must_use]
pub fn table() -> Value {
    let source = |cadence: &RateCadence| json!({"profile": cadence.profile, "device": "desktop", "sessions": cadence.sessions, "rounds": cadence.rounds});
    json!({
        "source": {
            "campaign": CAMPAIGN,
            "table": BANDS,
            "profiles": {"normal": "normal", "turbo": "fast"},
            "samples": {"normal": source(&NORMAL), "turbo": source(&TURBO)},
            "configured": {
                "extra_spin_after_lightning": {"normal": 4.0, "turbo": 0.0},
                "losing_chips_fade_out_delay": {"normal": 3.0, "turbo": 2.0},
                "note": "the reference bundle's configured values, beside the observed medians served here",
            },
            "note": "observed medians and rows of the bands; C, the allowance, the holds and the floors are EDGE's fit to them (grill Q62–Q66)",
        },
        "units": "seconds",
        "anchors": "from the Commit unless a beat says after the Result; reveal_at stamps the Result",
        "rates": {
            "normal": {"local": local(&NORMAL)},
            "turbo": {"local": local(&TURBO)},
            "ultra": {"local": {"pending": "CM-51"}},
        },
    })
}

/// The planned timeline for 0–9 forks × 0–3 restrikes, which the browser's planner
/// (XLR-10) must match to the millisecond: `fixtures/xxxtreme-lightning-roulette/timeline.json`.
#[must_use]
pub fn timeline_fixture() -> Value {
    let mut spins = Vec::new();
    for restrikes in 0..=3 {
        for forks in 0..=9 {
            let plan = Plan { forks, restrikes };
            let timeline = planned(plan);
            let events: Vec<Value> = timeline
                .events
                .iter()
                .map(|e| json!({"event": e.event, "start_ms": e.start_ms, "end_ms": e.end_ms}))
                .collect();
            spins.push(json!({
                "forks": forks,
                "restrikes": restrikes,
                "branch": plan.branch().name(),
                "within_law": plan.within_law(),
                "board_ms": timeline.board_ms,
                "total_ms": timeline.total_ms,
                "result_model_ms": {
                    "normal": result_model_ms(plan, Rate::Normal),
                    "turbo": result_model_ms(plan, Rate::Turbo),
                },
                "events": events,
            }));
        }
    }
    json!({
        "schema": 1,
        "source": {"campaign": CAMPAIGN, "table": BANDS, "generator": "cadence::timeline_fixture"},
        "units": "ms from the Commit; total_ms from the timeline's start",
        "spins": spins,
    })
}

/// [`timeline_fixture`] as the checked-in file's text.
///
/// # Errors
/// Serialisation failed.
pub fn timeline_fixture_json() -> serde_json::Result<String> {
    serde_json::to_string_pretty(&timeline_fixture()).map(|text| text + "\n")
}
