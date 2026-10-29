//! The one Run executor's state and arithmetic (spec "The Run composer and committed Runs";
//! ADRs 0005, 0006, 0011, 0018): what the server keeps of the open Run, the identity budgets
//! a Run is checked against, the hour's usage, and the summary every Run ends on. The
//! executor itself is [`crate::server::TableServer`]'s `run`, `tick` and the Run commands;
//! nothing here prices a round or moves money (that is the backend's Run quote and session).
pub use crate::protocol::Origin;
use crate::protocol::{Budget, Unit};
use craps_terminal::economy::clock::HOUR_SECONDS;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How long a browser-started Run's writer tab may be hidden before the Run pauses at the
/// next round boundary (spec "Hidden tabs", on the local ledger).
pub const HIDDEN_PAUSE_MS: u64 = 2_000;

/// How long a projection's `projection_id` binds a Run (spec "The agent protocol").
pub const PROJECTION_TTL_SECONDS: i64 = 60;

/// The projections a session remembers for `run`, newest last.
pub const PROJECTIONS_KEPT: usize = 32;

/// The most rounds one tick plays: one, so a finishing Run (up to D130's 10,000 rounds) lets
/// the server answer between its rounds, a stop ends it before its next round, and every
/// session's Run advances in turn. The runtime ticks again at once while a tick took a step.
pub const ROUNDS_PER_TICK: usize = 1;

/// The identity budgets a Run is checked against (spec "Identity budgets"), enforced by the
/// Table Server whatever the client asks; `None` is unbounded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunBudgets {
    pub longest_run: Option<u32>,
    pub max_profit_per_edge_hour: Option<i64>,
    pub books_per_edge_hour: Option<u64>,
}

/// What the identity has used of its hourly budgets in the EDGE hour that started at
/// `hour` (Unix seconds).
#[derive(Clone, Copy, Debug, Default)]
pub struct HourUsage {
    hour: i64,
    books: u64,
    max_profit: i64,
}

fn hour_start(now: i64) -> i64 {
    now.div_euclid(HOUR_SECONDS) * HOUR_SECONDS
}

impl HourUsage {
    fn roll(&mut self, now: i64) {
        let hour = hour_start(now);
        if hour != self.hour {
            *self = Self {
                hour,
                ..Self::default()
            };
        }
    }

    /// Counts one admitted book with `max_profit`.
    pub fn count(&mut self, now: i64, max_profit: i64) {
        self.roll(now);
        self.books = self.books.saturating_add(1);
        self.max_profit = self.max_profit.saturating_add(max_profit);
    }

    /// Charges a started Run's whole Σ max profit to this hour, as the local ledger charges
    /// it to A2's room at acceptance (D83); its rounds then add no more.
    pub fn charge_run(&mut self, now: i64, sum_max_profit: i64) {
        self.roll(now);
        self.max_profit = self.max_profit.saturating_add(sum_max_profit);
    }

    /// Whether `max_profit` more fits `budget` this hour.
    ///
    /// # Errors
    /// It does not: `budget{max_profit_per_edge_hour, used, remaining, resets_at}`.
    pub fn max_profit_fits(
        &mut self,
        now: i64,
        budget: Option<i64>,
        max_profit: i64,
    ) -> Result<(), Budget> {
        let Some(limit) = budget else { return Ok(()) };
        self.roll(now);
        let remaining = limit.saturating_sub(self.max_profit).max(0);
        if max_profit <= remaining {
            return Ok(());
        }
        Err(Budget {
            rule: "max_profit_per_edge_hour".into(),
            used: u64::try_from(self.max_profit.max(0)).unwrap_or(u64::MAX),
            remaining: u64::try_from(remaining).unwrap_or(0),
            resets_at: Some(self.hour + HOUR_SECONDS),
        })
    }

    /// Whether `books` more books fit `budget` this hour.
    ///
    /// # Errors
    /// They do not: `budget{books_per_edge_hour, used, remaining, resets_at}`.
    pub fn books_fit(&mut self, now: i64, budget: Option<u64>, books: u64) -> Result<(), Budget> {
        let Some(limit) = budget else { return Ok(()) };
        self.roll(now);
        let remaining = limit.saturating_sub(self.books);
        if books <= remaining {
            return Ok(());
        }
        Err(Budget {
            rule: "books_per_edge_hour".into(),
            used: self.books,
            remaining,
            resets_at: Some(self.hour + HOUR_SECONDS),
        })
    }
}

/// The longest-Run budget's refusal of `runs`.
#[must_use]
pub fn longest_run(budget: Option<u32>, runs: u32) -> Option<Budget> {
    let limit = budget?;
    (runs > limit).then(|| Budget {
        rule: "longest_run".into(),
        used: 0,
        remaining: u64::from(limit),
        resets_at: None,
    })
}

/// The rounds of a Run that start in this EDGE hour, at most: one every `slot_ms` of the
/// presentation clock from now (the server's own pace), the first at once.
#[must_use]
pub fn rounds_this_hour(now: i64, runs: u32, slot_ms: u64) -> u64 {
    let left_ms = u64::try_from(hour_start(now) + HOUR_SECONDS - now).unwrap_or(0) * 1_000;
    let fit = left_ms
        .checked_div(slot_ms.max(1))
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    fit.min(u64::from(runs))
}

/// One step the executor takes on its own clock, recorded in the transcript as its own
/// command (`run_step`) so a replay repeats exactly the steps the server took.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStep {
    /// Admit and play the next round.
    Round,
    /// The writer's tab has been hidden for [`HIDDEN_PAUSE_MS`]: hold before the next round.
    HiddenPause,
}

/// A projection `project` answered, kept so `run` can bind to it.
#[derive(Clone, Debug)]
pub struct Issued {
    pub id: String,
    /// Economic time it was issued, Unix seconds.
    pub at: i64,
    /// The `project` reply's `ok` value, which `run` returns on acceptance.
    pub reply: Value,
    /// The band at each checkpoint: (rounds, p05, p95).
    pub band: Vec<(u32, i64, i64)>,
}

impl Issued {
    #[must_use]
    pub fn new(id: String, at: i64, reply: Value) -> Self {
        let band = reply["projection"]["points"]
            .as_array()
            .map(|points| {
                points
                    .iter()
                    .filter_map(|p| {
                        Some((
                            u32::try_from(p["run"].as_u64()?).ok()?,
                            p["p05"].as_i64()?,
                            p["p95"].as_i64()?,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            id,
            at,
            reply,
            band,
        }
    }
}

/// The open Run as the executor keeps it.
#[derive(Clone, Debug)]
pub struct OpenRun {
    pub run: u64,
    pub runs: u32,
    pub played: u32,
    pub origin: Origin,
    /// C of the whole Run, exactly, as the backend quoted it.
    pub expected_cost: String,
    pub net: i64,
    /// The projection's band at its checkpoints, for the summary's 90% range.
    pub band: Vec<(u32, i64, i64)>,
    pub next_at: u64,
    pub paused: bool,
    pub finishing: bool,
}

/// An exact `n/d` (or `n`) string.
fn ratio(text: &str) -> Option<(i128, i128)> {
    let (n, d) = text.split_once('/').unwrap_or((text, "1"));
    let (n, d): (i128, i128) = (n.trim().parse().ok()?, d.trim().parse().ok()?);
    (d > 0).then_some((n, d))
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

/// −C × `played` / `runs` of a Run whose whole C is `cost`, exactly, in lowest terms
/// (checked: `None` on overflow).
#[must_use]
pub fn expected_net(cost: &str, played: u32, runs: u32) -> Option<(i128, i128)> {
    let (n, d) = ratio(cost)?;
    let num = n.checked_mul(i128::from(played))?.checked_neg()?;
    let den = d.checked_mul(i128::from(runs.max(1)))?;
    let g = gcd(num, den);
    Some((num / g, den / g))
}

/// An exact ratio as text: `n/d`, or `n` for a whole number.
#[must_use]
pub fn ratio_text((n, d): (i128, i128)) -> String {
    if d == 1 {
        n.to_string()
    } else {
        format!("{n}/{d}")
    }
}

/// `amount` atomic units in whole coins to the unit's precision, with a true minus sign:
/// `−24.10`. Exact ratios round half away from zero.
#[must_use]
pub fn coins((n, d): (i128, i128), unit: &Unit) -> String {
    let per = i128::from(unit.atomic_per_unit.max(1));
    let places = per.to_string().len().saturating_sub(1);
    // Atomic units, rounded half away from zero.
    let atomic = (n.abs() * 2 + d) / (2 * d);
    let sign = if n < 0 && atomic != 0 { "−" } else { "" };
    if places == 0 {
        return format!("{sign}{atomic}");
    }
    format!("{sign}{}.{:0places$}", atomic / per, atomic % per)
}

/// The summary's sentence: `×1000 · Net −24.10 · expected −31.58 · inside the 90% range`,
/// worded the same for a gain or a loss; a Run that stopped short says so first.
#[must_use]
pub fn sentence(
    runs: u32,
    net: i64,
    expected: Option<(i128, i128)>,
    inside: Option<bool>,
    stopped: Option<(u32, &str)>,
    unit: &Unit,
) -> String {
    let mut parts = Vec::new();
    if let Some((before, reason)) = stopped {
        parts.push(format!("Run stopped before round {before}: {reason}"));
    }
    parts.push(format!("×{runs}"));
    parts.push(format!("Net {}", coins((i128::from(net), 1), unit)));
    parts.push(match expected {
        Some(expected) => format!("expected {}", coins(expected, unit)),
        None => "expected —".into(),
    });
    match inside {
        Some(true) => parts.push("inside the 90% range".into()),
        Some(false) => parts.push("outside the 90% range".into()),
        None => {}
    }
    parts.join(" · ")
}

/// Whether `net` after `played` rounds is inside the band's 5–95% range, if the band has a
/// checkpoint there.
#[must_use]
pub fn inside(band: &[(u32, i64, i64)], played: u32, net: i64) -> Option<bool> {
    band.iter()
        .find(|(run, _, _)| *run == played)
        .map(|(_, p05, p95)| (*p05..=*p95).contains(&net))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmloc() -> Unit {
        Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        }
    }

    #[test]
    fn the_summary_sentence_reads_the_same_for_a_gain_or_a_loss() {
        let unit = cmloc();
        let expected = expected_net("3158", 1000, 1000);
        assert_eq!(
            sentence(1000, -2410, expected, Some(true), None, &unit),
            "×1000 · Net −24.10 · expected −31.58 · inside the 90% range"
        );
        assert_eq!(
            sentence(1000, 2410, expected, Some(false), None, &unit),
            "×1000 · Net 24.10 · expected −31.58 · outside the 90% range"
        );
    }

    #[test]
    fn an_expected_net_is_minus_c_for_the_rounds_played_exactly() {
        assert_eq!(expected_net("1000/19", 10, 10), Some((-1000, 19)));
        assert_eq!(expected_net("1000/19", 4, 10), Some((-400, 19)));
        assert_eq!(coins((-1000, 19), &cmloc()), "−0.53");
        assert_eq!(
            expected_net(&format!("{}/1", i128::MAX), 2, 2),
            None,
            "checked"
        );
    }

    #[test]
    fn a_stopped_run_says_where_it_stopped_and_why_first() {
        let text = sentence(
            10,
            -300,
            expected_net("1000/19", 3, 10),
            None,
            Some((4, "A2 hourly max profit")),
            &cmloc(),
        );
        assert_eq!(
            text,
            "Run stopped before round 4: A2 hourly max profit · ×10 · Net −3.00 · expected −0.16"
        );
    }
}
