//! The statistics drawer's figures for American Roulette (spec "Statistics and favourites"):
//! from the identity's own spins at this table, newest first, each pocket's count (the wheel
//! heat ring), hot and cold five, and the red/black, odd/even, dozen and column
//! distributions, each with the zeros counted apart so its parts add up to the spins. Every
//! family is read through the table's own bets (`Bet::numbers`), so a pocket counts as red
//! here exactly when a red bet would have won on it.
//!
//! The figures describe the past only: [`NOTE`] travels with them, and nothing here (or on
//! any surface that draws them) offers to bet on them.
use super::roster;
use craps_terminal::american_roulette::rules::{Bet, Pocket};
use serde::Serialize;
use std::collections::BTreeMap;

/// The disclosure line the drawer always shows.
pub const NOTE: &str = "Past spins do not change the next spin.";

/// How many pockets the hot and the cold lists name.
pub const RANKED: usize = 5;

/// One pocket of a hot or cold list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ranked {
    pub pocket: String,
    pub count: u32,
}

/// A family's split of the spins: its parts by name, `zero` holding 0 and 00.
pub type Split = BTreeMap<String, u32>;

/// Each family's split.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Distributions {
    pub colour: Split,
    pub parity: Split,
    pub dozen: Split,
    pub column: Split,
}

/// What the statistics drawer shows for a run of spins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Statistics {
    /// How many spins are counted.
    pub spins: usize,
    /// Every pocket's count, by label (`0`, `00`, `1` … `36`).
    pub pockets: BTreeMap<String, u32>,
    /// At most [`RANKED`] pockets that came up, the most hits first.
    pub hot: Vec<Ranked>,
    /// [`RANKED`] pockets with the fewest hits, absent longest first (none without spins).
    pub cold: Vec<Ranked>,
    pub distributions: Distributions,
    pub note: &'static str,
}

/// The pocket labelled `label`, if it is on the wheel.
fn pocket(label: &str) -> Option<Pocket> {
    match roster::bet(&format!("straight-{label}")) {
        Some(Bet::Straight(pocket)) => Some(pocket),
        _ => None,
    }
}

/// The part of `parts` whose bet covers `pocket`, or `zero`.
fn part(pocket: Pocket, parts: &[(&str, Bet)]) -> String {
    parts
        .iter()
        .find(|(_, bet)| bet.numbers().contains(&pocket))
        .map_or_else(|| "zero".to_owned(), |(name, _)| (*name).to_owned())
}

fn split(spins: &[Pocket], parts: &[(&str, Bet)]) -> Split {
    let mut split: Split = parts
        .iter()
        .map(|(name, _)| ((*name).to_owned(), 0))
        .collect();
    split.insert("zero".into(), 0);
    for pocket in spins {
        *split.entry(part(*pocket, parts)).or_default() += 1;
    }
    split
}

/// The figures for `history`, the spins' pocket labels newest first.
///
/// # Errors
/// A label that is not a pocket of the American wheel.
pub fn statistics(history: &[String]) -> Result<Statistics, String> {
    let spins: Vec<Pocket> = history
        .iter()
        .map(|label| pocket(label).ok_or_else(|| format!("{label} is not an American pocket")))
        .collect::<Result<_, _>>()?;
    // Each pocket's count and its latest hit (an index into the newest-first history).
    let seen: Vec<(Pocket, u32, Option<usize>)> = roster::felt_order()
        .map(|pocket| {
            let count = spins.iter().filter(|spin| **spin == pocket).count();
            let latest = spins.iter().position(|spin| *spin == pocket);
            (pocket, u32::try_from(count).unwrap_or(u32::MAX), latest)
        })
        .collect();
    let ranked = |order: &[&(Pocket, u32, Option<usize>)]| -> Vec<Ranked> {
        order
            .iter()
            .take(RANKED)
            .map(|(pocket, count, _)| Ranked {
                pocket: pocket.label(),
                count: *count,
            })
            .collect()
    };
    // Hot: most hits, then the latest hit first, and only pockets that came up. Cold: fewest
    // hits, then absent longest (never seen before seen long ago); with no spins, nothing.
    // Sorts are stable, so the felt's order breaks ties.
    let mut hot: Vec<_> = seen.iter().filter(|(_, count, _)| *count > 0).collect();
    hot.sort_by_key(|(_, count, latest)| (std::cmp::Reverse(*count), latest.unwrap_or(usize::MAX)));
    let mut cold: Vec<_> = if spins.is_empty() {
        Vec::new()
    } else {
        seen.iter().collect()
    };
    cold.sort_by_key(|(_, count, latest)| {
        (*count, std::cmp::Reverse(latest.map_or(usize::MAX, |l| l)))
    });
    Ok(Statistics {
        spins: spins.len(),
        pockets: seen
            .iter()
            .map(|(pocket, count, _)| (pocket.label(), *count))
            .collect(),
        hot: ranked(&hot),
        cold: ranked(&cold),
        distributions: Distributions {
            colour: split(&spins, &[("red", Bet::Red), ("black", Bet::Black)]),
            parity: split(&spins, &[("odd", Bet::Odd), ("even", Bet::Even)]),
            dozen: split(
                &spins,
                &[
                    ("1", Bet::Dozen(1)),
                    ("2", Bet::Dozen(2)),
                    ("3", Bet::Dozen(3)),
                ],
            ),
            column: split(
                &spins,
                &[
                    ("1", Bet::Column(1)),
                    ("2", Bet::Column(2)),
                    ("3", Bet::Column(3)),
                ],
            ),
        },
        note: NOTE,
    })
}
