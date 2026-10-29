//! The roster of a boosted table and its artifact (ADR 0018): the five targets with
//! their stable IDs (the crate's serde names), the words [`super::GAME`] gives them, their
//! limits from the crate's `Rules`, and the table's chips, fee and late-shoe rule. The
//! browser's hit map is checked against `artifacts/lightning-baccarat-roster.json`, which a
//! test keeps equal to [`artifact_json`].
use super::{
    refusals::{LATE_SHOE_CARDS, PAIR_SHARE_DIVISOR, STAKE_QUANTUM},
    Game, TargetWords,
};
use craps_terminal::boosted_baccarat::{economy::family, rules::Bet};
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;

/// The whole roster of one table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    pub name: String,
    /// Where the roster comes from, so a reader can find the single source.
    pub source: String,
    pub table: TableRules,
    pub targets: Vec<RosterTarget>,
}

/// The table's stake rules, in cents of the local unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    /// The stake step and the minimum per target.
    pub stake_quantum: i64,
    /// The maximum over the whole book: every target at its maximum.
    pub table_limit: i64,
    /// The chip denominations in rail order.
    pub chips: Vec<i64>,
    /// The fee on a stake is the stake divided by this, rounded down (5: 20%).
    pub fee_divisor: i64,
    /// From this many cards dealt (burns included) each Pair may hold at most the main
    /// book divided by `pair_share_divisor`.
    pub late_shoe_cards: usize,
    pub pair_share_divisor: i64,
}

/// One target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    /// The stable ID commands and the browser use: `player`, `banker`, `tie`,
    /// `player_pair`, `banker_pair`.
    pub id: String,
    /// The wager-ledger family the economy prices it as.
    pub family: String,
    pub name: String,
    /// The terminal's mnemonic.
    pub mnemonic: String,
    /// What the felt prints under the name.
    pub printed: String,
    /// The hover's payout line, with the charge.
    pub payout_line: String,
    /// The target's maximum stake in cents.
    pub limit: i64,
    /// Whether the late-shoe rule holds it to a share of the main book.
    pub pair: bool,
}

/// The stable target ID of `bet`: the crate's serde name.
#[must_use]
pub fn target_id(bet: Bet) -> String {
    serde_json::to_value(bet)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The target with ID `id`, if the table offers it.
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::ALL.into_iter().find(|bet| target_id(*bet) == id)
}

/// The words `game` gives `bet`.
#[must_use]
pub fn words(game: &'static Game, bet: Bet) -> Option<&'static TargetWords> {
    game.targets.iter().find(|words| words.bet == bet)
}

/// The artifact of `game`, generated from its rules and words.
#[must_use]
pub fn artifact(game: &'static Game) -> RosterArtifact {
    let rules = game.rules;
    RosterArtifact {
        schema: SCHEMA,
        game: rules.game_id.into(),
        name: game.name.into(),
        source: "craps_terminal::boosted_baccarat::rules::{Bet::ALL, Rules}".into(),
        table: TableRules {
            stake_quantum: STAKE_QUANTUM,
            table_limit: Bet::ALL.into_iter().map(|bet| rules.max(bet)).sum(),
            chips: rules.chips.to_vec(),
            fee_divisor: rules.fee_divisor,
            late_shoe_cards: LATE_SHOE_CARDS,
            pair_share_divisor: PAIR_SHARE_DIVISOR,
        },
        targets: Bet::ALL
            .into_iter()
            .filter_map(|bet| {
                let words = words(game, bet)?;
                Some(RosterTarget {
                    id: target_id(bet),
                    family: family(bet).into(),
                    name: words.name.into(),
                    mnemonic: bet.mnemonic().into(),
                    printed: words.printed.into(),
                    payout_line: words.payout.into(),
                    limit: rules.max(bet),
                    pair: bet.pair(),
                })
            })
            .collect(),
    }
}

/// The artifact as the checked-in JSON file holds it: pretty-printed, newline-terminated.
///
/// # Errors
/// Serialization failed, which a roster of plain strings and integers cannot cause.
pub fn artifact_json(game: &'static Game) -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&artifact(game))?;
    json.push('\n');
    Ok(json)
}
