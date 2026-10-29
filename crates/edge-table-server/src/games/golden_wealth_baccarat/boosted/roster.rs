//! The boosted roster artifact (grill Q19, Q57, Q75, C24): the five targets with their IDs,
//! names, base profit ratios, printed payout lines and limits, generated from the crate's
//! `Rules`. The browser's hit map and tooltip read the checked-in file, which a test keeps
//! equal to [`artifact_json`]; it is the only place the package finds a payout line.
use super::refusals::step;
use craps_terminal::boosted_baccarat::rules::{Bet, Rules};
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;

/// The whole roster of one boosted table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    /// Where the roster comes from, so a reader can find the single source.
    pub source: String,
    pub table: TableRules,
    pub targets: Vec<RosterTarget>,
}

/// The table's stake rules, in atomic units.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    /// The stake step and the minimum per target.
    pub stake_quantum: i64,
    /// The sum of the targets' maximums.
    pub table_limit: i64,
    /// The chip denominations in rail order.
    pub chips: Vec<i64>,
    /// The fee is the stake divided by this, rounded down.
    pub fee_divisor: i64,
    /// The most one coup's profits may total.
    pub profit_cap: i64,
}

/// One target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    /// The stable ID commands and the browser use: the crate's serde name.
    pub id: String,
    pub name: String,
    /// The terminal bet menu's mnemonic.
    pub mnemonic: String,
    /// The base profit ratio before marks, `n` in `n:1`.
    pub payout: u16,
    /// The payout line as the felt and tooltip print it.
    pub printed: String,
    /// The per-target maximum stake.
    pub limit: i64,
}

/// The stable target ID of `bet`.
#[must_use]
pub fn target_id(bet: Bet) -> &'static str {
    match bet {
        Bet::Player => "player",
        Bet::Banker => "banker",
        Bet::Tie => "tie",
        Bet::PlayerPair => "player_pair",
        Bet::BankerPair => "banker_pair",
    }
}

/// The roster target with ID `id`.
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::ALL.into_iter().find(|bet| target_id(*bet) == id)
}

/// The base profit ratio of `bet` before marks: the crate pays Player and Banker profit at
/// one (Banker returning only part of its principal), Tie and the Pairs at the rules' ratios.
#[must_use]
pub fn payout(rules: &Rules, bet: Bet) -> u16 {
    let ratio = match bet {
        Bet::Player | Bet::Banker => 1,
        Bet::Tie => rules.tie_profit,
        Bet::PlayerPair | Bet::BankerPair => rules.pair_profit,
    };
    u16::try_from(ratio).unwrap_or(u16::MAX)
}

/// The printed payout line of `bet`: Banker's net profit on a win is its profit at one less
/// the principal it keeps back.
#[must_use]
pub fn printed(rules: &Rules, bet: Bet) -> String {
    if bet == Bet::Banker {
        let percent = rules.banker_principal_percent;
        let whole = percent / 100;
        let part = percent % 100;
        return format!("{whole}.{part:02}:1");
    }
    format!("{}:1", payout(rules, bet))
}

/// The artifact, generated from `rules`.
#[must_use]
pub fn artifact(rules: &Rules) -> RosterArtifact {
    RosterArtifact {
        schema: SCHEMA,
        game: rules.game_id.into(),
        source: "craps_terminal::boosted_baccarat::rules::Rules".into(),
        table: TableRules {
            stake_quantum: step(rules),
            table_limit: Bet::ALL.into_iter().map(|bet| rules.max(bet)).sum(),
            chips: rules.chips.to_vec(),
            fee_divisor: rules.fee_divisor,
            profit_cap: rules.profit_cap,
        },
        targets: Bet::ALL
            .into_iter()
            .map(|bet| RosterTarget {
                id: target_id(bet).into(),
                name: bet.name().into(),
                mnemonic: bet.mnemonic().into(),
                payout: payout(rules, bet),
                printed: printed(rules, bet),
                limit: rules.max(bet),
            })
            .collect(),
    }
}

/// The artifact as the checked-in JSON file holds it: pretty-printed, newline-terminated.
///
/// # Errors
/// Serialization failed, which a roster of plain strings and integers cannot cause.
pub fn artifact_json(rules: &Rules) -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&artifact(rules))?;
    json.push('\n');
    Ok(json)
}
