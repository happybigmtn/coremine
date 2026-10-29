//! Craps contract pricing over the lifecycle (ECONOMY §3.10 "Craps lifecycle").
//!
//! Line contracts and odds are priced once over their resolved life from the exact rows.
//! Removable bets (place to win, place to lose, hardways) are priced per committed window of
//! N eligible rolls and taken down at par at its end:
//! `C = (S·q − p·⌊S·b⌋)·[1 − (1 − p − q)^N]/(p + q)`. EDGE-1 sets N = 1, so a removable bet
//! is a one-roll leg like the propositions, and every one-roll leg carries its net on each of
//! the 36 dice outcomes: legs of one roll share an exact joint law.
use crate::economy::{
    quote::law::Outcome,
    ratio::{Ratio, RatioError},
    units::Cents,
};

/// A removable bet on a point number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowBet {
    /// Place to win: the number before a 7.
    Place(u8),
    /// Place to lose (lay): a 7 before the number.
    Lay(u8),
    /// Hardway: the number as a pair before a 7 or the easy way.
    Hard(u8),
}

fn ways(n: u8) -> i128 {
    6 - (7 - i128::from(n)).abs()
}

fn thirty_sixths(count: i128) -> Result<Ratio, RatioError> {
    Ratio::new(count, 36)
}

impl WindowBet {
    /// Profit ratio b as (numerator, denominator).
    fn profit_ratio(self) -> (i128, i128) {
        match self {
            Self::Place(4 | 10) => (9, 5),
            Self::Place(5 | 9) => (7, 5),
            Self::Place(_) => (7, 6),
            Self::Lay(4 | 10) => (5, 11),
            Self::Lay(5 | 9) => (5, 8),
            Self::Lay(_) => (4, 5),
            Self::Hard(4 | 10) => (7, 1),
            Self::Hard(_) => (9, 1),
        }
    }

    /// Per eligible roll: win probability p, loss probability q and profit ratio b.
    fn per_roll(self) -> Result<(Ratio, Ratio, Ratio), RatioError> {
        let (num, den) = self.profit_ratio();
        let b = Ratio::new(num, den)?;
        match self {
            Self::Place(n) => Ok((thirty_sixths(ways(n))?, thirty_sixths(6)?, b)),
            Self::Lay(n) => Ok((thirty_sixths(6)?, thirty_sixths(ways(n))?, b)),
            Self::Hard(n) => Ok((thirty_sixths(1)?, thirty_sixths(5 + ways(n))?, b)),
        }
    }

    /// The bet's fate on one roll: `Some(true)` wins, `Some(false)` loses, `None` waits.
    fn resolves(self, dice: [u8; 2]) -> Option<bool> {
        let total = dice[0] + dice[1];
        match self {
            Self::Place(n) | Self::Lay(n) if total != n && total != 7 => None,
            Self::Place(n) => Some(total == n),
            Self::Lay(_) => Some(total == 7),
            Self::Hard(n) if total != n && total != 7 => None,
            Self::Hard(_) => Some(total != 7 && dice[0] == dice[1]),
        }
    }

    pub(crate) fn valid(self) -> bool {
        match self {
            Self::Place(n) | Self::Lay(n) => matches!(n, 4 | 5 | 6 | 8 | 9 | 10),
            Self::Hard(n) => matches!(n, 4 | 6 | 8 | 10),
        }
    }
}

/// A one-roll proposition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Prop {
    /// 2, 3, 4, 9, 10, 11, 12; 2 and 12 pay 2:1.
    Field,
    Seven,
    /// 2, 3 or 12 at 7:1.
    AnyCraps,
    /// One total (2, 3, 11 or 12) at 30:1 or 15:1.
    Total(u8),
    /// 2, 3, 12 at 3:1 and 11 at 7:1 on the whole stake.
    Ce,
}

impl Prop {
    /// Profit ratio when `total` wins, `None` when it loses.
    fn profit(self, total: u8) -> Option<(i128, i128)> {
        let ratio = match self {
            Self::Field => match total {
                2 | 12 => 2,
                3 | 4 | 9 | 10 | 11 => 1,
                _ => return None,
            },
            Self::Seven => (total == 7).then_some(4)?,
            Self::AnyCraps => matches!(total, 2 | 3 | 12).then_some(7)?,
            Self::Total(n) if n != total => return None,
            Self::Total(n) => {
                if matches!(n, 2 | 12) {
                    30
                } else {
                    15
                }
            }
            Self::Ce => match total {
                2 | 3 | 12 => 3,
                11 => 7,
                _ => return None,
            },
        };
        Some((ratio, 1))
    }
}

/// A leg that one roll settles or leaves waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RollBet {
    Prop(Prop),
    Window(WindowBet),
}

fn profit_cents(stake: Cents, (num, den): (i128, i128)) -> Result<i64, RatioError> {
    let profit = stake.ratio().checked_mul(Ratio::new(num, den)?)?.floor();
    i64::try_from(profit).map_err(|_| RatioError::Overflow)
}

/// The 36 ordered dice of one roll, in a fixed order; each has probability 1/36.
pub(crate) fn dice() -> impl Iterator<Item = [u8; 2]> {
    (1..=6_u8).flat_map(|first| (1..=6_u8).map(move |second| [first, second]))
}

/// The leg's player net on each of the 36 dice: `⌊S·b⌋` on a win, −S on a loss, and 0 when a
/// removable bet waits (taken down at par at the end of its one-roll window).
pub(crate) fn roll_nets(bet: RollBet, stake: Cents) -> Result<Vec<i64>, RatioError> {
    let loss = stake.0.checked_neg().ok_or(RatioError::Overflow)?;
    dice()
        .map(|dice| {
            let fate = match bet {
                RollBet::Prop(prop) => Some(prop.profit(dice[0] + dice[1])),
                RollBet::Window(window) => window
                    .resolves(dice)
                    .map(|won| won.then(|| window.profit_ratio())),
            };
            match fate {
                None => Ok(0),
                Some(None) => Ok(loss),
                Some(Some(ratio)) => profit_cents(stake, ratio),
            }
        })
        .collect()
}

/// Exact law of a removable bet over a window of `rolls` eligible rolls: win, lose, or
/// taken down at par (net 0) when the window ends unresolved.
pub(crate) fn window_outcomes(
    bet: WindowBet,
    stake: Cents,
    rolls: u8,
) -> Result<Vec<Outcome>, RatioError> {
    let (p, q, b) = bet.per_roll()?;
    let resolve_rate = p.checked_add(q)?;
    let unresolved = Ratio::ONE
        .checked_sub(resolve_rate)?
        .checked_pow(u32::from(rolls))?;
    let resolved = Ratio::ONE.checked_sub(unresolved)?;
    let profit = stake.ratio().checked_mul(b)?.floor();
    Ok(vec![
        Outcome {
            probability: p.checked_mul(resolved)?.checked_div(resolve_rate)?,
            net: i64::try_from(profit).map_err(|_| RatioError::Overflow)?,
        },
        Outcome {
            probability: q.checked_mul(resolved)?.checked_div(resolve_rate)?,
            net: stake.0.checked_neg().ok_or(RatioError::Overflow)?,
        },
        Outcome {
            probability: unresolved,
            net: 0,
        },
    ])
}

/// Row for attached odds on `point`: 4/10, 5/9 and 6/8 share a law.
pub(crate) fn odds_row(take: bool, point: u16) -> Option<&'static str> {
    Some(match (take, point) {
        (true, 4 | 10) => "craps.take_odds.4",
        (true, 5 | 9) => "craps.take_odds.5",
        (true, 6 | 8) => "craps.take_odds.6",
        (false, 4 | 10) => "craps.lay_odds.4",
        (false, 5 | 9) => "craps.lay_odds.5",
        (false, 6 | 8) => "craps.lay_odds.6",
        _ => return None,
    })
}
