//! Blackjack's and Lightning Blackjack's side of the adapter contract (ticket 22): the book
//! of a round, the tables' `validate_book` hooks and the Lightning boost a round pays.
use super::rules::{score, Bet, Decision, Money, Phase, Settlement, Table, SEATS};
use crate::economy::{
    adapter::TargetLimits,
    journal::events::StakeKind,
    quote::{
        types::{Carry, GameId, Leg, QuoteRequest, TableState, Target},
        validate::{InvalidBook, ValidateBook},
    },
    units::{CarryMultiplier, Cents},
};

/// Every chip Blackjack offers is a multiple of $0.50, which is also its minimum.
pub const STAKE_QUANTUM: Money = 50;
/// Every Lightning Blackjack chip is a whole CHIP; the Main is $1 to $5,000.
pub const LIGHTNING_QUANTUM: Money = 100;
pub const LIGHTNING_MAXIMUM: Money = 500_000;

/// A Lightning round's frozen boost: the eligible part of the Main (up to the carry's limit),
/// the Main, the carried multiplier and the carry's limit L, and the offer set drawn for the
/// round. A winning hand's eligible profit is paid at the multiplier instead of its base odds;
/// the round's best winning hand earns the offer at its category as the next carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boost {
    pub eligible: Money,
    pub stake: Money,
    pub multiplier: u8,
    pub limit: Money,
    pub offer: [u8; 6],
}

/// The offer category of a winning hand: ≤ 17, 18, 19, 20, 21, then a natural.
fn category(result: &Settlement, table: &Table) -> Option<usize> {
    let natural = result.label == "BLACKJACK";
    if !(natural || result.label == "WIN") {
        return None;
    }
    let hand = table.seats.get(result.seat)?.hands.get(result.hand?)?;
    Some(if natural {
        5
    } else {
        match score(&hand.cards).0 {
            0..=17 => 0,
            18 => 1,
            19 => 2,
            20 => 3,
            _ => 4,
        }
    })
}

/// The highest offer category among the round's winning hands; `None` when no hand wins.
#[must_use]
pub fn winning_category(results: &[Settlement], table: &Table) -> Option<usize> {
    results
        .iter()
        .filter_map(|result| category(result, table))
        .max()
}

impl Boost {
    /// The profit the boost adds to one result: zero for losses, pushes, side bets,
    /// insurance and the fee.
    #[must_use]
    pub fn addition(self, result: &Settlement) -> Money {
        let natural = result.label == "BLACKJACK";
        if result.hand.is_none() || !(natural || result.label == "WIN") {
            return 0;
        }
        if self.eligible <= 0 || self.stake <= 0 {
            return 0;
        }
        let eligible = result.stake * self.eligible / self.stake;
        let base_profit = if natural { eligible * 3 / 2 } else { eligible };
        eligible * i64::from(self.multiplier) - base_profit
    }

    /// The carry this round redeems, as its quote freezes it.
    #[must_use]
    pub fn carry(self) -> Carry {
        let carry = Carry {
            multiplier: CarryMultiplier(self.multiplier),
            limit: Cents(self.limit),
        };
        if carry.is_held() {
            carry
        } else {
            Carry::NONE
        }
    }

    /// The carry the round earns: the offer at its best winning hand's category.
    #[must_use]
    pub fn earned(self, results: &[Settlement], table: &Table) -> Option<CarryMultiplier> {
        let category = winning_category(results, table)?;
        self.offer.get(category).map(|m| CarryMultiplier(*m))
    }
}

/// Which table the cards are dealt at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Five seats × Main, Perfect Pairs and 21+3.
    Classic,
    /// One Main plus its equal Lightning fee, and the boost this round redeems.
    Lightning(Boost),
}

impl Variant {
    #[must_use]
    pub const fn game(self) -> GameId {
        match self {
            Self::Classic => GameId::Blackjack,
            Self::Lightning(_) => GameId::LightningBlackjack,
        }
    }

    /// The book on the table as a quote request on the unseen composition.
    #[must_use]
    pub fn request(self, table: &Table) -> QuoteRequest {
        let mut legs = vec![];
        for (seat, model) in table.seats.iter().enumerate() {
            for bet in Bet::ALL {
                let stake = model.stakes[bet.index()];
                if stake > 0 {
                    legs.push(Leg::new(family(bet), seat_target(seat), Cents(stake)));
                }
            }
        }
        let table = match self {
            Self::Classic => TableState::Shoe {
                shoe: table.unseen(),
            },
            Self::Lightning(boost) => TableState::LightningCarry {
                carry: boost.carry(),
            },
        };
        QuoteRequest {
            game: self.game(),
            legs,
            table,
        }
    }

    /// The carry the round earns at Lightning; `None` at the classic table.
    #[must_use]
    pub fn earned(self, results: &[Settlement], table: &Table) -> Option<CarryMultiplier> {
        match self {
            Self::Classic => None,
            Self::Lightning(boost) => boost.earned(results, table),
        }
    }

    /// The book on the table with `chip` more cents on `bet` at `seat`.
    #[must_use]
    pub fn request_with(self, table: &Table, seat: usize, bet: Bet, chip: Money) -> QuoteRequest {
        let mut request = self.request(table);
        let (name, target) = (family(bet), seat_target(seat));
        match request
            .legs
            .iter_mut()
            .find(|leg| leg.family == name && leg.target == target)
        {
            Some(leg) => leg.stake = Cents(leg.stake.0.saturating_add(chip)),
            None => request.legs.push(Leg::new(name, target, Cents(chip))),
        }
        request
    }

    /// The table's own settlement rules.
    #[must_use]
    pub const fn rules(self) -> Rules {
        Rules(self)
    }

    /// The CHIPS a placed but uncommitted book holds back: its stakes, and at Lightning the
    /// equal fee the Main carries.
    #[must_use]
    pub fn reserved(self, table: &Table) -> Money {
        match self {
            Self::Classic => table.active(),
            Self::Lightning(_) => table.active() + table.seats[0].stakes[Bet::Main.index()],
        }
    }

    /// The gross a round returns: every result's gross plus, at Lightning, the boost.
    #[must_use]
    pub fn gross(self, results: &[Settlement]) -> Money {
        let base: Money = results.iter().map(|result| result.gross).sum();
        match self {
            Self::Classic => base,
            Self::Lightning(boost) => {
                base + results.iter().map(|r| boost.addition(r)).sum::<Money>()
            }
        }
    }
}

fn family(bet: Bet) -> &'static str {
    match bet {
        Bet::Main => "Main",
        Bet::PerfectPairs => "PerfectPairs",
        Bet::TwentyOneThree => "TwentyOneThree",
    }
}

fn seat_target(seat: usize) -> Target {
    Target::number(u16::try_from(seat + 1).unwrap_or(u16::MAX))
}

/// The contingent stake a decision adds to the round's book now, and its kind; `None` for a
/// decision that adds none or is not open in this phase.
#[must_use]
pub fn contingent(table: &Table, decision: Decision) -> Option<(Money, StakeKind)> {
    let focused = || {
        table
            .turn
            .and_then(|(seat, hand)| table.seats.get(seat)?.hands.get(hand))
            .map(|hand| hand.stake)
    };
    let player = table.phase == Phase::Player;
    match decision {
        Decision::Split if player => focused().map(|stake| (stake, StakeKind::Split)),
        Decision::Double if player => focused().map(|stake| (stake, StakeKind::Double)),
        Decision::Insure if table.phase == Phase::Insurance => Some((
            table.seats.iter().map(|seat| seat.stakes[0] / 2).sum(),
            StakeKind::Insurance,
        )),
        Decision::Split
        | Decision::Double
        | Decision::Insure
        | Decision::Hit
        | Decision::Stand
        | Decision::DeclineInsurance
        | Decision::CashOut => None,
    }
}

/// The `validate_book` hook of a Blackjack table.
pub struct Rules(Variant);

impl ValidateBook for Rules {
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook> {
        match self.0 {
            Variant::Classic => {
                classic_limits().validate_book(request)?;
                side_bets_follow_a_main(request)
            }
            Variant::Lightning(_) => lightning_limits().validate_book(request),
        }
    }
}

fn classic_limits() -> TargetLimits<impl Fn(&str, Target) -> Option<Cents>> {
    let seat_maximum = Bet::ALL.iter().map(|bet| bet.maximum()).sum::<Money>();
    let seats = Money::try_from(SEATS).unwrap_or(Money::MAX);
    TargetLimits {
        game: GameId::Blackjack,
        quantum: Cents(STAKE_QUANTUM),
        table_limit: Cents(seat_maximum.saturating_mul(seats)),
        limit_of: |family_name: &str, target: Target| {
            let on_table = (0..SEATS).any(|seat| seat_target(seat) == target);
            Bet::ALL
                .into_iter()
                .find(|bet| on_table && family(*bet) == family_name)
                .map(|bet| Cents(bet.maximum()))
        },
    }
}

fn lightning_limits() -> TargetLimits<impl Fn(&str, Target) -> Option<Cents>> {
    TargetLimits {
        game: GameId::LightningBlackjack,
        quantum: Cents(LIGHTNING_QUANTUM),
        table_limit: Cents(LIGHTNING_MAXIMUM),
        limit_of: |family_name: &str, target: Target| {
            (family_name == "Main" && target == seat_target(0)).then_some(Cents(LIGHTNING_MAXIMUM))
        },
    }
}

/// A side bet is settled from its seat's opening cards, which only a Main deals.
fn side_bets_follow_a_main(request: &QuoteRequest) -> Result<(), InvalidBook> {
    for (leg, wager) in request.legs.iter().enumerate() {
        let has_main = request
            .legs
            .iter()
            .any(|other| other.family == "Main" && other.target == wager.target);
        if !has_main {
            return Err(InvalidBook::Rule(format!(
                "leg {leg}: {} {:?} needs the seat's Main",
                wager.family, wager.target
            )));
        }
    }
    Ok(())
}
