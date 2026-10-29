//! Exact remaining-shoe law over card identities for the Lightning and Golden Wealth Baccarat
//! mains (ECONOMY §3.11, §4; D72).
//!
//! The boost of a winning hand is the product of the multipliers of its selected identities,
//! every physical copy counting, and the selection is drawn from a virtual 52-card deck
//! independently of the shoe. So the law of a main needs, for each winner, the identity
//! signature of the winning hand: how many of its identities appear once, twice or three times.
//!
//! Identities of different ranks never coincide, and the weight of an ordered deal is the
//! product over identities of the falling factorial of its copies, whatever the order. The
//! deal is therefore enumerated by rank, and each rank's suits are summed once into a table
//! keyed by how many Player and Banker cards share that rank.
use crate::economy::{
    quote::shoe::{ShoeState, SUITS},
    ratio::{Ratio, RatioError},
};
use std::collections::BTreeMap;

const RANKS: usize = 13;
/// The virtual deck the selection is drawn from.
const VIRTUAL_DECK: u64 = 52;
/// Most cards of one hand.
const HAND: usize = 3;

/// An authored selector: how many identities are selected, and each one's multiplier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selector {
    pub count_weights: &'static [(u64, u64)],
    pub multiplier_weights: &'static [(i64, u64)],
}

/// `lightning-baccarat/authored-v3` (`src/lightning_baccarat/rules.rs::MODEL`).
pub(crate) const LIGHTNING_V3: Selector = Selector {
    count_weights: &[(1, 26), (2, 22), (3, 20), (4, 18), (5, 14)],
    multiplier_weights: &[(2, 26), (3, 22), (4, 20), (5, 18), (8, 14)],
};

/// `golden-wealth-baccarat/authored-v3` (`src/golden_wealth_baccarat/rules.rs::MODEL`).
pub(crate) const GOLDEN_WEALTH_V3: Selector = Selector {
    count_weights: &[(5, 1)],
    multiplier_weights: &[(2, 80), (3, 8), (5, 3), (8, 9)],
};

/// How the cards of one hand that share a rank share identities: all distinct, one identity
/// twice, or one identity three times. A hand has at most three cards, so at most one of its
/// ranks holds more than one of them.
const COLLAPSES: usize = 3;

type ByCollapse = [u128; COLLAPSES];

/// Identity signature (identities dealt once, twice, three times) of a hand of `cards` cards.
const fn signature(cards: usize, collapse: usize) -> [u8; 3] {
    match (cards, collapse) {
        (2, 1) => [0, 1, 0],
        (3, 1) => [1, 1, 0],
        (_, 2) => [0, 0, 1],
        (3, _) => [3, 0, 0],
        _ => [2, 0, 0],
    }
}

fn mul(a: u128, b: u128) -> Result<u128, RatioError> {
    a.checked_mul(b).ok_or(RatioError::Overflow)
}

fn add_to(slot: &mut u128, weight: u128) -> Result<(), RatioError> {
    *slot = slot.checked_add(weight).ok_or(RatioError::Overflow)?;
    Ok(())
}

fn falling(n: u128, k: u32) -> Result<u128, RatioError> {
    (0..u128::from(k)).try_fold(1, |acc, i| mul(acc, n.saturating_sub(i)))
}

/// One rank's suits summed for a given number of Player and Banker cards of that rank.
#[derive(Clone, Copy, Default)]
struct Cell {
    total: u128,
    player: ByCollapse,
    banker: ByCollapse,
}

/// Cells by Player cards, then Banker cards, of one rank.
type RankTable = [[Cell; HAND + 1]; HAND + 1];

fn collapse(suits: &[usize]) -> usize {
    let mut copies = [0_usize; SUITS];
    for &suit in suits {
        copies[suit] += 1;
    }
    copies.into_iter().max().unwrap_or(0).saturating_sub(1)
}

/// Sums every assignment of suits to `player` + `banker` cards of one rank.
fn cell(suits: [u16; SUITS], player: usize, banker: usize) -> Result<Cell, RatioError> {
    let cards = player + banker;
    let mut out = Cell::default();
    let mut assignment = [0_usize; 2 * HAND];
    let assignment = &mut assignment[..cards];
    for code in 0..SUITS.pow(u32::try_from(cards).unwrap_or(0)) {
        let mut rest = code;
        let mut drawn = [0_u32; SUITS];
        for slot in assignment.iter_mut() {
            *slot = rest % SUITS;
            drawn[*slot] += 1;
            rest /= SUITS;
        }
        let weight = suits.iter().zip(drawn).try_fold(1, |acc, (&count, k)| {
            mul(acc, falling(u128::from(count), k)?)
        })?;
        let (p, b) = assignment.split_at(player);
        add_to(&mut out.total, weight)?;
        add_to(&mut out.player[collapse(p)], weight)?;
        add_to(&mut out.banker[collapse(b)], weight)?;
    }
    Ok(out)
}

fn rank_table(suits: [u16; SUITS]) -> Result<RankTable, RatioError> {
    let mut table = RankTable::default();
    for (player, row) in table.iter_mut().enumerate() {
        for (banker, slot) in row.iter_mut().enumerate() {
            *slot = cell(suits, player, banker)?;
        }
    }
    Ok(table)
}

/// Baccarat point value of a rank index (0 = Ace … 12 = King).
const fn value(rank: usize) -> usize {
    if rank < 9 {
        rank + 1
    } else {
        0
    }
}

fn banker_draws(total: usize, player_third: Option<usize>) -> bool {
    match player_third {
        None => total <= 5,
        Some(v) => match total {
            0..=2 => true,
            3 => v != 8,
            4 => (2..=7).contains(&v),
            5 => (4..=7).contains(&v),
            6 => (6..=7).contains(&v),
            _ => false,
        },
    }
}

/// Ordered-deal weights: ties, and per winning side by hand size (2, 3) and collapse.
#[derive(Default)]
struct Tally {
    player: [ByCollapse; 2],
    banker: [ByCollapse; 2],
    tie: u128,
}

/// Weight of the ranks dealt so far: in total, and by the collapse of each side's hand.
#[derive(Clone, Copy)]
struct Weights {
    total: u128,
    sides: [ByCollapse; 2],
}

impl Weights {
    const EMPTY: Self = Self {
        total: 1,
        sides: [[1, 0, 0]; 2],
    };

    /// Every weight times `factor`: the copies of a rank not dealt before when one of its
    /// cards is dealt (a lone card of a new rank changes no collapse).
    fn times(self, factor: u128) -> Result<Self, RatioError> {
        let mut sides = self.sides;
        for w in sides.iter_mut().flatten() {
            *w = mul(*w, factor)?;
        }
        Ok(Self {
            total: mul(self.total, factor)?,
            sides,
        })
    }
}

/// One side of a deal under construction.
#[derive(Clone, Copy, Default)]
struct Hand {
    cards: [u8; RANKS],
    len: usize,
    points: usize,
}

/// A rank-level deal under construction.
struct Deal<'a> {
    tables: &'a [RankTable; RANKS],
    left: [u32; RANKS],
    full: [u32; RANKS],
    /// Ranks dealt so far, in order.
    dealt: [usize; 2 * HAND],
    sides: [Hand; 2],
    /// Falling factor for the cards a short coup leaves undealt, by cards dealt (4, 5, 6).
    extension: [u128; 3],
    /// Orders of the initial pairs dealt as unordered pairs of ranks.
    orderings: u128,
    tally: Tally,
}

const PLAYER: usize = 0;
const BANKER: usize = 1;

impl Deal<'_> {
    fn cards(&self) -> usize {
        self.sides[PLAYER].len + self.sides[BANKER].len
    }

    /// Deals one card of `rank` to `side`, returning the new weights.
    fn take(&mut self, rank: usize, side: usize, weights: Weights) -> Result<Weights, RatioError> {
        let new_rank = self.left[rank] == self.full[rank];
        self.left[rank] -= 1;
        self.dealt[self.cards()] = rank;
        let hand = &mut self.sides[side];
        hand.cards[rank] += 1;
        hand.len += 1;
        hand.points += value(rank);
        if new_rank {
            weights.times(u128::from(self.full[rank]))
        } else {
            self.weights()
        }
    }

    fn put_back(&mut self, rank: usize, side: usize) {
        self.left[rank] += 1;
        let hand = &mut self.sides[side];
        hand.cards[rank] -= 1;
        hand.len -= 1;
        hand.points -= value(rank);
    }

    /// Weights of the dealt ranks, recomputed from the rank tables.
    fn weights(&self) -> Result<Weights, RatioError> {
        let mut total = 1_u128;
        let mut scalars = [1_u128; 2];
        let mut splits: [Option<ByCollapse>; 2] = [None; 2];
        let dealt = &self.dealt[..self.cards()];
        for (i, &rank) in dealt.iter().enumerate() {
            if dealt[..i].contains(&rank) {
                continue;
            }
            let own = [PLAYER, BANKER].map(|side| self.sides[side].cards[rank]);
            let cell = &self.tables[rank][usize::from(own[PLAYER])][usize::from(own[BANKER])];
            total = mul(total, cell.total)?;
            for (side, by) in [(PLAYER, cell.player), (BANKER, cell.banker)] {
                if own[side] >= 2 {
                    splits[side] = Some(by);
                } else {
                    scalars[side] = mul(scalars[side], cell.total)?;
                }
            }
        }
        let mut sides = [[0; COLLAPSES]; 2];
        for (side, out) in sides.iter_mut().enumerate() {
            let by = splits[side].unwrap_or([1, 0, 0]);
            for (slot, w) in out.iter_mut().zip(by) {
                *slot = mul(w, scalars[side])?;
            }
        }
        Ok(Weights { total, sides })
    }

    /// The winner when `side` holds `extra` more points: `None` on a tie.
    fn winner(&self, side: usize, extra: usize) -> Option<usize> {
        let mut points = [PLAYER, BANKER].map(|s| self.sides[s].points);
        points[side] += extra;
        match (points[PLAYER] % 10).cmp(&(points[BANKER] % 10)) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(PLAYER),
            std::cmp::Ordering::Less => Some(BANKER),
        }
    }

    /// Adds a finished coup of `cards` cards whose winning hand holds `hand` cards.
    fn record(
        &mut self,
        winner: Option<usize>,
        cards: usize,
        hand: usize,
        weights: Weights,
    ) -> Result<(), RatioError> {
        let scale = mul(self.orderings, self.extension[cards - 4])?;
        let Some(side) = winner else {
            return add_to(&mut self.tally.tie, mul(scale, weights.total)?);
        };
        let tally = if side == PLAYER {
            &mut self.tally.player[hand - 2]
        } else {
            &mut self.tally.banker[hand - 2]
        };
        for (slot, w) in tally.iter_mut().zip(weights.sides[side]) {
            add_to(slot, mul(scale, w)?)?;
        }
        Ok(())
    }

    /// Ends the coup with the cards dealt so far.
    fn finish(&mut self, weights: Weights) -> Result<(), RatioError> {
        let winner = self.winner(PLAYER, 0);
        let hand = winner.map_or(0, |side| self.sides[side].len);
        self.record(winner, self.cards(), hand, weights)
    }

    /// Ends the coup with one more card to `side`, from every rank whose value `last`
    /// accepts. Ranks not dealt yet change no collapse, so they are summed by winner and
    /// recorded once; a rank already dealt is dealt and recorded on its own.
    fn last_card(
        &mut self,
        side: usize,
        weights: Weights,
        last: impl Fn(usize) -> bool,
    ) -> Result<(), RatioError> {
        let mut new_ranks = [0_u128; 3];
        for rank in 0..RANKS {
            if self.left[rank] == 0 || !last(value(rank)) {
                continue;
            }
            if self.left[rank] == self.full[rank] {
                let winner = self.winner(side, value(rank));
                new_ranks[winner.map_or(2, |w| w)] += u128::from(self.full[rank]);
            } else {
                let next = self.take(rank, side, weights)?;
                self.finish(next)?;
                self.put_back(rank, side);
            }
        }
        let cards = self.cards() + 1;
        for (bucket, &copies) in new_ranks.iter().enumerate().filter(|(_, &c)| c > 0) {
            let winner = [Some(PLAYER), Some(BANKER), None][bucket];
            let hand = winner.map_or(0, |w| self.sides[w].len + usize::from(w == side));
            self.record(winner, cards, hand, weights.times(copies)?)?;
        }
        Ok(())
    }

    /// Completes a coup after the four initial cards.
    fn third_cards(&mut self, weights: Weights) -> Result<(), RatioError> {
        let (p, b) = (
            self.sides[PLAYER].points % 10,
            self.sides[BANKER].points % 10,
        );
        if p >= 8 || b >= 8 {
            self.finish(weights)
        } else if p <= 5 {
            self.last_card(PLAYER, weights, |third| !banker_draws(b, Some(third)))?;
            for rank in 0..RANKS {
                if self.left[rank] > 0 && banker_draws(b, Some(value(rank))) {
                    let next = self.take(rank, PLAYER, weights)?;
                    self.last_card(BANKER, next, |_| true)?;
                    self.put_back(rank, PLAYER);
                }
            }
            Ok(())
        } else if banker_draws(b, None) {
            self.last_card(BANKER, weights, |_| true)
        } else {
            self.finish(weights)
        }
    }

    /// Deals two initial cards to one side as an unordered pair of ranks, counting both
    /// orders of a mixed pair.
    fn pair(
        &mut self,
        side: usize,
        weights: Weights,
        mut visit: impl FnMut(&mut Self, u128, Weights) -> Result<(), RatioError>,
    ) -> Result<(), RatioError> {
        for first in 0..RANKS {
            if self.left[first] == 0 {
                continue;
            }
            let one = self.take(first, side, weights)?;
            for second in first..RANKS {
                if self.left[second] > 0 {
                    let two = self.take(second, side, one)?;
                    visit(self, if first == second { 1 } else { 2 }, two)?;
                    self.put_back(second, side);
                }
            }
            self.put_back(first, side);
        }
        Ok(())
    }
}

/// Ordered-deal weights of the next coup and their total; `None` when fewer than six cards
/// remain, `Overflow` when an oversized shoe exceeds exact `u128` counting.
fn deal_tally(shoe: &ShoeState) -> Result<Option<(Tally, u128)>, RatioError> {
    let n = u128::from(shoe.total());
    if n < 6 {
        return Ok(None);
    }
    let mut tables = [RankTable::default(); RANKS];
    for (table, &suits) in tables.iter_mut().zip(&shoe.counts) {
        *table = rank_table(suits)?;
    }
    let full = shoe.rank_counts();
    let mut deal = Deal {
        tables: &tables,
        left: full,
        full,
        dealt: [0; 2 * HAND],
        sides: [Hand::default(); 2],
        extension: [mul(n - 4, n - 5)?, n - 5, 1],
        orderings: 1,
        tally: Tally::default(),
    };
    deal.pair(PLAYER, Weights::EMPTY, |deal, player, weights| {
        deal.pair(BANKER, weights, |deal, banker, weights| {
            deal.orderings = player * banker;
            deal.third_cards(weights)
        })
    })?;
    Ok(Some((deal.tally, falling(n, 6)?)))
}

fn binomial(n: u64, k: u64) -> u128 {
    if k > n {
        return 0;
    }
    (0..k).fold(1_u128, |acc, i| acc * u128::from(n - i) / u128::from(i + 1))
}

fn ratio(num: u128, den: u128) -> Result<Ratio, RatioError> {
    let num = i128::try_from(num).map_err(|_| RatioError::Overflow)?;
    let den = i128::try_from(den).map_err(|_| RatioError::Overflow)?;
    Ratio::new(num, den)
}

impl Selector {
    /// P(a given `chosen` of a hand's `distinct` identities are exactly its selected ones).
    fn exactly(&self, chosen: u64, distinct: u64) -> Result<Ratio, RatioError> {
        let total: u64 = self.count_weights.iter().map(|&(_, w)| w).sum();
        let mut p = Ratio::ZERO;
        for &(count, weight) in self.count_weights.iter().filter(|&&(k, _)| k >= chosen) {
            let ways = binomial(VIRTUAL_DECK - distinct, count - chosen);
            let all = binomial(VIRTUAL_DECK, count) * u128::from(total);
            p = p.checked_add(ratio(u128::from(weight) * ways, all)?)?;
        }
        Ok(p)
    }

    /// Integer weights of the product of `powers` independent multipliers, each raised to
    /// its power, over a total of `(Σ weights)^powers.len()`.
    fn product(&self, powers: &[u32]) -> BTreeMap<i64, u128> {
        let mut out = BTreeMap::from([(1_i64, 1_u128)]);
        for &power in powers {
            let mut next = BTreeMap::new();
            for (&value, &weight) in &out {
                for &(m, w) in self.multiplier_weights {
                    *next.entry(value * m.pow(power)).or_insert(0) += weight * u128::from(w);
                }
            }
            out = next;
        }
        out
    }

    /// Adds to `law` the boosts of a hand with `signature` whose selected identities are
    /// exactly `selected` (how many of those dealt once, twice, three times).
    fn add_selected(
        &self,
        signature: [u8; 3],
        selected: [u8; 3],
        law: &mut BTreeMap<i64, Ratio>,
    ) -> Result<(), RatioError> {
        let mut subsets = 1_u128;
        let mut powers = Vec::new();
        for (power, (&dealt, &chosen)) in (1_u32..).zip(signature.iter().zip(&selected)) {
            subsets *= binomial(u64::from(dealt), u64::from(chosen));
            powers.extend(std::iter::repeat_n(power, usize::from(chosen)));
        }
        let distinct = u64::from(signature.iter().sum::<u8>());
        let chosen = u64::from(selected.iter().sum::<u8>());
        let p = self
            .exactly(chosen, distinct)?
            .checked_mul(ratio(subsets, 1)?)?;
        let unit: u128 = self
            .multiplier_weights
            .iter()
            .map(|&(_, w)| u128::from(w))
            .sum();
        let scale = unit.pow(u32::try_from(powers.len()).map_err(|_| RatioError::Overflow)?);
        for (value, weight) in self.product(&powers) {
            add(law, value, p.checked_mul(ratio(weight, scale)?)?)?;
        }
        Ok(())
    }

    /// Exact boost law of a winning hand with this identity signature.
    fn boost(&self, signature: [u8; 3]) -> Result<BTreeMap<i64, Ratio>, RatioError> {
        let mut law = BTreeMap::new();
        for once in 0..=signature[0] {
            for twice in 0..=signature[1] {
                for thrice in 0..=signature[2] {
                    self.add_selected(signature, [once, twice, thrice], &mut law)?;
                }
            }
        }
        Ok(law)
    }
}

fn add(law: &mut BTreeMap<i64, Ratio>, value: i64, p: Ratio) -> Result<(), RatioError> {
    let slot = law.entry(value).or_insert(Ratio::ZERO);
    *slot = slot.checked_add(p)?;
    Ok(())
}

/// Exact law of the next coup of a boosted game: P(tie), and per winning side the
/// probability of each boost of the winning hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BoostedLaw {
    pub tie: Ratio,
    pub player: Vec<(i64, Ratio)>,
    pub banker: Vec<(i64, Ratio)>,
}

fn side_law(
    selector: &Selector,
    weights: &[ByCollapse; 2],
    total: u128,
) -> Result<Vec<(i64, Ratio)>, RatioError> {
    let mut law: BTreeMap<i64, Ratio> = BTreeMap::new();
    for (cards, by_collapse) in (2..).zip(weights) {
        for (collapse, &weight) in by_collapse.iter().enumerate().filter(|(_, &w)| w > 0) {
            let hand = ratio(weight, total)?;
            for (value, p) in selector.boost(signature(cards, collapse))? {
                add(&mut law, value, hand.checked_mul(p)?)?;
            }
        }
    }
    Ok(law.into_iter().collect())
}

/// Exact law of the next boosted coup from the public unseen composition `shoe`, under
/// `selector`. `None` when fewer than six cards remain.
pub(crate) fn boosted_law(
    shoe: &ShoeState,
    selector: &Selector,
) -> Result<Option<BoostedLaw>, RatioError> {
    let Some((tally, total)) = deal_tally(shoe)? else {
        return Ok(None);
    };
    Ok(Some(BoostedLaw {
        tie: ratio(tally.tie, total)?,
        player: side_law(selector, &tally.player, total)?,
        banker: side_law(selector, &tally.banker, total)?,
    }))
}
