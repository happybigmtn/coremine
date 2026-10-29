//! The Lantern Wheel's statistics (spec "Statistics", stories 52 and 53, grill Q35): over the
//! identity's own rounds at this table, newest first, each sector's stops (every landing) and
//! rounds (one per commit: a number's wins, a bonus sector's rounds it showed in) beside its
//! expected share, the rounds since it last landed, and the chains seen with the largest
//! boost. Shares are read from the published wheel (`wheel::SECTORS`): a sector's share of
//! stops is its panes in all 54; a number wins a round at its panes in the numbered panes
//! (a bonus stop spins again); a bonus sector shows in a round at its panes in its own and the
//! numbered panes (the stops before the first number are the other bonus sector).
//!
//! The figures describe the past only: [`NOTE`] travels with them, and no word here ranks a
//! sector as due or lucky (F11).
use super::roster::{sector_label, target_id};
use craps_terminal::dream_catcher::{
    rules::{Bet, Round, Sector},
    wheel::SECTORS,
};
use serde::Serialize;
use serde_json::Value;

/// The disclosure line the drawer always shows.
pub const NOTE: &str = "Past rounds do not change the next round.";

/// One sector's row.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SectorRow {
    /// The sector's ID: a number's target ID, or `x2` / `x7`.
    pub sector: String,
    /// The printed label: `1` … `40`, `2X`, `7X`.
    pub label: String,
    /// How many of the wheel's 54 panes show it.
    pub panes: u32,
    pub stops: u32,
    /// Its expected share of stops, `[panes, 54]`.
    pub stop_share: [u32; 2],
    /// `stops` expected at that share over the counted stops, to one decimal.
    pub expected_stops: f64,
    pub rounds: u32,
    /// Its expected share of rounds, `[panes, panes it competes with]`.
    pub round_share: [u32; 2],
    /// `rounds` expected at that share over the counted rounds, to one decimal.
    pub expected_rounds: f64,
    /// Rounds since it last landed (0: the newest round); absent when it never did.
    pub since: Option<usize>,
}

/// The chains seen: rounds with a bonus stop, the most bonus stops in one, the largest boost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Chains {
    pub seen: u32,
    pub longest: u32,
    pub largest_boost: u64,
}

/// What the statistics drawer shows for a run of rounds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Statistics {
    /// How many rounds are counted (the shell's count).
    pub spins: usize,
    /// How many stops those rounds made.
    pub stops: usize,
    /// One row per sector, numbers in wheel value order, then ×2 and ×7.
    pub sectors: Vec<SectorRow>,
    pub chains: Chains,
    pub note: &'static str,
}

/// The sectors in the drawer's order.
fn sectors() -> Vec<Sector> {
    Bet::ALL
        .into_iter()
        .map(Sector::Number)
        .chain([Sector::Multiplier(2), Sector::Multiplier(7)])
        .collect()
}

fn panes(sector: Sector) -> u32 {
    u32::try_from(SECTORS.iter().filter(|s| **s == sector).count()).unwrap_or(0)
}

fn sector_of(label: &str) -> Option<Sector> {
    sectors().into_iter().find(|s| sector_label(*s) == label)
}

/// A count expected at `share` of `total`, to one decimal.
#[expect(clippy::cast_precision_loss, reason = "counts of at most 500 rounds")]
fn expected(total: usize, [of, within]: [u32; 2]) -> f64 {
    if within == 0 {
        return 0.0;
    }
    (total as f64 * f64::from(of) / f64::from(within) * 10.0).round() / 10.0
}

/// The figures for `history`, the public outcomes newest first.
///
/// # Errors
/// An outcome whose stops are not the Lantern Wheel's.
pub fn statistics(history: &[Value]) -> Result<Statistics, String> {
    let rounds: Vec<Vec<Sector>> = history
        .iter()
        .map(|outcome| {
            let spins = outcome["spins"]
                .as_array()
                .ok_or_else(|| format!("{outcome} is not a Lantern Wheel round"))?;
            spins
                .iter()
                .map(|stop| {
                    stop["sector"]
                        .as_str()
                        .and_then(sector_of)
                        .ok_or_else(|| format!("{stop} is not a Lantern Wheel stop"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<_, _>>()?;
    let stops: usize = rounds.iter().map(Vec::len).sum();
    let numbered: u32 = Bet::ALL
        .into_iter()
        .map(|bet| panes(Sector::Number(bet)))
        .sum();
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let rows = sectors()
        .into_iter()
        .map(|sector| {
            let own = panes(sector);
            let stop_share = [own, count(SECTORS.len())];
            let round_share = match sector {
                Sector::Number(_) => [own, numbered],
                Sector::Multiplier(_) => [own, own + numbered],
            };
            let landed = rounds.iter().flatten().filter(|s| **s == sector).count();
            let with = rounds.iter().filter(|r| r.contains(&sector)).count();
            SectorRow {
                sector: match sector {
                    Sector::Number(bet) => target_id(bet),
                    Sector::Multiplier(_) => sector_label(sector),
                },
                label: sector.label(),
                panes: own,
                stops: count(landed),
                stop_share,
                expected_stops: expected(stops, stop_share),
                rounds: count(with),
                round_share,
                expected_rounds: expected(rounds.len(), round_share),
                since: rounds.iter().position(|r| r.contains(&sector)),
            }
        })
        .collect();
    let bonus = |round: &Vec<Sector>| {
        round
            .iter()
            .filter(|s| matches!(s, Sector::Multiplier(_)))
            .count()
    };
    // The boost is the rule crate's own product of the round's bonus stops.
    let boost = |round: &Vec<Sector>| {
        Round {
            spins: round.clone(),
        }
        .multiplier()
    };
    Ok(Statistics {
        spins: rounds.len(),
        stops,
        sectors: rows,
        chains: Chains {
            seen: count(rounds.iter().filter(|r| bonus(r) > 0).count()),
            longest: count(rounds.iter().map(bonus).max().unwrap_or(0)),
            largest_boost: rounds.iter().map(boost).max().unwrap_or(1),
        },
        note: NOTE,
    })
}
