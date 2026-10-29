//! Blackjack's statistics figures (BJ-18; spec "Statistics body and favourites", grill
//! Q107–Q109, Q216–Q220): a fold over the identity's settled rounds, newest first, already cut
//! to the window by the server. Every figure is a count or an atomic-unit sum; rates and
//! shares are the drawer's formatting, never a figure.
//!
//! **Hole-safe by construction.** The only input is [`PublicRound`], a settled round's public
//! outcome: a dealer with an unturned (`null`) card or fewer than two cards does not read, so a
//! round in progress can never be counted. Nothing here sees the shoe, a seed or the table; the
//! only import from the rules crate is [`Card`], to read card labels (a test scans the `use`
//! lines). No figure groups cards by shoe, counts cards seen or orders results in sequence:
//! up cards and dealer totals are past public facts over the window. The shoe's unseen
//! composition is Cards left, a separate surface (grill F9).
use craps_terminal::blackjack::rules::Card;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The disclosure line the drawer always shows (Q217): rounds at a shoe are not independent.
pub const NOTE: &str =
    "Rounds share a shoe: the cards already dealt do change what is left. See Cards left.";

/// The dealer's final-total buckets in drawn order. `under-17` holds the rounds where every
/// hand busted or was a natural, so the dealer turned the hole card and drew nothing.
pub const DEALER_TOTALS: [&str; 8] = ["under-17", "17", "18", "19", "20", "21", "natural", "bust"];

/// The up-card buckets in drawn order: ten, jack, queen and king count together as `10`.
pub const UP_CARDS: [&str; 10] = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10"];

/// A side bet family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// PAIRS (`hand-N.perfect-pairs`).
    Pairs,
    /// TRIO (`hand-N.21-plus-3`).
    Trio,
}

impl Family {
    /// The family of a side target ID (ADR 0001), if it is one.
    #[must_use]
    pub fn of_target(target: &str) -> Option<Self> {
        let (spot, family) = target.split_once('.')?;
        spot_number(spot)?;
        match family {
            "perfect-pairs" => Some(Self::Pairs),
            "21-plus-3" => Some(Self::Trio),
            _ => None,
        }
    }

    /// The family's categories in drawn order (lowest-paying first), by their IDs.
    #[must_use]
    pub fn categories(self) -> &'static [&'static str] {
        match self {
            Self::Pairs => &["mixed", "coloured", "perfect"],
            Self::Trio => &[
                "flush",
                "straight",
                "three-of-a-kind",
                "straight-flush",
                "suited-three-of-a-kind",
            ],
        }
    }
}

/// The category ID of a side bet's return as the crate prices it today (`perfect_pairs`
/// 6 / 12 / 25, `twenty_one_three` 5 / 10 / 30 / 40 / 100): `None` for a miss (0) or a
/// multiplier the family does not pay. Categories are words, so a re-priced side bet keeps its
/// history; only this table moves with the price.
#[must_use]
pub fn category(family: Family, multiplier: i64) -> Option<&'static str> {
    let prices: &[i64] = match family {
        Family::Pairs => &[6, 12, 25],
        Family::Trio => &[5, 10, 30, 40, 100],
    };
    prices
        .iter()
        .position(|price| *price == multiplier)
        .and_then(|i| family.categories().get(i).copied())
}

/// `hand-N` → N, for N = 1…5.
fn spot_number(spot: &str) -> Option<u8> {
    let n: u8 = spot.strip_prefix("hand-")?.parse().ok()?;
    (1..=5).contains(&n).then_some(n)
}

/// The dealer's public hand once the round settled: every card face up, in deal order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "DealerWire")]
pub struct Dealer {
    /// Card labels in deal order (`AS`, `10H`, `KD`); the up card is the first.
    pub cards: Vec<String>,
    /// The final printed total.
    pub total: u8,
    pub bust: bool,
    pub natural: bool,
}

#[derive(Deserialize)]
struct DealerWire {
    cards: Vec<Option<String>>,
    total: u8,
    bust: bool,
    natural: bool,
}

impl TryFrom<DealerWire> for Dealer {
    type Error = String;

    fn try_from(wire: DealerWire) -> Result<Self, String> {
        let cards: Vec<String> = wire
            .cards
            .into_iter()
            .map(|card| card.ok_or_else(|| "the hole card is not turned".to_owned()))
            .collect::<Result<_, _>>()?;
        if cards.len() < 2 {
            return Err("the dealer has not turned the hole card".into());
        }
        for card in &cards {
            Card::parse(card).map_err(|e| format!("{card}: {e}"))?;
        }
        if wire.bust != (wire.total > 21) {
            return Err("the dealer's bust and total disagree".into());
        }
        if wire.natural && (cards.len() != 2 || wire.total != 21) {
            return Err("a dealer natural is two cards totalling 21".into());
        }
        Ok(Self {
            cards,
            total: wire.total,
            bust: wire.bust,
            natural: wire.natural,
        })
    }
}

impl Dealer {
    /// The up card's bucket in [`UP_CARDS`].
    fn up_card(&self) -> &'static str {
        let rank = self
            .cards
            .first()
            .and_then(|card| Card::parse(card).ok())
            .map_or(10, |card| card.rank.min(10));
        UP_CARDS
            .get(usize::from(rank.saturating_sub(1)))
            .copied()
            .unwrap_or("10")
    }

    /// The final total's bucket in [`DEALER_TOTALS`].
    fn bucket(&self) -> &'static str {
        if self.natural {
            "natural"
        } else if self.bust {
            "bust"
        } else {
            match self.total {
                17 => "17",
                18 => "18",
                19 => "19",
                20 => "20",
                21 => "21",
                _ => "under-17",
            }
        }
    }
}

/// A hand's result: the crate's `hand_result` labels (grill Q107 writes LOSE for LOSS; both
/// read).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandResult {
    #[serde(rename = "WIN")]
    Win,
    #[serde(rename = "LOSS", alias = "LOSE")]
    Loss,
    #[serde(rename = "PUSH")]
    Push,
    #[serde(rename = "BLACKJACK")]
    Blackjack,
    #[serde(rename = "BUST")]
    Bust,
}

/// One player hand's settled result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "HandWire")]
pub struct PublicHand {
    /// `hand-N/M` (ADR 0001): spot N, creation number M.
    pub id: String,
    pub result: HandResult,
    pub total: u8,
    /// The hand's whole stake, a double's added stake included.
    pub stake: i64,
    pub doubled: bool,
    pub from_split: bool,
}

#[derive(Deserialize)]
struct HandWire {
    id: String,
    result: HandResult,
    total: u8,
    stake: i64,
    doubled: bool,
    from_split: bool,
}

impl TryFrom<HandWire> for PublicHand {
    type Error = String;

    fn try_from(w: HandWire) -> Result<Self, String> {
        let (spot, creation) =
            w.id.split_once('/')
                .ok_or_else(|| format!("{} is not a hand ID", w.id))?;
        if spot_number(spot).is_none() || !matches!(creation, "1" | "2" | "3" | "4") {
            return Err(format!("{} is not a hand ID", w.id));
        }
        if w.stake < 0 {
            return Err(format!("{} has a negative stake", w.id));
        }
        Ok(Self {
            id: w.id,
            result: w.result,
            total: w.total,
            stake: w.stake,
            doubled: w.doubled,
            from_split: w.from_split,
        })
    }
}

impl PublicHand {
    /// The spot this hand is at (`hand-N`).
    fn spot(&self) -> &str {
        self.id
            .split_once('/')
            .map_or(self.id.as_str(), |(spot, _)| spot)
    }
}

/// A PAIRS or TRIO bet's settled result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SideWire")]
pub struct Side {
    /// `hand-N.perfect-pairs` or `hand-N.21-plus-3`.
    pub target: String,
    pub stake: i64,
    /// The paying category's ID, `null` for a miss.
    pub category: Option<String>,
    pub gross: i64,
}

#[derive(Deserialize)]
struct SideWire {
    target: String,
    stake: i64,
    category: Option<String>,
    gross: i64,
}

impl TryFrom<SideWire> for Side {
    type Error = String;

    fn try_from(w: SideWire) -> Result<Self, String> {
        let family = Family::of_target(&w.target)
            .ok_or_else(|| format!("{} is not a side target", w.target))?;
        if let Some(category) = &w.category {
            if !family.categories().contains(&category.as_str()) {
                return Err(format!("{category} is not a category of {}", w.target));
            }
        }
        if w.category.is_some() != (w.gross > 0) {
            return Err(format!("{}: a category is exactly a paid return", w.target));
        }
        Ok(Self {
            target: w.target,
            stake: w.stake,
            category: w.category,
            gross: w.gross,
        })
    }
}

impl Side {
    fn family(&self) -> Option<Family> {
        Family::of_target(&self.target)
    }
}

/// A spot's insurance and what it returned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Insurance {
    /// `hand-N`.
    pub spot: String,
    pub stake: i64,
    pub gross: i64,
}

/// One settled round's public outcome: the statistics' contract with the module's outcome
/// (S4 serializes these field names; a rename lands here in the same change).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RoundWire")]
pub struct PublicRound {
    pub dealer: Dealer,
    pub hands: Vec<PublicHand>,
    pub sides: Vec<Side>,
    pub insurance: Vec<Insurance>,
    /// Everything the round returned, atomic units.
    pub gross: i64,
    /// Gross less every stake, added stakes included (Q109).
    pub net: i64,
}

#[derive(Deserialize)]
struct RoundWire {
    dealer: Dealer,
    hands: Vec<PublicHand>,
    #[serde(default)]
    sides: Vec<Side>,
    #[serde(default)]
    insurance: Vec<Insurance>,
    gross: i64,
    net: i64,
}

impl TryFrom<RoundWire> for PublicRound {
    type Error = String;

    fn try_from(w: RoundWire) -> Result<Self, String> {
        if w.hands.is_empty() {
            return Err("a settled round has at least one hand".into());
        }
        let round = Self {
            dealer: w.dealer,
            hands: w.hands,
            sides: w.sides,
            insurance: w.insurance,
            gross: w.gross,
            net: w.net,
        };
        if round.gross - round.staked() != round.net {
            return Err("the round's net is not its gross less its stakes".into());
        }
        Ok(round)
    }
}

impl PublicRound {
    /// Every stake the round took: hands (added stakes included), side bets and insurance.
    #[must_use]
    pub fn staked(&self) -> i64 {
        self.hands.iter().map(|h| h.stake).sum::<i64>()
            + self.sides.iter().map(|s| s.stake).sum::<i64>()
            + self.insurance.iter().map(|i| i.stake).sum::<i64>()
    }
}

/// Five exclusive classes of a hand's result, summing to the hands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Results {
    pub natural: u32,
    /// Won, naturals apart.
    pub won: u32,
    pub pushed: u32,
    pub bust: u32,
    /// Lost, busts apart.
    pub lost: u32,
}

/// The dealer's final totals and up cards, each summing to the rounds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DealerFigures {
    pub totals: BTreeMap<&'static str, u32>,
    pub up_cards: BTreeMap<&'static str, u32>,
}

/// Doubled hands and their results.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Doubles {
    pub taken: u32,
    pub won: u32,
    pub pushed: u32,
    pub lost: u32,
}

/// Splits made, the hands they made and those hands' results.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Splits {
    /// Splits made: at each spot that split, its hands less one.
    pub taken: u32,
    /// Hands that came from a split.
    pub hands: u32,
    pub won: u32,
    pub pushed: u32,
    pub lost: u32,
}

/// A side bet family's bets, hits and hits by category (every category, zero included).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SideFigures {
    pub placed: u32,
    pub hit: u32,
    pub by_category: BTreeMap<&'static str, u32>,
}

impl SideFigures {
    fn new(family: Family) -> Self {
        Self {
            placed: 0,
            hit: 0,
            by_category: family.categories().iter().map(|c| (*c, 0)).collect(),
        }
    }
}

/// Insurance taken (spot stakes) and paid.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct InsuranceFigures {
    pub taken: u32,
    pub won: u32,
    pub staked: i64,
    pub gross: i64,
}

/// What the rounds staked, returned and netted, atomic units.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Money {
    pub staked: i64,
    pub gross: i64,
    pub net: i64,
}

/// What the statistics drawer shows for a window of settled rounds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Statistics {
    pub rounds: u32,
    pub hands: u32,
    pub results: Results,
    pub dealer: DealerFigures,
    pub doubles: Doubles,
    pub splits: Splits,
    pub pairs: SideFigures,
    pub trio: SideFigures,
    pub insurance: InsuranceFigures,
    pub money: Money,
    pub note: &'static str,
}

fn bump(map: &mut BTreeMap<&'static str, u32>, key: &'static str) {
    if let Some(count) = map.get_mut(key) {
        *count += 1;
    }
}

/// Won, pushed or lost, for doubles and splits (a natural counts as won, a bust as lost).
fn outcome(result: HandResult) -> (u32, u32, u32) {
    match result {
        HandResult::Win | HandResult::Blackjack => (1, 0, 0),
        HandResult::Push => (0, 1, 0),
        HandResult::Loss | HandResult::Bust => (0, 0, 1),
    }
}

/// The figures for `history`, the identity's settled rounds newest first, already cut to the
/// window.
#[must_use]
pub fn statistics(history: &[PublicRound]) -> Statistics {
    let zeros = |keys: &[&'static str]| keys.iter().map(|k| (*k, 0)).collect();
    let mut s = Statistics {
        rounds: 0,
        hands: 0,
        results: Results::default(),
        dealer: DealerFigures {
            totals: zeros(&DEALER_TOTALS),
            up_cards: zeros(&UP_CARDS),
        },
        doubles: Doubles::default(),
        splits: Splits::default(),
        pairs: SideFigures::new(Family::Pairs),
        trio: SideFigures::new(Family::Trio),
        insurance: InsuranceFigures::default(),
        money: Money::default(),
        note: NOTE,
    };
    for round in history {
        s.rounds += 1;
        bump(&mut s.dealer.totals, round.dealer.bucket());
        bump(&mut s.dealer.up_cards, round.dealer.up_card());
        let mut split_spots: BTreeMap<&str, u32> = BTreeMap::new();
        for hand in &round.hands {
            s.hands += 1;
            match hand.result {
                HandResult::Blackjack => s.results.natural += 1,
                HandResult::Win => s.results.won += 1,
                HandResult::Push => s.results.pushed += 1,
                HandResult::Bust => s.results.bust += 1,
                HandResult::Loss => s.results.lost += 1,
            }
            let (won, pushed, lost) = outcome(hand.result);
            if hand.doubled {
                s.doubles.taken += 1;
                s.doubles.won += won;
                s.doubles.pushed += pushed;
                s.doubles.lost += lost;
            }
            if hand.from_split {
                s.splits.hands += 1;
                s.splits.won += won;
                s.splits.pushed += pushed;
                s.splits.lost += lost;
                *split_spots.entry(hand.spot()).or_default() += 1;
            }
        }
        s.splits.taken += split_spots
            .values()
            .map(|n| n.saturating_sub(1))
            .sum::<u32>();
        for side in &round.sides {
            let figures = match side.family() {
                Some(Family::Pairs) => &mut s.pairs,
                Some(Family::Trio) => &mut s.trio,
                None => continue,
            };
            figures.placed += 1;
            if let Some(category) = &side.category {
                figures.hit += 1;
                if let Some(count) = figures.by_category.get_mut(category.as_str()) {
                    *count += 1;
                }
            }
        }
        for insurance in &round.insurance {
            s.insurance.taken += 1;
            s.insurance.won += u32::from(insurance.gross > 0);
            s.insurance.staked += insurance.stake;
            s.insurance.gross += insurance.gross;
        }
        s.money.staked += round.staked();
        s.money.gross += round.gross;
        s.money.net += round.net;
    }
    s
}
