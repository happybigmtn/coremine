//! Baccarat's side of the adapter contract (ticket 19): the wager-ledger family of every
//! target, the remaining-shoe quote request and the table's `validate_book` hook.
use super::rules::{Bet, BettingPolicy, Money, Table};
use crate::economy::{
    quote::{
        shoe::ShoeState,
        types::{GameId, Leg, QuoteRequest, TableState, Target},
        validate::{InvalidBook, ValidateBook},
    },
    units::Cents,
};
use std::collections::BTreeMap;

/// The wager-ledger family of a target (every Baccarat target has no instance).
#[must_use]
pub fn family(bet: Bet) -> &'static str {
    match bet {
        Bet::Player => "Player",
        Bet::Banker => "Banker",
        Bet::Tie => "Tie",
        Bet::PlayerPair => "PlayerPair",
        Bet::BankerPair => "BankerPair",
        Bet::PerfectPair => "PerfectPair",
        Bet::EitherPair => "EitherPair",
        Bet::PlayerBonus => "PlayerBonus",
        Bet::BankerBonus => "BankerBonus",
        Bet::SuperSix => "SuperSix",
    }
}

/// The book `stakes` as a quote request on the remaining shoe `shoe`, in the table's
/// commission mode (each mode is its own quote domain).
pub fn request<'a>(
    stakes: impl IntoIterator<Item = (&'a Bet, &'a Money)>,
    shoe: ShoeState,
    no_commission: bool,
) -> QuoteRequest {
    QuoteRequest {
        game: GameId::Baccarat,
        legs: stakes
            .into_iter()
            .map(|(bet, stake)| Leg::new(family(*bet), Target::None, Cents(*stake)))
            .collect(),
        table: TableState::Baccarat {
            shoe,
            no_commission,
        },
    }
}

/// The table's own submission rules as a `validate_book` hook: a book is valid exactly when
/// the table's submission pass would submit it unchanged (no target removed or trimmed).
pub struct BookRules {
    policy: BettingPolicy,
    no_commission: bool,
}

/// The `validate_book` hook of `table`'s policy and commission mode.
#[must_use]
pub fn rules(table: &Table) -> BookRules {
    BookRules {
        policy: table.policy.clone(),
        no_commission: table.no_commission,
    }
}

fn bet_of(leg: usize, family_name: &str, target: Target) -> Result<Bet, InvalidBook> {
    Bet::ALL
        .into_iter()
        .find(|bet| family(*bet) == family_name && target == Target::None)
        .ok_or_else(|| {
            InvalidBook::Rule(format!(
                "leg {leg}: {family_name} {target:?} is not on this table"
            ))
        })
}

impl BookRules {
    /// The book as (leg, stake) by target, refusing unknown and repeated targets.
    fn stakes(request: &QuoteRequest) -> Result<BTreeMap<Bet, (usize, Money)>, InvalidBook> {
        let mut stakes = BTreeMap::new();
        for (leg, wager) in request.legs.iter().enumerate() {
            let bet = bet_of(leg, &wager.family, wager.target)?;
            if stakes.insert(bet, (leg, wager.stake.0)).is_some() {
                return Err(InvalidBook::Rule(format!(
                    "leg {leg}: {} appears twice",
                    bet.name()
                )));
            }
        }
        Ok(stakes)
    }

    fn check_limits(&self, leg: usize, bet: Bet, stake: Money) -> Result<(), InvalidBook> {
        if bet == Bet::SuperSix && !self.no_commission {
            return Err(InvalidBook::Rule("Super 6 requires No Commission".into()));
        }
        let (minimum, maximum) = self.policy.limits.get(&bet).copied().ok_or_else(|| {
            InvalidBook::Rule(format!("{} is unavailable in this shoe", bet.name()))
        })?;
        if stake < minimum {
            return Err(InvalidBook::BelowMinimum {
                leg,
                stake: Cents(stake),
                minimum: Cents(minimum),
            });
        }
        if stake > maximum {
            return Err(InvalidBook::AboveMaximum {
                leg,
                stake: Cents(stake),
                maximum: Cents(maximum),
            });
        }
        Ok(())
    }

    /// A side wager's main-wager allowance, as the submission pass applies it: any stake above
    /// `main × n / d` is trimmed or (when the truncated excess is zero) removed.
    fn check_allowance(&self, bet: Bet, stake: Money, main: Money) -> Result<(), InvalidBook> {
        let Some(&(numerator, denominator)) = self.policy.coefficients.get(&bet) else {
            return Ok(());
        };
        if numerator == 0 {
            return Ok(());
        }
        let excess =
            i128::from(stake) * i128::from(denominator) - i128::from(main) * i128::from(numerator);
        if main == 0 || numerator < 0 || denominator <= 0 || excess > 0 {
            return Err(InvalidBook::Rule(format!(
                "{} exceeds its main-wager allowance",
                bet.name()
            )));
        }
        Ok(())
    }
}

impl ValidateBook for BookRules {
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook> {
        if request.game != GameId::Baccarat {
            return Err(InvalidBook::Rule(format!(
                "a {} book cannot be played at the baccarat table",
                request.game
            )));
        }
        let stakes = Self::stakes(request)?;
        let main: Money = [Bet::Player, Bet::Banker, Bet::Tie]
            .iter()
            .filter_map(|bet| stakes.get(bet).map(|&(_, stake)| stake))
            .sum();
        for (&bet, &(leg, stake)) in &stakes {
            self.check_limits(leg, bet, stake)?;
            self.check_allowance(bet, stake, main)?;
        }
        Ok(())
    }
}
