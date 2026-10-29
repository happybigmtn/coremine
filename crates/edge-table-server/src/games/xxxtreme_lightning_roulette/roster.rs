//! Stormglass Roulette's roster artifact (ADR 0003): every target of `Bet::roster()` with a
//! stable ID in the shared roulette vocabulary, the pockets it covers, its payout, limit,
//! board anchor and the terminal's mnemonic; and three table facts the browser and the
//! roulette kit read instead of holding a rule: the wheel order, the strike range and the
//! strike law summary (supports only, never the weights). A test keeps
//! `artifacts/xxxtreme-lightning-roulette-roster.json` equal to [`artifact_json`].
use craps_terminal::xxxtreme_lightning_roulette::{
    app::betting_anchor,
    economy::wager,
    rules::{
        Bet, BASE_COUNT_WEIGHTS, BASE_VALUE_WEIGHTS, CHAIN_COUNT_WEIGHTS, CHAIN_VALUE_WEIGHTS,
        CHIPS, DOUBLE_ELIGIBLE_MIN, DOUBLE_SECOND_WEIGHTS, MODEL_ID, STAKE_QUANTUM, TABLE_LIMIT,
        WHEEL,
    },
};
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;

/// The game's ID on every surface (the economy's ledger name).
pub const GAME: &str = "xxxtreme-lightning-roulette";

/// The artifact's file name under `crates/edge-table-server/artifacts/`.
pub const FILE: &str = "xxxtreme-lightning-roulette-roster.json";

/// What display surfaces call the strike model (CR-XLR1); identifiers keep [`MODEL_ID`].
pub const MODEL_LABEL: &str =
    "EDGE's authored strike model (v1, 2026-10-14), not the reference's odds";

/// The whole roster of the table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    /// Where the roster comes from, so a reader can find the single source.
    pub source: String,
    pub table: TableRules,
    /// The pockets in wheel order, clockwise from zero.
    pub wheel: Vec<String>,
    /// The smallest and largest strike value the authored law can draw, as gross multiples.
    pub strike_range: [u16; 2],
    pub strike_law: StrikeLaw,
    pub model: Model,
    pub targets: Vec<RosterTarget>,
}

/// The table's stake rules, in cents of the local unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    pub stake_quantum: i64,
    pub table_limit: i64,
    pub chips: Vec<i64>,
}

/// The strike law's supports: what can happen, never how often.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrikeLaw {
    /// Tier 1: numbers struck before every spin.
    pub strikes: Tier,
    /// Tier 2: numbers forked from a struck number, on some spins.
    pub forks: Tier,
    pub restrikes: Restrikes,
    /// The most numbers one spin can strike.
    pub struck_at_most: usize,
}

/// One tier's count and values, as gross multiples.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier {
    /// The fewest and most numbers of this tier on a spin that has the tier.
    pub count: [u8; 2],
    pub values: Vec<u16>,
}

/// A restrike adds a second value to one tier-1 number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restrikes {
    /// A tier-1 number can be restruck when its value is at least this.
    pub eligible_from: u16,
    pub seconds: Vec<u16>,
    pub at_most: u8,
}

/// The model the strikes are drawn from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub label: String,
}

/// One target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    /// The stable ID commands and the browser use, such as `split-0-3` or `first-four`.
    pub id: String,
    /// The wager-ledger family the economy prices it as.
    pub family: String,
    pub label: String,
    /// The terminal bet menu's mnemonic.
    pub mnemonic: String,
    /// The covered pockets by label.
    pub pockets: Vec<String>,
    /// The profit ratio paid on a win, `n` in `n:1` (a straight up unstruck).
    pub payout: u16,
    /// The per-target maximum stake in cents.
    pub limit: i64,
    /// The board-space key `[x, y]` of the terminal's grid.
    pub anchor: [i16; 2],
}

/// The stable target ID of `bet` (ADR 0003).
#[must_use]
pub fn target_id(bet: Bet) -> String {
    match bet {
        Bet::Straight(n) => format!("straight-{n}"),
        Bet::Split([a, b]) => format!("split-{}-{}", a.min(b), a.max(b)),
        Bet::Street(n) => format!("street-{n}"),
        Bet::ZeroTrio(1) => "zero-street-1".into(),
        Bet::ZeroTrio(_) => "zero-street-2".into(),
        Bet::Corner(n) => format!("corner-{n}"),
        Bet::ZeroFour => "first-four".into(),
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

/// The roster target with ID `id`, if the table offers it.
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::roster().into_iter().find(|bet| target_id(*bet) == id)
}

fn support<T: Copy + Ord>(table: &[(T, u32)]) -> Vec<T> {
    let mut values: Vec<T> = table.iter().map(|(value, _)| *value).collect();
    values.sort_unstable();
    values.dedup();
    values
}

fn count(table: &[(u8, u32)]) -> [u8; 2] {
    let values = support(table);
    [
        values.first().copied().unwrap_or(0),
        values.last().copied().unwrap_or(0),
    ]
}

/// The strike law's supports, read from the rule crate's value columns.
#[must_use]
pub fn strike_law() -> StrikeLaw {
    let strikes = Tier {
        count: count(&BASE_COUNT_WEIGHTS),
        values: support(&BASE_VALUE_WEIGHTS),
    };
    let forks = Tier {
        count: count(&CHAIN_COUNT_WEIGHTS),
        values: support(&CHAIN_VALUE_WEIGHTS),
    };
    let struck_at_most = usize::from(strikes.count[1]) + usize::from(forks.count[1]);
    StrikeLaw {
        strikes,
        forks,
        restrikes: Restrikes {
            eligible_from: DOUBLE_ELIGIBLE_MIN,
            seconds: support(&DOUBLE_SECOND_WEIGHTS),
            // The authored law restrikes one eligible number on a spin, or none.
            at_most: 1,
        },
        struck_at_most,
    }
}

/// `[min, max]` of the drawable strike values: the smallest strike or fork value, and the
/// largest strike value plus the largest restrike second.
#[must_use]
pub fn strike_range() -> [u16; 2] {
    let law = strike_law();
    let first = |values: &[u16]| values.first().copied().unwrap_or(0);
    let last = |values: &[u16]| values.last().copied().unwrap_or(0);
    let min = first(&law.strikes.values).min(first(&law.forks.values));
    let tier1 = last(&law.strikes.values);
    let restruck = if tier1 >= law.restrikes.eligible_from {
        tier1 + last(&law.restrikes.seconds)
    } else {
        tier1
    };
    [min, restruck.max(last(&law.forks.values))]
}

/// The artifact, generated from `Bet::roster()` and the rule crate's constants.
#[must_use]
pub fn artifact() -> RosterArtifact {
    RosterArtifact {
        schema: SCHEMA,
        game: GAME.into(),
        source: "craps_terminal::xxxtreme_lightning_roulette::rules::Bet::roster".into(),
        table: TableRules {
            stake_quantum: STAKE_QUANTUM,
            table_limit: TABLE_LIMIT,
            chips: CHIPS.to_vec(),
        },
        wheel: WHEEL.iter().map(u8::to_string).collect(),
        strike_range: strike_range(),
        strike_law: strike_law(),
        model: Model {
            id: MODEL_ID.into(),
            label: MODEL_LABEL.into(),
        },
        targets: Bet::roster()
            .into_iter()
            .filter_map(|bet| {
                let (x, y) = betting_anchor(bet)?;
                Some(RosterTarget {
                    id: target_id(bet),
                    family: wager(bet).0.into(),
                    label: bet.label(),
                    mnemonic: bet.mnemonic(),
                    pockets: bet.numbers().iter().map(u8::to_string).collect(),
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
