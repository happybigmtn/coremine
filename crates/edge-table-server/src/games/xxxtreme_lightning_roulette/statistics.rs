//! The statistics drawer's figures for Stormglass Roulette (XLR-17; spec "Statistics and
//! favourites", grill Q169-Q171): from the identity's own spins at this table, newest first,
//! American Roulette's families for the European wheel (each pocket's count in the wheel's
//! order, hot and cold five, the colour, parity, dozen and column splits with the zero apart)
//! and what was struck: the times each number was struck, the spins that landed on a struck
//! number, and the largest strike in the window. Every family is read through the rule crate's
//! bets (`Bet::numbers`), so a pocket counts as red here exactly when a red bet would have won
//! on it; every strike figure reads the public outcome's `struck` list (ADR 0001), which already
//! holds each struck number once with its final value and tier.
//!
//! The figures describe the past only: [`NOTE`] travels with them, and nothing here (or on any
//! surface that draws them) offers to bet on them.
use super::outcome::{Outcome, Tier};
use craps_terminal::xxxtreme_lightning_roulette::rules::{Bet, WHEEL};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// The disclosure line the drawer always shows: the wheel's independence and the strikes'.
pub const NOTE: &str =
    "Past spins do not change the next spin. Strikes are drawn fresh every spin.";

/// How many pockets the hot and the cold lists name.
pub const RANKED: usize = 5;

/// One pocket of the heat ring: the spins that landed on it and the spins that struck it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Cell {
    pub pocket: String,
    pub count: u32,
    pub struck: u32,
}

/// One pocket of a hot or cold list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ranked {
    pub pocket: String,
    pub count: u32,
}

/// A family's split of the spins: its parts by name, `zero` holding 0.
pub type Split = BTreeMap<String, u32>;

/// Each family's split.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Distributions {
    pub colour: Split,
    pub parity: Split,
    pub dozen: Split,
    pub column: Split,
}

/// The largest strike in the window: the number, its final value and tier, and how many spins
/// ago it was struck (0 is the newest spin).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Largest {
    pub pocket: String,
    pub value: u16,
    pub tier: Tier,
    pub ago: usize,
}

/// What was struck in the window, beside the per-number counts on the heat ring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Strikes {
    /// Spins whose pocket was struck that spin.
    pub hits: u32,
    /// The largest final value struck (the newest first on a tie); none without spins.
    pub largest: Option<Largest>,
}

/// What the statistics drawer shows for a run of spins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Statistics {
    /// How many spins are counted.
    pub spins: usize,
    /// Every pocket in the wheel's order (0, 32, 15 … 26).
    pub wheel: Vec<Cell>,
    /// At most [`RANKED`] pockets that came up, the most hits first.
    pub hot: Vec<Ranked>,
    /// [`RANKED`] pockets with the fewest hits, absent longest first (none without spins).
    pub cold: Vec<Ranked>,
    pub distributions: Distributions,
    pub strikes: Strikes,
    pub note: &'static str,
}

/// A wheel number from its label.
fn number(label: &str) -> Result<u8, String> {
    label
        .parse::<u8>()
        .ok()
        // `00` parses as 0, but is the American wheel's pocket, not this one's.
        .filter(|n| WHEEL.contains(n) && n.to_string() == label)
        .ok_or_else(|| format!("{label} is not a pocket of the European wheel"))
}

/// One spin as the statistics read it: the pocket, and each struck number with its value and
/// tier.
struct Spin {
    pocket: u8,
    struck: Vec<(u8, u16, Tier)>,
}

impl Spin {
    fn of(outcome: &Value) -> Result<Self, String> {
        let outcome: Outcome =
            serde_json::from_value(outcome.clone()).map_err(|error| error.to_string())?;
        let struck = outcome
            .struck
            .iter()
            .map(|entry| Ok((number(&entry.pocket)?, entry.value, entry.tier)))
            .collect::<Result<_, String>>()?;
        Ok(Self {
            pocket: number(&outcome.pocket)?,
            struck,
        })
    }

    fn struck(&self, n: u8) -> bool {
        self.struck.iter().any(|(number, _, _)| *number == n)
    }
}

/// The part of `parts` whose bet covers `pocket`, or `zero`.
fn part(pocket: u8, parts: &[(&str, Bet)]) -> String {
    parts
        .iter()
        .find(|(_, bet)| bet.numbers().contains(&pocket))
        .map_or_else(|| "zero".to_owned(), |(name, _)| (*name).to_owned())
}

fn split(spins: &[Spin], parts: &[(&str, Bet)]) -> Split {
    let mut split: Split = parts
        .iter()
        .map(|(name, _)| ((*name).to_owned(), 0))
        .collect();
    split.insert("zero".into(), 0);
    for spin in spins {
        *split.entry(part(spin.pocket, parts)).or_default() += 1;
    }
    split
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The figures for `history`, the spins' public outcomes newest first.
///
/// # Errors
/// An outcome that is not this table's, or names a pocket off the European wheel.
pub fn statistics(history: &[Value]) -> Result<Statistics, String> {
    let spins: Vec<Spin> = history.iter().map(Spin::of).collect::<Result<_, _>>()?;
    // Each pocket's count and its latest hit (an index into the newest-first history), in the
    // felt's order (0, then 1 to 36), which breaks the ranks' ties.
    let seen: Vec<(u8, u32, Option<usize>)> = (0..=36)
        .map(|pocket| {
            let landed = spins.iter().filter(|spin| spin.pocket == pocket).count();
            let latest = spins.iter().position(|spin| spin.pocket == pocket);
            (pocket, count(landed), latest)
        })
        .collect();
    let ranked = |order: &[&(u8, u32, Option<usize>)]| -> Vec<Ranked> {
        order
            .iter()
            .take(RANKED)
            .map(|(pocket, count, _)| Ranked {
                pocket: pocket.to_string(),
                count: *count,
            })
            .collect()
    };
    // Hot: most hits, then the latest hit first, and only pockets that came up. Cold: fewest
    // hits, then absent longest (never seen before seen long ago); with no spins, nothing.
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
    let wheel = WHEEL
        .iter()
        .map(|&pocket| Cell {
            pocket: pocket.to_string(),
            count: count(spins.iter().filter(|spin| spin.pocket == pocket).count()),
            struck: count(spins.iter().filter(|spin| spin.struck(pocket)).count()),
        })
        .collect();
    let mut largest: Option<Largest> = None;
    for (ago, spin) in spins.iter().enumerate() {
        for &(pocket, value, tier) in &spin.struck {
            if largest.as_ref().is_none_or(|best| value > best.value) {
                largest = Some(Largest {
                    pocket: pocket.to_string(),
                    value,
                    tier,
                    ago,
                });
            }
        }
    }
    Ok(Statistics {
        spins: spins.len(),
        wheel,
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
        strikes: Strikes {
            hits: count(spins.iter().filter(|spin| spin.struck(spin.pocket)).count()),
            largest,
        },
        note: NOTE,
    })
}
