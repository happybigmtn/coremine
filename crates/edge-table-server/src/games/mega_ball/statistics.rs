//! The statistics drawer's figures for Gilt Ball (MB-11; spec "Statistics", story 56, grill
//! Q152–Q153, F11): from the identity's own compact outcomes at this table, newest first,
//!
//! - each number's count over the twenty balls of every draw (the heat strip), and the hot
//!   and cold five;
//! - how many draws brought one gilt ball and how many two, and each multiplier's count over
//!   every gilt ball, in the authored order (`MULTIPLIER_WEIGHTS`);
//! - the best card's completed lines per draw, in the pay table's steps 0 to 5 and 6+
//!   (`LINE_BASE`);
//! - how many draws a gilt ball gilded a line in, how many it did not, and how many outcomes
//!   predate the record (`gilded` is CR-MB8's addition to the compact outcome).
//!
//! Every family's parts add up to the draws in the window (the numbers to twenty a draw, the
//! multipliers to the gilt balls). The figures describe the past only: [`NOTE`] travels with
//! them. The gilt balls are counted apart from the numbers: a gilt ball is drawn from the 31
//! numbers the twenty left, so it is a different draw.
use crate::protocol::Refusal;
use craps_terminal::mega_ball::rules::{LINE_BASE, MULTIPLIER_WEIGHTS};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// The disclosure line the drawer always shows.
pub const NOTE: &str = "Past draws do not change the next draw.";

/// How many numbers the hot and the cold lists name.
pub const RANKED: usize = 5;

/// The highest ball number.
const NUMBERS: u8 = 51;

/// A number of a hot or cold list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ranked {
    pub number: u8,
    pub count: u32,
}

/// Draws by their count of gilt balls.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GiltPerDraw {
    pub one: u32,
    pub two: u32,
}

/// One multiplier's count over the gilt balls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MultiplierCount {
    pub multiplier: u16,
    pub count: u32,
}

/// One step of the best card's lines (`0` … `5`, `6+`) and the draws at it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LinesCount {
    pub lines: String,
    pub count: u32,
}

/// Draws by whether a gilt ball gilded a line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Gilding {
    pub gilded: u32,
    pub plain: u32,
    /// Outcomes recorded before the compact outcome carried `gilded`.
    pub unrecorded: u32,
}

/// What the statistics drawer shows for a run of draws.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Statistics {
    /// How many draws are counted (the shared view calls them spins).
    pub spins: usize,
    /// Every number's count over the twenty balls of each draw, by number (`1` … `51`).
    pub numbers: BTreeMap<String, u32>,
    /// At most [`RANKED`] numbers that came up, the most first, then the latest seen.
    pub hot: Vec<Ranked>,
    /// [`RANKED`] numbers with the fewest, absent longest first (none without draws).
    pub cold: Vec<Ranked>,
    pub gilt: GiltPerDraw,
    pub multipliers: Vec<MultiplierCount>,
    pub best_lines: Vec<LinesCount>,
    pub gilding: Gilding,
    pub note: &'static str,
}

/// One compact outcome's figures.
struct Draw {
    balls: Vec<u8>,
    gilt: Vec<u16>,
    best_lines: usize,
    gilded: Option<bool>,
}

fn read(outcome: &Value) -> Result<Draw, String> {
    let foreign = || format!("{outcome} is not a Gilt Ball outcome");
    let balls: Vec<u8> = outcome["balls"]
        .as_array()
        .ok_or_else(foreign)?
        .iter()
        .map(|ball| {
            ball.as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=NUMBERS).contains(n))
        })
        .collect::<Option<_>>()
        .ok_or_else(foreign)?;
    let gilt: Vec<u16> = outcome["gilt"]
        .as_array()
        .ok_or_else(foreign)?
        .iter()
        .map(|ball| {
            ball["multiplier"]
                .as_u64()
                .and_then(|m| u16::try_from(m).ok())
        })
        .collect::<Option<_>>()
        .ok_or_else(foreign)?;
    let best_lines = outcome["best_lines"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(foreign)?;
    if balls.len() != 20 || !(1..=2).contains(&gilt.len()) {
        return Err(foreign());
    }
    Ok(Draw {
        balls,
        gilt,
        best_lines,
        gilded: outcome["gilded"].as_bool(),
    })
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The figures for `history`, compact outcomes newest first.
///
/// # Errors
/// An outcome that is not a Gilt Ball compact outcome.
pub fn figures(history: &[Value]) -> Result<Statistics, String> {
    let draws: Vec<Draw> = history.iter().map(read).collect::<Result<_, _>>()?;
    // Each number's count and its latest draw (an index into the newest-first history).
    let seen: Vec<(u8, u32, Option<usize>)> = (1..=NUMBERS)
        .map(|number| {
            let hits = draws.iter().filter(|d| d.balls.contains(&number)).count();
            let latest = draws.iter().position(|d| d.balls.contains(&number));
            (number, count(hits), latest)
        })
        .collect();
    let ranked = |order: Vec<&(u8, u32, Option<usize>)>| -> Vec<Ranked> {
        order
            .into_iter()
            .take(RANKED)
            .map(|(number, count, _)| Ranked {
                number: *number,
                count: *count,
            })
            .collect()
    };
    // Hot: most, then seen latest, only numbers that came. Cold: fewest, then absent longest
    // (never seen before seen long ago). Sorts are stable, so the number order breaks ties.
    let mut hot: Vec<_> = seen.iter().filter(|(_, count, _)| *count > 0).collect();
    hot.sort_by_key(|(_, count, latest)| (std::cmp::Reverse(*count), latest.unwrap_or(usize::MAX)));
    let mut cold: Vec<_> = if draws.is_empty() {
        Vec::new()
    } else {
        seen.iter().collect()
    };
    cold.sort_by_key(|(_, count, latest)| {
        (*count, std::cmp::Reverse(latest.unwrap_or(usize::MAX)))
    });

    let gilt = GiltPerDraw {
        one: count(draws.iter().filter(|d| d.gilt.len() == 1).count()),
        two: count(draws.iter().filter(|d| d.gilt.len() == 2).count()),
    };
    let multipliers = MULTIPLIER_WEIGHTS
        .iter()
        .map(|(multiplier, _)| MultiplierCount {
            multiplier: *multiplier,
            count: count(
                draws
                    .iter()
                    .flat_map(|d| &d.gilt)
                    .filter(|m| *m == multiplier)
                    .count(),
            ),
        })
        .collect();
    // The pay table's steps: 0 … 5 lines, and 6 or more paying as 6.
    let top = LINE_BASE.len() - 1;
    let best_lines = (0..=top)
        .map(|step| LinesCount {
            lines: if step == top {
                format!("{step}+")
            } else {
                step.to_string()
            },
            count: count(
                draws
                    .iter()
                    .filter(|d| d.best_lines.min(top) == step)
                    .count(),
            ),
        })
        .collect();
    let gilding = Gilding {
        gilded: count(draws.iter().filter(|d| d.gilded == Some(true)).count()),
        plain: count(draws.iter().filter(|d| d.gilded == Some(false)).count()),
        unrecorded: count(draws.iter().filter(|d| d.gilded.is_none()).count()),
    };
    Ok(Statistics {
        spins: draws.len(),
        numbers: seen
            .iter()
            .map(|(number, count, _)| (number.to_string(), *count))
            .collect(),
        hot: ranked(hot),
        cold: ranked(cold),
        gilt,
        multipliers,
        best_lines,
        gilding,
        note: NOTE,
    })
}

/// The figures as the module serves them (`GameModule::statistics`).
///
/// # Errors
/// `foreign_outcome` for an outcome that is not Gilt Ball's.
pub fn statistics(history: &[Value]) -> Result<Value, Refusal> {
    let foreign = |reason: String| Refusal::new("foreign_outcome", reason, None);
    let figures = figures(history).map_err(foreign)?;
    serde_json::to_value(figures).map_err(|error| foreign(error.to_string()))
}
