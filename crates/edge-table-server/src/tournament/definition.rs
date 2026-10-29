//! Tournament definitions (spec "Definitions and the schedule"): `tournaments.json` in the
//! state directory, validated at load with the reason shown on `/status`, and the schedule
//! of instances they produce. An invalid definition never schedules.
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The definitions file in the state directory.
pub const FILE: &str = "tournaments.json";

/// The starting stack in T1: the local opening deposit, 1,000.00 (D80).
pub const S0: i64 = 100_000;

/// The window in T1, seconds.
pub const DURATION_S: u64 = 600;

/// The countdown, seconds.
pub const COUNTDOWN_S: u64 = 10;

/// The largest field until the payout table lands (TM-05): up to 5 entrants the frozen table
/// pays the whole pool to first (Q145).
pub const N_MAX_CAP: usize = 5;

/// What a span adds after the horn: the settling and results margin (spec "Span").
pub const SPAN_TAIL_S: u64 = 120;

/// The games in tournaments in this slice (every other game is `tournament_excluded`).
pub const ELIGIBLE: [&str; 1] = ["american-roulette"];

/// The reference's marks (games-local ADR 0008) that name no game of this repository, never
/// in a definition's name. (The two that are also game names stay in the marks test, since no
/// file outside a game's slot may name a game.)
const MARKS: [&str; 5] = [
    "first person",
    "evolution",
    "lightning",
    "xxxtreme",
    "golden wealth",
];

/// Who may enter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntrantLabel {
    #[default]
    Any,
    Human,
    Agent,
}

impl EntrantLabel {
    /// Whether an identity labelled `label` (`human` or `agent`) may enter.
    #[must_use]
    pub fn admits(self, label: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Human => label == "human",
            Self::Agent => label == "agent",
        }
    }
}

fn yes() -> bool {
    true
}
fn default_buy_in() -> i64 {
    1_000
}
fn default_s0() -> i64 {
    S0
}
fn default_duration() -> u64 {
    DURATION_S
}
fn default_countdown() -> u64 {
    COUNTDOWN_S
}
fn default_sigma() -> i64 {
    10_000
}
fn default_n_min() -> usize {
    2
}
fn default_n_max() -> usize {
    N_MAX_CAP
}
fn default_every() -> u64 {
    15
}
fn default_lead() -> u64 {
    15
}

/// One definition, as `tournaments.json` holds it (amounts in atomic units).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// The buy-in in atomic CMLOC: a whole number of CMLOC from 1 to 100.
    #[serde(default = "default_buy_in")]
    pub buy_in: i64,
    #[serde(default = "default_s0")]
    pub s0: i64,
    #[serde(default = "default_duration")]
    pub duration_s: u64,
    #[serde(default = "default_countdown")]
    pub countdown_s: u64,
    /// The risk cap `σ_max` in atomic points.
    #[serde(default = "default_sigma")]
    pub sigma_max: i64,
    /// The games; absent: every eligible game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub games: Option<Vec<String>>,
    #[serde(default)]
    pub label: EntrantLabel,
    #[serde(default = "default_n_min")]
    pub n_min: usize,
    #[serde(default = "default_n_max")]
    pub n_max: usize,
    #[serde(default = "default_every")]
    pub every_minutes: u64,
    #[serde(default = "default_lead")]
    pub lead_minutes: u64,
    #[serde(default)]
    pub start_when_full: bool,
}

/// The file's shape.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    definitions: Vec<Definition>,
}

impl Definition {
    /// The shipped default (Q140): "Open", every 15 minutes on the quarter hour, 10.00 CMLOC,
    /// any label, every eligible game, `σ_max` 100, a 15-minute lead; `n_max` 5 until TM-05.
    #[must_use]
    pub fn open() -> Self {
        Self {
            id: "open".into(),
            name: "Open".into(),
            enabled: true,
            buy_in: default_buy_in(),
            s0: S0,
            duration_s: DURATION_S,
            countdown_s: COUNTDOWN_S,
            sigma_max: default_sigma(),
            games: None,
            label: EntrantLabel::Any,
            n_min: 2,
            n_max: N_MAX_CAP,
            every_minutes: 15,
            lead_minutes: 15,
            start_when_full: false,
        }
    }

    /// The games this definition plays.
    #[must_use]
    pub fn games(&self) -> Vec<String> {
        self.games
            .clone()
            .unwrap_or_else(|| ELIGIBLE.iter().map(|g| (*g).to_owned()).collect())
    }

    /// Why the definition cannot run, or `Ok`.
    ///
    /// # Errors
    /// The first rule it breaks, as the reason `/status` shows.
    pub fn validate(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty()
            && self.id.len() <= 24
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let lower = self.name.to_lowercase();
        let checks: [(bool, String); 14] = [
            (id_ok, "id is 1-24 of a-z, 0-9 and -".into()),
            (
                !self.name.trim().is_empty() && self.name.chars().count() <= 40,
                "name is 1-40 characters".into(),
            ),
            (
                !MARKS.iter().any(|mark| lower.contains(mark)),
                "name carries a mark of the reference (ADR 0008)".into(),
            ),
            (
                (100..=10_000).contains(&self.buy_in) && self.buy_in % 100 == 0,
                "buy_in is a whole number of CMLOC from 1 to 100 (100 to 10,000 atomic)".into(),
            ),
            (
                self.s0 == S0,
                format!("s0 must be the local opening deposit, {S0}"),
            ),
            (
                self.duration_s == DURATION_S,
                format!("duration_s must be {DURATION_S} in T1"),
            ),
            (
                self.countdown_s == COUNTDOWN_S,
                format!("countdown_s must be {COUNTDOWN_S}"),
            ),
            (
                (1_000..=50_000).contains(&self.sigma_max),
                "sigma_max is 1,000 to 50,000 atomic points".into(),
            ),
            (
                self.games().iter().all(|g| ELIGIBLE.contains(&g.as_str()))
                    && !self.games().is_empty(),
                format!(
                    "games must be a non-empty subset of the games in tournaments: {}",
                    ELIGIBLE.join(", ")
                ),
            ),
            (
                self.n_min >= 2 && self.n_min <= self.n_max,
                "n_min is at least 2 and at most n_max".into(),
            ),
            (
                self.n_max <= N_MAX_CAP,
                format!("n_max is at most {N_MAX_CAP} until the payout table lands (TM-05)"),
            ),
            (
                self.every_minutes >= 13 && 1_440 % self.every_minutes == 0,
                "every_minutes divides 1,440 and is at least 13".into(),
            ),
            (
                self.lead_minutes >= 1 && self.lead_minutes <= self.every_minutes,
                "lead_minutes is 1 to every_minutes".into(),
            ),
            (
                !self.start_when_full,
                "start_when_full arrives with the schedule ticket (TM-19)".into(),
            ),
        ];
        match checks.into_iter().find(|(ok, _)| !ok) {
            Some((_, reason)) => Err(format!("{}: {reason}", self.id)),
            None => Ok(()),
        }
    }

    /// The scheduled start of the instance whose registration is open at `wall_ms`, if one
    /// is: the slot S with S − lead ≤ wall < S.
    #[must_use]
    pub fn open_slot(&self, wall_ms: u64) -> Option<u64> {
        let every = self.every_minutes * 60_000;
        let lead = self.lead_minutes * 60_000;
        let next = (wall_ms / every + 1) * every;
        (next - lead <= wall_ms).then_some(next)
    }

    /// The next slot whose registration has not opened at `wall_ms`.
    #[must_use]
    pub fn scheduled_slot(&self, wall_ms: u64) -> u64 {
        let every = self.every_minutes * 60_000;
        let lead = self.lead_minutes * 60_000;
        let mut slot = (wall_ms / every + 1) * every;
        while slot - lead <= wall_ms {
            slot += every;
        }
        slot
    }

    /// An instance's span on the wall clock: [registration open, S + countdown + window +
    /// 120 s] (spec "Span").
    #[must_use]
    pub fn span(&self, slot_ms: u64) -> (u64, u64) {
        (
            slot_ms - self.lead_minutes * 60_000,
            slot_ms + (self.countdown_s + self.duration_s + SPAN_TAIL_S) * 1_000,
        )
    }
}

/// The definitions in `dir`'s `tournaments.json` (the shipped default when there is none) and
/// the reasons any were refused.
#[must_use]
pub fn load(dir: &Path) -> (Vec<Definition>, Vec<String>) {
    let path = dir.join(FILE);
    let definitions = match std::fs::read_to_string(&path) {
        Err(_) => vec![Definition::open()],
        Ok(text) => match serde_json::from_str::<File>(&text) {
            Ok(file) => file.definitions,
            Err(error) => return (Vec::new(), vec![format!("{FILE}: {error}")]),
        },
    };
    let mut valid = Vec::new();
    let mut errors = Vec::new();
    for definition in definitions {
        if valid.iter().any(|d: &Definition| d.id == definition.id) {
            errors.push(format!("{}: the id is defined twice", definition.id));
            continue;
        }
        match definition.validate() {
            Ok(()) if definition.enabled => valid.push(definition),
            Ok(()) => {}
            Err(reason) => errors.push(reason),
        }
    }
    (valid, errors)
}

/// `yyyymmddThhmm` of a Unix millisecond instant, in UTC.
#[must_use]
pub fn utc_slot(ms: u64) -> String {
    let seconds = ms / 1_000;
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let of_day = seconds % 86_400;
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}",
        of_day / 3_600,
        of_day % 3_600 / 60
    )
}

/// An instance's id: `<definition-id>-<UTC slot>`, such as `open-20261022T1415`.
#[must_use]
pub fn instance_id(definition: &str, slot_ms: u64) -> String {
    format!("{definition}-{}", utc_slot(slot_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_ids_name_the_utc_slot() {
        // 2026-10-22T14:15:00Z.
        assert_eq!(instance_id("open", 1_792_678_500_000), "open-20261022T1415");
        assert_eq!(utc_slot(0), "19700101T0000");
    }

    #[test]
    fn the_shipped_default_is_valid_and_capped_at_five() {
        assert_eq!(Definition::open().validate(), Ok(()));
        let wide = Definition {
            n_max: 6,
            ..Definition::open()
        };
        assert!(wide.validate().is_err_and(|e| e.contains("TM-05")));
    }

    #[test]
    fn each_rule_refuses_with_its_reason() {
        let bad = [
            Definition {
                buy_in: 1_050,
                ..Definition::open()
            },
            Definition {
                duration_s: 300,
                ..Definition::open()
            },
            Definition {
                every_minutes: 7,
                ..Definition::open()
            },
            Definition {
                games: Some(vec!["no-such-game".into()]),
                ..Definition::open()
            },
            Definition {
                name: "Lightning Cup".into(),
                ..Definition::open()
            },
            Definition {
                n_min: 1,
                ..Definition::open()
            },
        ];
        for definition in bad {
            assert!(definition.validate().is_err(), "{definition:?}");
        }
    }

    #[test]
    fn registration_opens_one_lead_before_the_slot() {
        let open = Definition::open();
        let quarter = 15 * 60_000;
        // Every instant is inside exactly one registration window with a 15-minute lead.
        assert_eq!(open.open_slot(quarter * 4), Some(quarter * 5));
        assert_eq!(open.open_slot(quarter * 5 - 1), Some(quarter * 5));
        let short = Definition {
            lead_minutes: 5,
            ..Definition::open()
        };
        assert_eq!(short.open_slot(quarter * 4), None);
        assert_eq!(short.open_slot(quarter * 5 - 5 * 60_000), Some(quarter * 5));
        assert_eq!(short.scheduled_slot(quarter * 4), quarter * 5);
    }
}
