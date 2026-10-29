//! Baccarat's roster (grill Q17-Q26, Q110): the ten targets of the rule crate under their
//! protocol IDs, with EDGE's names, the crate's printed payout lines, limits and side-wager
//! allowance, the economy's family of each, and each commission mode's targets and printed
//! lines read from the crate's `payout`; published as `artifacts/baccarat-roster.json`.
use craps_terminal::baccarat::{
    economy,
    rules::{payout, Bet, BettingPolicy, Card, Hand, Table, Winner},
};
use serde::Serialize;

/// The artifact's schema version.
pub const SCHEMA: u32 = 1;
/// The artifact's file name.
pub const ARTIFACT: &str = "baccarat-roster.json";

/// The protocol ID of `bet` (snake case, shared by the three Baccarat tables).
#[must_use]
pub fn target_id(bet: Bet) -> &'static str {
    match bet {
        Bet::Player => "player",
        Bet::Banker => "banker",
        Bet::Tie => "tie",
        Bet::PlayerPair => "player_pair",
        Bet::BankerPair => "banker_pair",
        Bet::PerfectPair => "perfect_pair",
        Bet::EitherPair => "either_pair",
        Bet::PlayerBonus => "player_bonus",
        Bet::BankerBonus => "banker_bonus",
        Bet::SuperSix => "super_six",
    }
}

/// The target of protocol ID `id`.
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::ALL.into_iter().find(|bet| target_id(*bet) == id)
}

/// One target as the artifact lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Target {
    pub id: &'static str,
    pub name: &'static str,
    /// The economy's wager-ledger family.
    pub family: &'static str,
    /// The payout as the crate prints it.
    pub payout_line: &'static str,
    pub min: i64,
    pub max: i64,
    /// Limited to half the main (Player, Banker and Tie) stake.
    pub constrained: bool,
    /// The side wager's allowance as the crate's policy sets it, if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowance: Option<Allowance>,
}

/// A side wager's allowance: up to `numerator / denominator` of the stakes on `of`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Allowance {
    pub numerator: i64,
    pub denominator: i64,
    /// The main targets whose stakes the allowance is a share of.
    pub of: [&'static str; 3],
}

/// The main targets the crate's allowance counts (grill Q26; `rules.rs` sums Player, Banker
/// and Tie; a test checks it against the crate).
pub const MAIN: [Bet; 3] = [Bet::Player, Bet::Banker, Bet::Tie];

/// One target as a commission mode offers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModeTarget {
    pub id: &'static str,
    /// What the felt prints under the name.
    pub printed: String,
    /// A second printed line, where the mode has one (`COMMISSION 5%`, `SIX PAYS 1:2`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A commission mode's own table: the targets it offers and their printed lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mode {
    pub id: &'static str,
    pub title: &'static str,
    pub targets: Vec<ModeTarget>,
}

/// The roster artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Artifact {
    pub schema: u32,
    pub game: &'static str,
    pub targets: Vec<Target>,
    pub modes: Vec<Mode>,
}

fn card(rank: u8) -> Card {
    Card { rank, suit: 0 }
}

/// A Banker win on `banker`'s two cards over Player's 2 and 10 (a total of 2).
fn banker_win(banker: [u8; 2]) -> Hand {
    Hand {
        player: vec![card(2), card(10)],
        banker: banker.into_iter().map(card).collect(),
        winner: Winner::Banker,
        natural: false,
    }
}

fn ratio((numerator, denominator): (i64, i64)) -> String {
    if denominator == 100 {
        format!("0.{numerator}:1")
    } else {
        format!("{numerator}:{denominator}")
    }
}

/// Banker's printed lines in a mode, read from the crate's `payout` on a Banker win of 7 and
/// one of 6: commission is what a win keeps back; a six paying differently is said.
fn banker_lines(no_commission: bool) -> (String, Option<String>) {
    let (win, _) = payout(Bet::Banker, &banker_win([3, 4]), no_commission);
    let (six, _) = payout(Bet::Banker, &banker_win([2, 4]), no_commission);
    let note = if win.1 == 100 {
        Some(format!("COMMISSION {}%", 100 - win.0))
    } else if six != win {
        Some(format!("SIX PAYS {}", ratio(six)))
    } else {
        None
    };
    (ratio(win), note)
}

/// The targets a mode offers: those the crate does not refuse with its mode rule.
fn mode(no_commission: bool) -> Mode {
    let mut table = Table::new(0);
    table.no_commission = no_commission;
    table.stakes.insert(Bet::Player, Bet::Player.limits().1);
    Mode {
        id: if no_commission {
            "no_commission"
        } else {
            "commission"
        },
        title: if no_commission {
            "No Commission"
        } else {
            "Commission"
        },
        targets: Bet::ALL
            .into_iter()
            .filter(|bet| {
                table
                    .quote(*bet, bet.limits().0)
                    .err()
                    .as_deref()
                    .map(super::refusals::code)
                    != Some("mode_required")
            })
            .map(|bet| {
                let (printed, note) = if bet == Bet::Banker {
                    banker_lines(no_commission)
                } else {
                    (bet.ratio().to_owned(), None)
                };
                ModeTarget {
                    id: target_id(bet),
                    printed,
                    note,
                }
            })
            .collect(),
    }
}

/// The roster, in the crate's order.
#[must_use]
pub fn artifact() -> Artifact {
    Artifact {
        schema: SCHEMA,
        game: craps_terminal::economy::quote::types::GameId::Baccarat.ledger_name(),
        targets: Bet::ALL
            .into_iter()
            .map(|bet| {
                let (min, max) = bet.limits();
                Target {
                    id: target_id(bet),
                    name: super::refusals::name(bet),
                    family: economy::family(bet),
                    payout_line: bet.ratio(),
                    min,
                    max,
                    constrained: bet.constrained(),
                    allowance: BettingPolicy::default().coefficients.get(&bet).map(
                        |&(numerator, denominator)| Allowance {
                            numerator,
                            denominator,
                            of: MAIN.map(target_id),
                        },
                    ),
                }
            })
            .collect(),
        modes: vec![mode(false), mode(true)],
    }
}

/// The artifact as checked in.
///
/// # Errors
/// Serialization failed.
pub fn artifact_json() -> Result<String, serde_json::Error> {
    let mut text = serde_json::to_string_pretty(&artifact())?;
    text.push('\n');
    Ok(text)
}
