//! Remaining-shoe composition and exact conditional laws for Baccarat and Dragon Tiger mains.
//!
//! Cards are exchangeable, so the law of a coup depends only on the remaining counts. Weights
//! are exact integers over the falling factorial of the cards a coup can consume.
use crate::economy::ratio::{Ratio, RatioError};
use serde::{Deserialize, Serialize};

/// Suits per rank.
pub const SUITS: usize = 4;

/// The public unseen composition, by rank (index 0 = Ace … 12 = King) and suit (0..4): the
/// fresh shoe minus every card a player has seen (ECONOMY §3.1). Face-down burns stay in it,
/// so a quote never depends on, or reveals, a hidden card. It is the remaining-shoe state the
/// information commitment of a conditional quote hashes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ShoeState {
    pub counts: [[u16; SUITS]; 13],
}

impl ShoeState {
    /// A fresh shoe of `decks` decks (one card of each identity per deck).
    #[must_use]
    pub fn fresh(decks: u16) -> Self {
        Self {
            counts: [[decks; SUITS]; 13],
        }
    }

    /// Composition from a list of unseen cards as `(rank, suit)` (rank 1 = Ace … 13 = King,
    /// suit 0..4); `None` on a bad rank or suit.
    pub fn from_cards(cards: impl IntoIterator<Item = (u8, u8)>) -> Option<Self> {
        let mut counts = [[0_u16; SUITS]; 13];
        for (rank, suit) in cards {
            let slot = counts
                .get_mut(usize::from(rank.checked_sub(1)?))?
                .get_mut(usize::from(suit))?;
            *slot = slot.checked_add(1)?;
        }
        Some(Self { counts })
    }

    /// The composition after a player has seen one more card; `None` when no such card is
    /// unseen.
    #[must_use]
    pub fn seen(mut self, rank: u8, suit: u8) -> Option<Self> {
        let slot = self
            .counts
            .get_mut(usize::from(rank.checked_sub(1)?))?
            .get_mut(usize::from(suit))?;
        *slot = slot.checked_sub(1)?;
        Some(self)
    }

    #[must_use]
    pub fn total(&self) -> u32 {
        self.rank_counts().iter().sum()
    }

    /// Unseen cards per rank, suits summed.
    #[must_use]
    pub fn rank_counts(&self) -> [u32; 13] {
        self.counts
            .map(|suits| suits.iter().map(|&c| u32::from(c)).sum())
    }

    /// Counts by Baccarat point value (index = value 0..9; tens and faces are 0).
    fn baccarat_values(&self) -> [u128; 10] {
        let mut values = [0_u128; 10];
        for (index, count) in self.rank_counts().into_iter().enumerate() {
            let value = if index < 9 { index + 1 } else { 0 };
            values[value] += u128::from(count);
        }
        values
    }
}

/// Exact probabilities of the classes that settle every Baccarat main, Tie and Super Six.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaccaratLaw {
    pub player: Ratio,
    /// Banker wins with a final total other than 6.
    pub banker_other: Ratio,
    /// Banker wins with a final total of 6.
    pub banker_six: Ratio,
    pub tie: Ratio,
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

#[derive(Default)]
struct Tally {
    player: u128,
    banker_other: u128,
    banker_six: u128,
    tie: u128,
}

fn mul(factors: &[u128]) -> Result<u128, RatioError> {
    factors.iter().try_fold(1_u128, |acc, &f| {
        acc.checked_mul(f).ok_or(RatioError::Overflow)
    })
}

impl Tally {
    fn add(&mut self, player: usize, banker: usize, factors: &[u128]) -> Result<(), RatioError> {
        let slot = match player.cmp(&banker) {
            std::cmp::Ordering::Greater => &mut self.player,
            std::cmp::Ordering::Equal => &mut self.tie,
            std::cmp::Ordering::Less if banker == 6 => &mut self.banker_six,
            std::cmp::Ordering::Less => &mut self.banker_other,
        };
        *slot = slot
            .checked_add(mul(factors)?)
            .ok_or(RatioError::Overflow)?;
        Ok(())
    }
}

/// Draws one value from `values`, returning its weight and restoring the count afterwards.
fn each_value(
    values: &mut [u128; 10],
    mut visit: impl FnMut(&mut [u128; 10], usize, u128) -> Result<(), RatioError>,
) -> Result<(), RatioError> {
    for value in 0..10 {
        let count = values[value];
        if count == 0 {
            continue;
        }
        values[value] -= 1;
        visit(values, value, count)?;
        values[value] += 1;
    }
    Ok(())
}

/// Completes a non-natural coup after the four initial cards. `scale` is the weight of the
/// initial cards; `left` the cards remaining after them.
fn third_cards(
    values: &mut [u128; 10],
    p: usize,
    b: usize,
    scale: u128,
    tally: &mut Tally,
) -> Result<(), RatioError> {
    let left: u128 = values.iter().sum();
    if p <= 5 {
        each_value(values, |values, p3, w3| {
            let player = (p + p3) % 10;
            if banker_draws(b, Some(p3)) {
                each_value(values, |_, b3, w4| {
                    tally.add(player, (b + b3) % 10, &[scale, w3, w4])
                })
            } else {
                tally.add(player, b, &[scale, w3, left - 1])
            }
        })
    } else if banker_draws(b, None) {
        each_value(values, |_, b3, w3| {
            tally.add(p, (b + b3) % 10, &[scale, w3, left - 1])
        })
    } else {
        tally.add(p, b, &[scale, left, left - 1])
    }
}

/// Exact class law of the next Baccarat coup from `shoe`. Needs at least six cards.
///
/// # Errors
///
/// Fails when exact `i128` arithmetic overflows.
pub fn baccarat_law(shoe: &ShoeState) -> Result<Option<BaccaratLaw>, RatioError> {
    let n = u128::from(shoe.total());
    if n < 6 {
        return Ok(None);
    }
    let mut values = shoe.baccarat_values();
    let mut tally = Tally::default();
    each_value(&mut values, |values, p1, w1| {
        each_value(values, |values, b1, w2| {
            each_value(values, |values, p2, w3| {
                each_value(values, |values, b2, w4| {
                    let (p, b) = ((p1 + p2) % 10, (b1 + b2) % 10);
                    let scale = mul(&[w1, w2, w3, w4])?;
                    if p >= 8 || b >= 8 {
                        tally.add(p, b, &[scale, n - 4, n - 5])
                    } else {
                        third_cards(values, p, b, scale, &mut tally)
                    }
                })
            })
        })
    })?;
    let total = mul(&[n, n - 1, n - 2, n - 3, n - 4, n - 5])?;
    let ratio = |weight: u128| -> Result<Ratio, RatioError> {
        Ratio::new(
            i128::try_from(weight).map_err(|_| RatioError::Overflow)?,
            i128::try_from(total).map_err(|_| RatioError::Overflow)?,
        )
    };
    Ok(Some(BaccaratLaw {
        player: ratio(tally.player)?,
        banker_other: ratio(tally.banker_other)?,
        banker_six: ratio(tally.banker_six)?,
        tie: ratio(tally.tie)?,
    }))
}

/// Exact class law of the next Dragon Tiger deal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragonTigerLaw {
    pub dragon: Ratio,
    pub tiger: Ratio,
    /// Equal ranks, suited or not.
    pub tie: Ratio,
}

/// Exact class law of the next Dragon Tiger deal from `shoe` (Ace low). Needs two cards.
///
/// # Errors
///
/// Fails when exact `i128` arithmetic overflows.
pub fn dragon_tiger_law(shoe: &ShoeState) -> Result<Option<DragonTigerLaw>, RatioError> {
    let n = i128::from(shoe.total());
    if n < 2 {
        return Ok(None);
    }
    let counts = shoe.rank_counts().map(i128::from);
    let mut dragon = 0_i128;
    let mut tie = 0_i128;
    for (high, &a) in counts.iter().enumerate() {
        tie += a * (a - 1).max(0);
        dragon += a * counts[..high].iter().sum::<i128>();
    }
    let total = n * (n - 1);
    Ok(Some(DragonTigerLaw {
        dragon: Ratio::new(dragon, total)?,
        tiger: Ratio::new(dragon, total)?,
        tie: Ratio::new(tie, total)?,
    }))
}
