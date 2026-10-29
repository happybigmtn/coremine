//! The American Roulette roster artifact (ADR 0018): every target of `Bet::roster()` with a
//! stable target ID, the pockets it covers, its payout and limit, and its board-space anchor
//! (the logical grid key the terminal's focus and the browser's hit map share). The browser's
//! hit map is checked against `artifacts/american-roulette-roster.json`, which a test keeps
//! equal to [`artifact_json`].
use craps_terminal::american_roulette::{
    economy::wager,
    grid::betting_anchor,
    rules::{Bet, Pocket, CHIPS, STAKE_QUANTUM, TABLE_LIMIT, WHEEL},
};
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;

/// The whole roster of one game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    /// Where the roster comes from, so a reader can find the single source.
    pub source: String,
    pub table: TableRules,
    /// The pockets in wheel order, clockwise from zero: printed art the roulette wheel kit
    /// draws the wheel from (seam S11), never a rule.
    pub wheel: Vec<String>,
    pub targets: Vec<RosterTarget>,
}

/// The table's stake rules, in cents of the local unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    /// The stake step and the minimum per target.
    pub stake_quantum: i64,
    /// The maximum over the whole book.
    pub table_limit: i64,
    /// The chip denominations in rail order.
    pub chips: Vec<i64>,
}

/// One target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    /// The stable ID commands and the browser use, such as `split-0-00` or `corner-17`.
    pub id: String,
    /// The wager-ledger family the economy prices it as.
    pub family: String,
    pub label: String,
    /// The terminal bet menu's mnemonic.
    pub mnemonic: String,
    /// The covered pockets by label; `0` and `00` are distinct pockets.
    pub pockets: Vec<String>,
    /// The profit ratio paid on a win, `n` in `n:1`.
    pub payout: u16,
    /// The per-target maximum stake in cents.
    pub limit: i64,
    /// The board-space key `[x, y]`: centres, edges and intersections of the felt.
    pub anchor: [i16; 2],
}

/// The stable target ID of `bet`.
#[must_use]
pub fn target_id(bet: Bet) -> String {
    let pocket = Pocket::label;
    match bet {
        Bet::Straight(p) => format!("straight-{}", pocket(p)),
        Bet::Split([a, b]) => format!("split-{}-{}", pocket(a), pocket(b)),
        Bet::Street(n) => format!("street-{n}"),
        Bet::ZeroStreet(n) => format!("zero-street-{n}"),
        Bet::Corner(n) => format!("corner-{n}"),
        Bet::Five => "five".into(),
        Bet::Line(n) => format!("line-{n}"),
        Bet::Column(n) => format!("column-{n}"),
        Bet::Dozen(n) => format!("dozen-{n}"),
        Bet::Red => "red".into(),
        Bet::Black => "black".into(),
        Bet::Even => "even".into(),
        Bet::Odd => "odd".into(),
        Bet::Low => "low".into(),
        Bet::High => "high".into(),
    }
}

/// Every pocket in the felt's printed order: the zero tabs (0, then 00), then 1 to 36.
pub fn felt_order() -> impl Iterator<Item = Pocket> {
    [Pocket::Number(0), Pocket::DoubleZero]
        .into_iter()
        .chain((1..=36).map(Pocket::Number))
}

/// The roster target with ID `id`, if the table offers it.
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::roster().into_iter().find(|bet| target_id(*bet) == id)
}

/// The artifact, generated from `Bet::roster()`.
#[must_use]
pub fn artifact() -> RosterArtifact {
    RosterArtifact {
        schema: SCHEMA,
        game: "american-roulette".into(),
        source: "craps_terminal::american_roulette::rules::Bet::roster".into(),
        table: TableRules {
            stake_quantum: STAKE_QUANTUM,
            table_limit: TABLE_LIMIT,
            chips: CHIPS.to_vec(),
        },
        wheel: WHEEL.iter().map(|pocket| pocket.label()).collect(),
        targets: Bet::roster()
            .into_iter()
            .filter_map(|bet| {
                let (x, y) = betting_anchor(bet)?;
                Some(RosterTarget {
                    id: target_id(bet),
                    family: wager(bet).0.into(),
                    label: bet.label(),
                    mnemonic: bet.mnemonic(),
                    pockets: bet.numbers().into_iter().map(Pocket::label).collect(),
                    payout: bet.profit_ratio(),
                    limit: bet.limit(),
                    anchor: [x, y],
                })
            })
            .collect(),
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
