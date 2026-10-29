//! Gilt Ball's roster artifact (grill Q40): the one purchase target, the pay table, the
//! multiplier values in ascending order, the limits, the column ranges and the twelve line
//! geometries, all from the rule crate. `artifacts/mega-ball-roster.json` is kept equal to
//! [`artifact_json`] by a test; help, tooltips, agents and the browser read it, never a
//! literal of their own.
use craps_terminal::mega_ball::rules::{
    line_cells, LINE_BASE, MAX_CARDS, MAX_RETURN, MAX_ROUND_STAKE, MULTIPLIER_WEIGHTS, STAKES,
};
use serde::{Deserialize, Serialize};

/// The artifact's file name under `artifacts/`.
pub const FILE: &str = "mega-ball-roster.json";
/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;
/// The number of lines on a card: five columns, five rows, two diagonals.
pub const LINES: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    pub source: String,
    /// The purchase target commands name; each held card is the target `card-<n>`.
    pub target: String,
    pub held_target: String,
    /// The card prices in rail order, in the table unit's atomic units.
    pub prices: Vec<i64>,
    pub limits: Limits,
    /// A card's gross per unit price for 0, 1, … 6+ completed lines.
    pub pay_table: Vec<i64>,
    /// The gilt ball multipliers the economy can draw, ascending (values, not weights).
    pub multipliers: Vec<u16>,
    /// How a card's 25 numbers are laid out: `numbers[column * 5 + row]`, centre free.
    pub layout: Layout,
    /// The twelve lines as cell indices into `numbers`.
    pub lines: Vec<[usize; 5]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub max_cards: usize,
    pub max_round_stake: i64,
    /// The round's shared return cap.
    pub max_return: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub order: String,
    pub free_cell: usize,
    /// Each column's inclusive number range.
    pub columns: Vec<[u8; 2]>,
}

/// The column ranges a card's numbers come from (`Card::validate`).
fn columns() -> Vec<[u8; 2]> {
    (0..5_u8)
        .map(|col| [col * 10 + 1, col * 10 + if col == 4 { 11 } else { 10 }])
        .collect()
}

/// The artifact, generated from the rule crate.
#[must_use]
pub fn artifact() -> RosterArtifact {
    let mut multipliers: Vec<u16> = MULTIPLIER_WEIGHTS.iter().map(|(m, _)| *m).collect();
    multipliers.sort_unstable();
    RosterArtifact {
        schema: SCHEMA,
        game: "mega-ball".into(),
        source: "craps_terminal::mega_ball::rules".into(),
        target: super::commands::TARGET.into(),
        held_target: "card-<n>".into(),
        prices: STAKES.to_vec(),
        limits: Limits {
            max_cards: MAX_CARDS,
            max_round_stake: MAX_ROUND_STAKE,
            max_return: MAX_RETURN,
        },
        pay_table: LINE_BASE.to_vec(),
        multipliers,
        layout: Layout {
            order: "column-major: numbers[column * 5 + row]".into(),
            free_cell: 12,
            columns: columns(),
        },
        lines: (0..LINES).map(line_cells).collect(),
    }
}

/// The artifact as the checked-in file holds it: pretty-printed, newline-terminated.
///
/// # Errors
/// Serialization failed, which plain integers and strings cannot cause.
pub fn artifact_json() -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&artifact())?;
    json.push('\n');
    Ok(json)
}
