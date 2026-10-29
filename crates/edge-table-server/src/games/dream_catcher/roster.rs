//! The Lantern Wheel's roster artifact (ADR DC-0001, grill Q25–Q26, Q31): the six numbers as
//! wager targets, the `all` bundle (ALL SIX) and the wheel's 54 panes in `wheel::SECTORS`
//! order. The browser builds its board and its wheel from this file and holds neither of its
//! own; a test keeps `artifacts/dream-catcher-roster.json` equal to [`artifact_json`].
use craps_terminal::dream_catcher::{
    economy::family,
    rules::{Bet, Sector, CHIPS, STAKE_QUANTUM},
    wheel::SECTORS,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;

/// The bundle target that places the chip on every number as one edit.
pub const ALL: &str = "all";

/// The whole roster.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    /// Where the roster comes from, so a reader can find the single source.
    pub source: String,
    pub table: TableRules,
    pub targets: Vec<RosterTarget>,
    /// Each bundle target and the targets it places on.
    pub bundles: BTreeMap<String, Vec<String>>,
    /// The wheel's panes in order (EDGE's choice, ADR DC-0001): a target ID for a number,
    /// `x2` or `x7` for a bonus pane.
    pub wheel: Vec<String>,
}

/// The table's stake rules, in cents of the local unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    pub stake_quantum: i64,
    /// The whole-book maximum: every number's maximum together (the table has none of its
    /// own, `dream_catcher::economy::rules`).
    pub table_limit: i64,
    pub chips: Vec<i64>,
}

/// One number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    pub id: String,
    /// The wager-ledger family the economy prices it as.
    pub family: String,
    pub label: String,
    /// The profit ratio paid on a win before any boost, `n` in `n:1`.
    pub payout: u16,
    /// The per-target maximum stake in cents.
    pub limit: i64,
    /// How many of the wheel's panes show the number.
    pub panes: u8,
}

/// The stable target ID of `bet`: the economy's family name in lower case.
#[must_use]
pub fn target_id(bet: Bet) -> String {
    family(bet).to_ascii_lowercase()
}

/// The roster target with ID `id`, if the table offers it (`all` is a bundle, not a target).
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::ALL.into_iter().find(|bet| target_id(*bet) == id)
}

/// A pane's label: the number's target ID, or `x2` / `x7`.
#[must_use]
pub fn sector_label(sector: Sector) -> String {
    match sector {
        Sector::Number(bet) => target_id(bet),
        Sector::Multiplier(m) => format!("x{m}"),
    }
}

/// The whole-book maximum.
#[must_use]
pub fn table_limit() -> i64 {
    Bet::ALL.iter().map(|bet| bet.limit()).sum()
}

/// The artifact, generated from the rule crate.
#[must_use]
pub fn artifact() -> RosterArtifact {
    RosterArtifact {
        schema: SCHEMA,
        game: "dream-catcher".into(),
        source: "craps_terminal::dream_catcher::rules::Bet::ALL and wheel::SECTORS".into(),
        table: TableRules {
            stake_quantum: STAKE_QUANTUM,
            table_limit: table_limit(),
            chips: CHIPS.to_vec(),
        },
        targets: Bet::ALL
            .into_iter()
            .map(|bet| RosterTarget {
                id: target_id(bet),
                family: family(bet).into(),
                label: bet.label(),
                payout: u16::try_from(bet.number()).unwrap_or(u16::MAX),
                limit: bet.limit(),
                panes: bet.segments(),
            })
            .collect(),
        bundles: BTreeMap::from([(
            ALL.to_owned(),
            Bet::ALL.into_iter().map(target_id).collect(),
        )]),
        wheel: SECTORS.into_iter().map(sector_label).collect(),
    }
}

/// The artifact as the checked-in JSON file holds it: pretty-printed, newline-terminated.
///
/// # Errors
/// Serialization failed, which a roster of plain strings and integers cannot cause.
pub fn artifact_json() -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&artifact())?;
    json.push('\n');
    Ok(json)
}
