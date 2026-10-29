//! The roster artifact (ADR 0001, grill log Q102): one target, `hand-1.main`, its limit and
//! payout table, and the fee listed as a cost of that target, never a target. Every figure is
//! read from the rule crate and the economy: the payouts by settling two scripted hands
//! through the crate's `Table`, the fee rate from the economy row's `fee_per_unit`. The
//! browser's hit map and an agent read `artifacts/lightning-blackjack-roster.json`, which a
//! test keeps equal to [`artifact_json`].
use super::book::{self, MAXIMUM, MINIMUM};
use craps_terminal::blackjack::rules::{Bet, Card, Decision, Phase};
use craps_terminal::economy::quote::registry::Registry;
use craps_terminal::lightning_blackjack::rules::{CHIPS, MODEL_ID};
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 1;

/// The artifact's file name under `crates/edge-table-server/artifacts/`.
pub const FILE: &str = "lightning-blackjack-roster.json";

/// The economy row that prices the Main.
pub const ROW: &str = "lightning-blackjack.main.reshuffle_v2";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    pub source: String,
    /// The AUTHORED model the economics lane names (never changed here).
    pub model_id: String,
    pub table: TableRules,
    pub targets: Vec<RosterTarget>,
    /// What a placement costs beyond its stake: not targets, nothing to place.
    pub costs: Vec<RosterCost>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    pub stake_quantum: i64,
    pub minimum: i64,
    pub table_limit: i64,
    pub chips: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    pub id: String,
    /// The wager-ledger family the economy prices it as.
    pub family: String,
    pub label: String,
    /// The terminal's key for the Main menu.
    pub mnemonic: String,
    pub limit: i64,
    pub payouts: Vec<Payout>,
    /// The fee each stake on this target carries, the economy row's `fee_per_unit` as an
    /// exact ratio (`"1"` is 100%).
    pub fee_rate: String,
    /// The spot in the table geometry the target sits on.
    pub anchor: String,
}

/// One way the target pays: its profit as `profit:per` (`3:2`), or the carried
/// multiplier on the covered part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payout {
    pub result: String,
    pub ratio: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterCost {
    pub id: String,
    pub label: String,
    pub of: String,
    pub rate: String,
    pub note: String,
}

/// The profit per stake of a scripted hand, as `profit:stake` in lowest terms: the crate
/// settles it, the artifact reads the ratio. `None` if the script did not settle.
fn settled_ratio(cards: &[(u8, u8)], stand: bool) -> Option<String> {
    let (mut table, _) = book::configured(0);
    table.balance = 10_000;
    let deck = cards.iter().map(|(rank, suit)| Card {
        rank: *rank,
        suit: *suit,
    });
    table.replay_cards(deck.collect()).ok()?;
    table.place(0, Bet::Main, 1_000).ok()?;
    table.deal().ok()?;
    if stand {
        table.reveal_opening().ok()?;
        if table.phase == Phase::Player {
            table.decide(Decision::Stand).ok()?;
        }
    }
    let settlement = table.projected_settlements()?.into_iter().next()?;
    Some(ratio(settlement.gross - settlement.stake, settlement.stake))
}

/// Insurance's profit ratio, settled by the crate: a dealer natural under an insured Main.
fn insurance_ratio() -> Option<String> {
    let (mut table, _) = book::configured(0);
    table.balance = 10_000;
    // Player ten, dealer ace up, player nine, dealer king in the hole.
    let deck = [(10, 0), (1, 1), (9, 2), (13, 3)].map(|(rank, suit)| Card { rank, suit });
    table.replay_cards(deck.to_vec()).ok()?;
    table.place(0, Bet::Main, 1_000).ok()?;
    table.deal().ok()?;
    table.reveal_opening().ok()?;
    table.decide(Decision::Insure).ok()?;
    let insured = table
        .projected_settlements()?
        .into_iter()
        .find(|settlement| settlement.hand.is_none() && settlement.label.contains("Insurance"))?;
    Some(ratio(insured.gross - insured.stake, insured.stake))
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
    }
}

fn ratio(profit: i64, stake: i64) -> String {
    let divisor = gcd(profit, stake).max(1);
    format!("{}:{}", profit / divisor, stake / divisor)
}

/// The economy row's `fee_per_unit` as an exact ratio.
fn fee_rate() -> String {
    let rate = Registry::embedded()
        .ok()
        .and_then(|registry| registry.row(ROW).map(|row| row.fee_unit));
    match rate {
        Some(rate) if rate.denom() == 1 => rate.numer().to_string(),
        Some(rate) => format!("{}/{}", rate.numer(), rate.denom()),
        None => "unknown".into(),
    }
}

/// The whole roster.
#[must_use]
pub fn artifact() -> RosterArtifact {
    // Ace then ten against a nine up: a natural, settled at the deal. Ten-ten against
    // ten-seven: twenty beats seventeen after a Stand.
    let natural = settled_ratio(&[(1, 0), (9, 1), (13, 2), (7, 3)], false);
    let win = settled_ratio(&[(10, 0), (10, 1), (10, 2), (7, 3)], true);
    let fee_rate = fee_rate();
    RosterArtifact {
        schema: SCHEMA,
        game: "lightning-blackjack".into(),
        source: "edge-table-server src/games/lightning_blackjack/roster.rs: the payouts settled \
                 by craps_terminal::blackjack::rules::Table, the fee rate from the economy row \
                 lightning-blackjack.main.reshuffle_v2, the chips and limits from the rule crate"
            .into(),
        model_id: MODEL_ID.into(),
        table: TableRules {
            stake_quantum: MINIMUM,
            minimum: MINIMUM,
            table_limit: MAXIMUM,
            chips: CHIPS.to_vec(),
        },
        targets: vec![RosterTarget {
            id: "hand-1.main".into(),
            family: "Main".into(),
            label: "Main".into(),
            mnemonic: "b".into(),
            limit: MAXIMUM,
            payouts: vec![
                Payout {
                    result: "win".into(),
                    ratio: win.unwrap_or_default(),
                    label: "Win".into(),
                },
                Payout {
                    result: "natural".into(),
                    ratio: natural.unwrap_or_default(),
                    label: "Natural".into(),
                },
                Payout {
                    result: "covered_win".into(),
                    ratio: "m:1".into(),
                    label: "Covered part of a win, at the kept charge".into(),
                },
                Payout {
                    result: "insurance".into(),
                    ratio: insurance_ratio().unwrap_or_default(),
                    label: "Insurance, when the dealer has a natural".into(),
                },
            ],
            fee_rate: fee_rate.clone(),
            anchor: "spot".into(),
        }],
        costs: vec![RosterCost {
            id: "fee".into(),
            label: "Fee".into(),
            of: "hand-1.main".into(),
            rate: fee_rate,
            note: "Charged with every Main and equal to it at rate 1; no fee on a double, a \
                   split or insurance. A cost of the Main, not a target."
                .into(),
        }],
    }
}

/// The artifact as checked in: pretty JSON with a trailing newline.
///
/// # Errors
/// Serialisation failed.
pub fn artifact_json() -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(&artifact()).map(|json| json + "\n")
}
