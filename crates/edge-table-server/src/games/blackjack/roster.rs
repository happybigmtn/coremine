//! Blackjack's roster (BJ ADR 0001): fifteen targets, `hand-N.main`, `hand-N.perfect-pairs`
//! and `hand-N.21-plus-3` for the five spots, with the economy's family of each, the
//! displayed label, the crate's limits and the side bets' payout tables generated from the
//! crate's own `perfect_pairs` and `twenty_one_three` on canonical hands (grill Q38), so the
//! felt cannot disagree with the server. Published as `artifacts/blackjack-roster.json`.
//! Each target's anchor is its logical address `{spot, kind}`; where it lies on the felt is the
//! presentation package's (BJ-17). The shape is `web/src/games/blackjack/roster.ts`'s.
use craps_terminal::blackjack::rules::{
    perfect_pairs, twenty_one_three, Bet, Card, Decision, Money, Phase, Table, CHIPS, SEATS,
};
use serde::Serialize;

/// The artifact's schema version.
pub const SCHEMA: u32 = 1;
/// The artifact's file name.
pub const ARTIFACT: &str = "blackjack-roster.json";

/// The target suffix of `bet` (ADR 0001).
#[must_use]
pub const fn suffix(bet: Bet) -> &'static str {
    match bet {
        Bet::Main => "main",
        Bet::PerfectPairs => "perfect-pairs",
        Bet::TwentyOneThree => "21-plus-3",
    }
}

/// The displayed label of `bet` (ADR 0001: "Main", PAIRS, TRIO).
#[must_use]
pub const fn label(bet: Bet) -> &'static str {
    match bet {
        Bet::Main => "Main",
        Bet::PerfectPairs => "PAIRS",
        Bet::TwentyOneThree => "TRIO",
    }
}

/// The economy's wager-ledger family of `bet` (`blackjack::economy`'s quote legs).
#[must_use]
pub const fn family(bet: Bet) -> &'static str {
    match bet {
        Bet::Main => "Main",
        Bet::PerfectPairs => "PerfectPairs",
        Bet::TwentyOneThree => "TwentyOneThree",
    }
}

/// The spot ID of seat index `seat`: `hand-N`, N = seat + 1.
#[must_use]
pub fn spot(seat: usize) -> String {
    format!("hand-{}", seat + 1)
}

/// The target ID of `bet` at seat index `seat`.
#[must_use]
pub fn target_id(seat: usize, bet: Bet) -> String {
    format!("{}.{}", spot(seat), suffix(bet))
}

/// The seat index and bet of target `id`.
#[must_use]
pub fn target(id: &str) -> Option<(usize, Bet)> {
    let (spot, bet) = id.strip_prefix("hand-")?.split_once('.')?;
    let seat = spot.parse::<usize>().ok()?.checked_sub(1)?;
    let bet = Bet::ALL
        .into_iter()
        .find(|candidate| suffix(*candidate) == bet)?;
    // One spelling per target: no leading zeros or signs.
    (seat < SEATS && spot == (seat + 1).to_string()).then_some((seat, bet))
}

/// The smallest stake the crate takes on any target: its smallest chip (`Table::can_place`
/// refuses below it).
pub const MINIMUM: i64 = CHIPS[0];

/// One line of a printed payout table: `pays : per` (Blackjack 3:2, a mixed pair 6:1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Payout {
    pub name: &'static str,
    pub pays: i64,
    pub per: i64,
}

/// A target's logical address on the felt (BJ-17's `TargetAddress`): where it lies is the
/// presentation package's, so the server names only the spot and the kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Anchor {
    pub spot: usize,
    pub kind: &'static str,
}

/// The anchor kind of `bet` (`web/src/games/blackjack/targets.ts`).
#[must_use]
pub const fn kind(bet: Bet) -> &'static str {
    match bet {
        Bet::Main => "main",
        Bet::PerfectPairs => "pairs",
        Bet::TwentyOneThree => "trio",
    }
}

/// One target as the artifact lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Target {
    pub id: String,
    pub family: &'static str,
    pub label: &'static str,
    pub minimum: i64,
    pub limit: i64,
    /// The printed payout table, generated from the crate on canonical hands.
    pub printed: Vec<Payout>,
    pub anchor: Anchor,
}

/// The table's figures the felt prints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableFigures {
    pub stake_quantum: i64,
    pub table_limit: i64,
    pub chips: Vec<i64>,
}

/// The roster artifact (`web/src/games/blackjack/roster.ts`'s `Roster`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Artifact {
    pub schema: u32,
    pub game: &'static str,
    pub source: &'static str,
    pub table: TableFigures,
    pub targets: Vec<Target>,
}

/// A card of the crate's numbering (suits clubs, diamonds, hearts, spades).
const fn card(rank: u8, suit: u8) -> Card {
    Card { rank, suit }
}

/// The crate's gross on a 2.00 Main of `player` against `dealer` (each two cards), settled
/// by the crate on a recorded shoe: what a Main line pays.
fn main_gross(player: [Card; 2], dealer: [Card; 2]) -> Money {
    const STAKE: Money = 200;
    let mut table = Table::new(0);
    table.balance = 10_000;
    // The crate's deal order: player, up card, player, hole card.
    let cards = vec![player[0], dealer[0], player[1], dealer[1]];
    let gross = table
        .replay_cards(cards)
        .and_then(|()| table.place(0, Bet::Main, STAKE))
        .and_then(|()| table.deal())
        .and_then(|()| table.reveal_opening())
        .and_then(|()| {
            if table.phase == Phase::Player {
                table.decide(Decision::Stand)?;
            }
            table.complete_dealer()
        })
        .ok()
        .and_then(|()| table.projected_settlements())
        .and_then(|results| results.into_iter().find(|r| r.hand == Some(0)))
        .map_or(0, |result| result.gross);
    gross - STAKE
}

/// `profit : stake` in lowest terms.
fn ratio(name: &'static str, profit: Money, stake: Money) -> Payout {
    let gcd = |mut a: Money, mut b: Money| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.max(1)
    };
    let divisor = gcd(profit, stake);
    Payout {
        name,
        pays: profit / divisor,
        per: stake / divisor,
    }
}

/// The target's printed table, lowest-paying side line first (the Main: Blackjack, then a
/// win), every figure the crate's own: the Main's from the crate settling a natural and a
/// win on a recorded shoe, the side bets' from `perfect_pairs` and `twenty_one_three`.
#[must_use]
pub fn payouts(bet: Bet) -> Vec<Payout> {
    let side = |name, ratio| Payout {
        name,
        pays: ratio,
        per: 1,
    };
    match bet {
        Bet::Main => vec![
            ratio(
                "Blackjack",
                main_gross([card(1, 0), card(13, 1)], [card(9, 2), card(8, 3)]),
                200,
            ),
            ratio(
                "Win",
                main_gross([card(10, 0), card(9, 1)], [card(10, 2), card(8, 3)]),
                200,
            ),
        ],
        Bet::PerfectPairs => vec![
            side("Mixed pair", perfect_pairs(&[card(1, 0), card(1, 2)])),
            side("Coloured pair", perfect_pairs(&[card(1, 0), card(1, 3)])),
            side("Same-suit pair", perfect_pairs(&[card(1, 0), card(1, 0)])),
        ],
        Bet::TwentyOneThree => vec![
            side(
                "Flush",
                twenty_one_three([card(2, 0), card(6, 0), card(9, 0)]),
            ),
            side(
                "Straight",
                twenty_one_three([card(5, 0), card(6, 1), card(7, 2)]),
            ),
            side(
                "Three of a kind",
                twenty_one_three([card(7, 0), card(7, 1), card(7, 2)]),
            ),
            side(
                "Straight flush",
                twenty_one_three([card(5, 0), card(6, 0), card(7, 0)]),
            ),
            side(
                "Suited three of a kind",
                twenty_one_three([card(7, 0), card(7, 0), card(7, 0)]),
            ),
        ],
    }
}

/// The crate has per-target maxima only: the table limit is their sum over the spots.
#[must_use]
pub fn table_limit() -> Money {
    let seats = Money::try_from(SEATS).unwrap_or(Money::MAX);
    seats * Bet::ALL.iter().map(|bet| bet.maximum()).sum::<Money>()
}

/// The roster, spot by spot, Main first.
#[must_use]
pub fn artifact() -> Artifact {
    Artifact {
        schema: SCHEMA,
        game: craps_terminal::economy::quote::types::GameId::Blackjack.ledger_name(),
        source: "craps_terminal::blackjack::rules (Bet::maximum, CHIPS, perfect_pairs, \
                 twenty_one_three, the crate's settlement); crates/edge-table-server/src/games/\
                 blackjack/roster.rs",
        table: TableFigures {
            stake_quantum: MINIMUM,
            table_limit: table_limit(),
            chips: CHIPS.to_vec(),
        },
        targets: (0..SEATS)
            .flat_map(|seat| {
                Bet::ALL.into_iter().map(move |bet| Target {
                    id: target_id(seat, bet),
                    family: family(bet),
                    label: label(bet),
                    minimum: MINIMUM,
                    limit: bet.maximum(),
                    printed: payouts(bet),
                    anchor: Anchor {
                        spot: seat + 1,
                        kind: kind(bet),
                    },
                })
            })
            .collect(),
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
