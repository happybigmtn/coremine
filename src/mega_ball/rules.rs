//! Offline reference slice settled by the AUTHORED Mega model `mega-ball-authored-v1`.
//! Exact per-card odds: research/economics/models/mega_ball.py.
use rand::{
    distr::{Distribution, Uniform},
    rngs::StdRng,
    seq::SliceRandom,
    SeedableRng,
};
use serde::{Deserialize, Serialize};
pub const STAKES: [i64; 12] = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2500, 10000];
pub const BUNDLES: [usize; 4] = [1, 10, 25, 100];
pub const MAX_CARDS: usize = 400;
pub const MAX_RETURN: i64 = 50_000_000;
/// Exposure limit on one player's total card stake per round (cards × price), so the
/// shared `MAX_RETURN` cap cannot push the whole-book house edge above 5%.
pub const MAX_ROUND_STAKE: i64 = 1_000_000;
pub const MODEL_ID: &str = "mega-ball-authored-v1";
/// Card gross per unit price for 0, 1, 2, 3, 4, 5 and 6+ completed lines.
pub const LINE_BASE: [i64; 7] = [0, 1, 5, 50, 250, 1000, 10000];
/// Mega multiplier and its integer draw weight (total 1000).
pub const MULTIPLIER_WEIGHTS: [(u16, u32); 7] = [
    (5, 490),
    (10, 295),
    (15, 90),
    (20, 50),
    (25, 40),
    (50, 20),
    (100, 15),
];
/// Number of Mega Balls in a round and its integer draw weight.
pub const MEGA_COUNT_WEIGHTS: [(usize, u32); 2] = [(1, 24), (2, 1)];
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Card {
    pub numbers: [u8; 25],
}
impl Card {
    pub fn validate(&self) -> Result<(), String> {
        if self.numbers[12] != 0 {
            return Err("Missing free center".into());
        }
        for col in 0..5 {
            let mut seen = Vec::new();
            for row in 0..5 {
                let n = self.numbers[col * 5 + row];
                if col == 2 && row == 2 {
                    continue;
                }
                if !(col as u8 * 10 + 1..=col as u8 * 10 + if col == 4 { 11 } else { 10 })
                    .contains(&n)
                    || seen.contains(&n)
                {
                    return Err("Invalid card column".into());
                }
                seen.push(n);
            }
        }
        Ok(())
    }
    pub fn lines(&self, balls: &[u8]) -> Vec<usize> {
        let marked = |i: usize| self.numbers[i] == 0 || balls.contains(&self.numbers[i]);
        let mut lines = Vec::new();
        for r in 0..5 {
            if (0..5).all(|c| marked(c * 5 + r)) {
                lines.push(r);
            }
        }
        for c in 0..5 {
            if (0..5).all(|r| marked(c * 5 + r)) {
                lines.push(5 + c);
            }
        }
        if (0..5).all(|i| marked(i * 6)) {
            lines.push(10);
        }
        if (0..5).all(|i| marked(i * 5 + 4 - i)) {
            lines.push(11);
        }
        lines
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Mega {
    pub number: u8,
    pub multiplier: u16,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Round {
    pub cards: Vec<Card>,
    pub stake_cents: i64,
    pub balls: Vec<u8>,
    pub megas: Vec<Mega>,
}
impl Round {
    pub fn validate(&self) -> Result<(), String> {
        if self.cards.is_empty()
            || self.cards.len() > MAX_CARDS
            || !STAKES.contains(&self.stake_cents)
            || self.balls.len() != 20
            || !(1..=2).contains(&self.megas.len())
        {
            return Err("Invalid round shape".into());
        }
        if self.cards.len() as i64 * self.stake_cents > MAX_ROUND_STAKE {
            return Err(round_stake_limit_message());
        }
        for c in &self.cards {
            c.validate()?;
        }
        let mut seen = Vec::new();
        for n in self
            .balls
            .iter()
            .copied()
            .chain(self.megas.iter().map(|m| m.number))
        {
            if !(1..=51).contains(&n) || seen.contains(&n) {
                return Err("Repeated/invalid ball".into());
            }
            seen.push(n);
        }
        if self
            .megas
            .iter()
            .any(|m| !(2..=100).contains(&m.multiplier))
        {
            return Err("Invalid Mega multiplier".into());
        }
        Ok(())
    }
    /// Card gross before the round cap: price × line base × the highest multiplier
    /// among Megas whose number lies on any completed line (boosts never stack).
    fn uncapped(&self, card: &Card, drawn: &[u8]) -> i64 {
        let lines = card.lines(drawn);
        let boost = self
            .megas
            .iter()
            .filter(|m| {
                lines.iter().any(|line| {
                    line_cells(*line)
                        .into_iter()
                        .any(|i| card.numbers[i] == m.number)
                })
            })
            .map(|m| i64::from(m.multiplier))
            .max()
            .unwrap_or(1);
        self.stake_cents * LINE_BASE[lines.len().min(6)] * boost
    }
    /// Gross per card, in purchase order, before the shared round cap.
    pub fn uncapped_returns(&self) -> Vec<i64> {
        let drawn = self
            .balls
            .iter()
            .copied()
            .chain(self.megas.iter().map(|m| m.number))
            .collect::<Vec<_>>();
        self.cards
            .iter()
            .map(|c| self.uncapped(c, &drawn))
            .collect()
    }
    /// Credited return per card, in purchase order, after the shared round cap.
    pub fn returns(&self) -> Result<Vec<i64>, String> {
        self.validate()?;
        Ok(allocate_cap(&self.uncapped_returns(), MAX_RETURN))
    }
    pub fn gross(&self) -> Result<i64, String> {
        self.validate()?;
        Ok(self.capped_gross())
    }
    /// The round's gross after the shared cap. Infallible: the economy adapter calls it on a
    /// round whose purchase `validate_book` already checked and whose balls the generator drew.
    pub fn capped_gross(&self) -> i64 {
        allocate_cap(&self.uncapped_returns(), MAX_RETURN)
            .iter()
            .sum()
    }
}

pub fn round_stake_limit_message() -> String {
    format!(
        "Round stake limit ${} reached — shared $500k cap",
        MAX_ROUND_STAKE / 100
    )
}

/// The largest gross a card at `price` can reach: 6+ lines at the top multiplier, limited to
/// the round cap, `min(price × 10,000 × 100, MAX_RETURN)`.
#[must_use]
pub fn max_card_gross(price: i64) -> i64 {
    let top = MULTIPLIER_WEIGHTS
        .iter()
        .map(|(multiplier, _)| i64::from(*multiplier))
        .max()
        .unwrap_or(1);
    price
        .saturating_mul(LINE_BASE[6])
        .saturating_mul(top)
        .min(MAX_RETURN)
}

/// True when the shared round cap cannot act on a book of cards at `prices` (ticket 24).
///
/// Argument: every card's gross is at most its `max_card_gross`, so whenever the sum of those
/// is ≤ `MAX_RETURN`, the capped grosses `allocate_cap` totals never exceed the cap and it
/// returns each card's own capped gross in every outcome; the book's gross is then the sum
/// of its cards' capped grosses, and its exact mean is the sum of the cards' exact means.
#[must_use]
pub fn cap_cannot_bind(prices: &[i64]) -> bool {
    let mut total = 0_i128;
    for price in prices {
        total += i128::from(max_card_gross(*price));
    }
    total <= i128::from(MAX_RETURN)
}

/// Divides a shared cap across one player's cards. Each card is first limited to `cap`;
/// if the total still exceeds it, card i gets floor(cap × c_i / total) and the leftover
/// cents go one each to the largest remainders, ties to the earlier card.
pub fn allocate_cap(uncapped: &[i64], cap: i64) -> Vec<i64> {
    let capped = uncapped.iter().map(|g| (*g).min(cap)).collect::<Vec<_>>();
    let total = capped.iter().map(|g| i128::from(*g)).sum::<i128>();
    if total <= i128::from(cap) {
        return capped;
    }
    let scaled = capped
        .iter()
        .map(|g| i128::from(*g) * i128::from(cap))
        .collect::<Vec<_>>();
    let mut shares = scaled
        .iter()
        .map(|s| i64::try_from(s / total).unwrap_or(cap))
        .collect::<Vec<_>>();
    let mut order = (0..shares.len()).collect::<Vec<_>>();
    order.sort_by_key(|i| (std::cmp::Reverse(scaled[*i] % total), *i));
    let leftover = cap - shares.iter().sum::<i64>();
    for i in order
        .into_iter()
        .take(usize::try_from(leftover).unwrap_or(0))
    {
        shares[i] += 1;
    }
    shares
}

fn weighted<T: Copy>(rng: &mut StdRng, table: &[(T, u32)]) -> T {
    let total = table.iter().map(|(_, w)| *w).sum::<u32>();
    let mut pick = Uniform::new(0, total)
        .expect("weight tables are non-empty constants")
        .sample(rng);
    for (value, weight) in table {
        if pick < *weight {
            return *value;
        }
        pick -= weight;
    }
    unreachable!("pick is below the weight total")
}
pub struct Generator {
    rng: StdRng,
}
impl Generator {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: StdRng::seed_from_u64(seed),
        }
    }
    pub fn card(&mut self) -> Card {
        let mut numbers = [0; 25];
        for col in 0..5 {
            let mut ns = (col as u8 * 10 + 1..=col as u8 * 10 + if col == 4 { 11 } else { 10 })
                .collect::<Vec<_>>();
            ns.shuffle(&mut self.rng);
            numbers[col * 5..col * 5 + 5].copy_from_slice(&ns[..5]);
        }
        numbers[12] = 0;
        Card { numbers }
    }
    pub fn round(&mut self, cards: Vec<Card>, stake_cents: i64) -> Round {
        let mut ns = (1..=51).collect::<Vec<_>>();
        ns.shuffle(&mut self.rng);
        let count = weighted(&mut self.rng, &MEGA_COUNT_WEIGHTS);
        let megas = ns[20..20 + count]
            .iter()
            .map(|number| Mega {
                number: *number,
                multiplier: weighted(&mut self.rng, &MULTIPLIER_WEIGHTS),
            })
            .collect();
        Round {
            cards,
            stake_cents,
            balls: ns[..20].to_vec(),
            megas,
        }
    }
}

pub fn line_cells(line: usize) -> [usize; 5] {
    std::array::from_fn(|i| match line {
        0..=4 => i * 5 + line,
        5..=9 => (line - 5) * 5 + i,
        10 => i * 6,
        _ => i * 5 + 4 - i,
    })
}
