//! Variant economics from captured in-game help and GameSetup. Evolution's lightning
//! event probabilities are undiscovered; local events follow the AUTHORED model
//! [`MODEL_ID`], priced exactly in research/economics/models/xxxtreme_lightning.py.
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub const CHIPS: [i64; 7] = [10, 50, 100, 500, 2500, 10000, 50000];
pub const INITIAL_BALANCE: i64 = 100_000;
/// The stake step and minimum per target, $0.10.
pub const STAKE_QUANTUM: i64 = 10;
/// The table maximum over the whole book (A7).
pub const TABLE_LIMIT: i64 = 12_500_000;
pub const WHEEL: [u8; 37] = [
    0, 32, 15, 19, 4, 21, 2, 25, 17, 34, 6, 27, 13, 36, 11, 30, 8, 23, 10, 5, 24, 16, 33, 1, 20,
    14, 31, 9, 22, 18, 29, 7, 28, 12, 35, 3, 26,
];
const RED: [u8; 18] = [
    1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36,
];
/// AUTHORED lightning model (not recovered Evolution weights). Mirrored by
/// research/economics/models/xxxtreme_lightning.py; change both together.
pub const MODEL_ID: &str = "xxxtreme-lightning-v1-authored-2026-10-14";
pub const BASE_COUNT_WEIGHTS: [(u8, u32); 5] = [(1, 10), (2, 20), (3, 30), (4, 25), (5, 15)];
pub const BASE_VALUE_WEIGHTS: [(u16, u32); 9] = [
    (50, 300),
    (100, 240),
    (150, 140),
    (200, 100),
    (250, 70),
    (300, 50),
    (350, 40),
    (400, 30),
    (500, 30),
];
pub const CHAIN_PER_MILLE: u32 = 300;
pub const CHAIN_COUNT_WEIGHTS: [(u8, u32); 5] = [(1, 40), (2, 30), (3, 15), (4, 10), (5, 5)];
pub const CHAIN_VALUE_WEIGHTS: [(u16, u32); 2] = [(50, 60), (100, 40)];
pub const DOUBLE_PER_MILLE: u32 = 201;
pub const DOUBLE_ELIGIBLE_MIN: u16 = 100;
pub const DOUBLE_SECOND_WEIGHTS: [(u16, u32); 4] = [(500, 50), (700, 25), (1000, 15), (1500, 10)];
/// Exact straight-up house edge (numerator, denominator) derived by the model script.
pub const STRAIGHT_EDGE: (u64, u64) = (3_181_870_591, 109_520_000_000);

/// Unbiased integer-weighted draw: one uniform `0..total` sample, no resampling.
fn weighted<T: Copy>(rng: &mut StdRng, table: &[(T, u32)]) -> T {
    let total = table.iter().map(|&(_, weight)| weight).sum::<u32>();
    let mut draw = rng.random_range(0..total);
    for &(value, weight) in table {
        if draw < weight {
            return value;
        }
        draw -= weight;
    }
    unreachable!("a draw below the summed weights always lands in a bucket")
}

pub fn red(number: u8) -> bool {
    RED.contains(&number)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum Bet {
    Straight(u8),
    Split([u8; 2]),
    Street(u8),
    ZeroTrio(u8),
    Corner(u8),
    ZeroFour,
    Line(u8),
    Column(u8),
    Dozen(u8),
    Red,
    Black,
    Even,
    Odd,
    Low,
    High,
}
impl Bet {
    pub fn roster() -> Vec<Self> {
        let mut bets = (0..=36).map(Self::Straight).collect::<Vec<_>>();
        for a in 1..=36 {
            if a % 3 != 0 {
                bets.push(Self::Split([a, a + 1]));
            }
            if a <= 33 {
                bets.push(Self::Split([a, a + 3]));
            }
        }
        for b in 1..=3 {
            bets.push(Self::Split([0, b]));
        }
        for n in (1..=34).step_by(3) {
            bets.push(Self::Street(n));
        }
        bets.extend([Self::ZeroTrio(1), Self::ZeroTrio(2), Self::ZeroFour]);
        for n in 1..=32 {
            if n % 3 != 0 {
                bets.push(Self::Corner(n));
            }
        }
        for n in (1..=31).step_by(3) {
            bets.push(Self::Line(n));
        }
        for n in 1..=3 {
            bets.extend([Self::Column(n), Self::Dozen(n)]);
        }
        bets.extend([
            Self::Red,
            Self::Black,
            Self::Even,
            Self::Odd,
            Self::Low,
            Self::High,
        ]);
        bets
    }
    pub fn valid(self) -> bool {
        Self::roster().contains(&self)
    }
    pub fn numbers(self) -> Vec<u8> {
        if !self.valid() {
            return vec![];
        }
        match self {
            Self::Straight(n) => vec![n],
            Self::Split(n) => n.to_vec(),
            Self::Street(n) => (n..n + 3).collect(),
            Self::ZeroTrio(n) => vec![0, n, n + 1],
            Self::Corner(n) => vec![n, n + 1, n + 3, n + 4],
            Self::ZeroFour => vec![0, 1, 2, 3],
            Self::Line(n) => (n..n + 6).collect(),
            Self::Column(n) => (n..=36).step_by(3).collect(),
            Self::Dozen(n) => ((n - 1) * 12 + 1..=n * 12).collect(),
            Self::Red => RED.to_vec(),
            Self::Black => (1..=36).filter(|n| !red(*n)).collect(),
            Self::Even => (2..=36).step_by(2).collect(),
            Self::Odd => (1..=35).step_by(2).collect(),
            Self::Low => (1..=18).collect(),
            Self::High => (19..=36).collect(),
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Straight(n) => format!("Straight {n}"),
            Self::Split([a, b]) => format!("Split {a}/{b}"),
            Self::Street(n) => format!("Street {n}–{}", n + 2),
            Self::ZeroTrio(n) => format!("Street 0/{n}/{}", n + 1),
            Self::Corner(n) => format!("Corner {n}/{}/{}/{}", n + 1, n + 3, n + 4),
            Self::ZeroFour => "First four 0/1/2/3".into(),
            Self::Line(n) => format!("Line {n}–{}", n + 5),
            Self::Column(n) => format!("Column {n}"),
            Self::Dozen(n) => format!("Dozen {n}"),
            Self::Red => "Red".into(),
            Self::Black => "Black".into(),
            Self::Even => "Even".into(),
            Self::Odd => "Odd".into(),
            Self::Low => "1–18".into(),
            Self::High => "19–36".into(),
        }
    }
    pub fn mnemonic(self) -> String {
        match self {
            Self::Straight(n) => n.to_string(),
            Self::Split([a, b]) => format!("s{a}/{b}"),
            Self::Street(n) => format!("st{n}"),
            Self::ZeroTrio(n) => format!("z{n}"),
            Self::Corner(n) => format!("c{n}"),
            Self::ZeroFour => "z4".into(),
            Self::Line(n) => format!("l{n}"),
            Self::Column(n) => format!("co{n}"),
            Self::Dozen(n) => format!("d{n}"),
            Self::Red => "r".into(),
            Self::Black => "b".into(),
            Self::Even => "e".into(),
            Self::Odd => "o".into(),
            Self::Low => "lo".into(),
            Self::High => "hi".into(),
        }
    }
    pub fn profit_ratio(self) -> u16 {
        match self {
            Self::Straight(_) => 19,
            Self::Split(_) => 17,
            Self::Street(_) | Self::ZeroTrio(_) => 11,
            Self::Corner(_) | Self::ZeroFour => 8,
            Self::Line(_) => 5,
            Self::Column(_) | Self::Dozen(_) => 2,
            _ => 1,
        }
    }
    pub fn limit(self) -> i64 {
        match self {
            Self::Straight(_) => 10_000,
            Self::Split(_) => 50_000,
            Self::Street(_) | Self::ZeroTrio(_) => 75_000,
            Self::Corner(_) | Self::ZeroFour => 100_000,
            Self::Line(_) => 150_000,
            Self::Column(_) | Self::Dozen(_) => 300_000,
            _ => 500_000,
        }
    }
    pub fn id(self) -> String {
        format!("roulette.{}", self.mnemonic())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lightning {
    pub number: u8,
    pub multiplier: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chain {
    pub from: u8,
    pub to: u8,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoubleStrike {
    pub number: u8,
    pub first: u16,
    pub second: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    pub number: u8,
    pub lightning: Vec<Lightning>,
    pub chains: Vec<Chain>,
    pub doubles: Vec<DoubleStrike>,
}
impl Round {
    pub fn validate(&self) -> Result<(), String> {
        if self.number > 36 || self.lightning.len() > 10 {
            return Err("Invalid European wheel or lightning count".into());
        }
        let mut numbers = BTreeSet::new();
        for l in &self.lightning {
            if l.number > 36 || !(50..=2000).contains(&l.multiplier) || !numbers.insert(l.number) {
                return Err("Invalid lightning multiplier/identity".into());
            }
        }
        for c in &self.chains {
            if c.from == c.to || !numbers.contains(&c.from) || !numbers.contains(&c.to) {
                return Err("Chain requires disclosed lightning endpoints".into());
            }
        }
        for d in &self.doubles {
            if d.first == 0 || d.second == 0 {
                return Err("Double-strike components must be positive".into());
            }
            if d.first.checked_add(d.second)
                != self
                    .lightning
                    .iter()
                    .find(|l| l.number == d.number)
                    .map(|l| l.multiplier)
            {
                return Err("Double strikes must sum to their final multiplier".into());
            }
        }
        Ok(())
    }
    pub fn return_multiple(&self, bet: Bet) -> u16 {
        if !bet.numbers().contains(&self.number) {
            return 0;
        }
        if let Bet::Straight(n) = bet {
            self.lightning
                .iter()
                .find(|l| l.number == n)
                .map_or(20, |l| l.multiplier)
        } else {
            bet.profit_ratio() + 1
        }
    }
}
#[derive(Clone, Debug)]
pub struct ResultRow {
    pub bet: Bet,
    pub stake: i64,
    pub gross: i64,
    pub net: i64,
    pub boosted: bool,
}
#[derive(Clone)]
struct Book {
    balance: i64,
    stakes: BTreeMap<Bet, i64>,
}
pub struct Table {
    pub balance: i64,
    pub stakes: BTreeMap<Bet, i64>,
    pub history: Vec<Round>,
    pub results: Vec<ResultRow>,
    previous: BTreeMap<Bet, i64>,
    undo: Vec<Book>,
    rng: StdRng,
}
impl Table {
    pub fn new(seed: u64) -> Self {
        Self {
            balance: INITIAL_BALANCE,
            stakes: BTreeMap::new(),
            history: vec![],
            results: vec![],
            previous: BTreeMap::new(),
            undo: vec![],
            rng: StdRng::seed_from_u64(seed),
        }
    }
    pub fn active(&self) -> i64 {
        self.stakes.values().sum()
    }
    pub fn eligibility(&self, bet: Bet, amount: i64) -> Result<(), String> {
        if !bet.valid() {
            return Err("Target is outside this European topology".into());
        }
        if self.stakes.get(&bet).copied().unwrap_or(0) >= bet.limit() {
            return Err("Per-target limit reached".into());
        }
        if amount < STAKE_QUANTUM || amount % STAKE_QUANTUM != 0 {
            return Err("Local minimum/step is $0.10".into());
        }
        if amount > self.balance {
            return Err("Insufficient local balance".into());
        }
        if self.stakes.get(&bet).copied().unwrap_or(0) + amount > bet.limit() {
            return Err("Per-target limit reached".into());
        }
        if self.active() + amount > TABLE_LIMIT {
            return Err("Table limit reached".into());
        }
        Ok(())
    }
    fn remember(&mut self) {
        if self.undo.len() >= 128 {
            self.undo.remove(0);
        }
        self.undo.push(Book {
            balance: self.balance,
            stakes: self.stakes.clone(),
        });
    }
    /// Projects native placement without reserving funds or recording an undo edit.
    ///
    /// # Errors
    /// Returns the same native placement refusal as [`Self::place`].
    pub fn preview_place(&self, bet: Bet, amount: i64) -> Result<BTreeMap<Bet, i64>, String> {
        let amount = amount.min(bet.limit() - self.stakes.get(&bet).copied().unwrap_or(0));
        self.eligibility(bet, amount)?;
        let mut book = self.stakes.clone();
        *book.entry(bet).or_default() += amount;
        Ok(book)
    }
    pub fn place(&mut self, bet: Bet, amount: i64) -> Result<(), String> {
        let book = self.preview_place(bet, amount)?;
        let amount =
            book.get(&bet).copied().unwrap_or(0) - self.stakes.get(&bet).copied().unwrap_or(0);
        self.remember();
        self.balance -= amount;
        self.stakes = book;
        Ok(())
    }
    pub fn undo(&mut self) -> Result<(), String> {
        let b = self.undo.pop().ok_or("No edit to undo")?;
        self.balance = b.balance;
        self.stakes = b.stakes;
        Ok(())
    }
    pub fn clear(&mut self) {
        if !self.stakes.is_empty() {
            self.remember();
            self.balance += self.active();
            self.stakes.clear();
        }
    }
    pub fn double(&mut self) -> Result<(), String> {
        if self.stakes.is_empty() {
            return Err("Place a bet first".into());
        }
        let changed = self
            .stakes
            .iter()
            .map(|(b, s)| (*b, (*s * 2).min(b.limit())))
            .collect::<BTreeMap<_, _>>();
        let cost = changed.values().sum::<i64>() - self.active();
        if cost > self.balance || self.active() + cost > TABLE_LIMIT {
            return Err("Insufficient balance/table capacity to double all bets".into());
        }
        self.remember();
        self.balance -= cost;
        self.stakes = changed;
        Ok(())
    }
    pub fn rebet(&mut self) -> Result<(), String> {
        if !self.stakes.is_empty() {
            return Err("Clear the current book before rebetting".into());
        }
        let cost = self.previous.values().sum::<i64>();
        if cost == 0 || cost > self.balance {
            return Err("No affordable previous book".into());
        }
        self.remember();
        self.stakes = self.previous.clone();
        self.balance -= cost;
        Ok(())
    }
    /// The gross the book returns on `round`: each target's stake times its return multiple.
    pub fn gross(&self, round: &Round) -> i64 {
        self.stakes
            .iter()
            .map(|(bet, stake)| stake * i64::from(round.return_multiple(*bet)))
            .sum()
    }
    pub fn settle(&mut self, round: Round) -> Result<(), String> {
        round.validate()?;
        if self.stakes.is_empty() {
            return Err("No committed wagers".into());
        }
        self.previous = self.stakes.clone();
        self.results.clear();
        for (bet, stake) in std::mem::take(&mut self.stakes) {
            let gross = stake * i64::from(round.return_multiple(bet));
            self.balance += gross;
            self.results.push(ResultRow {
                bet,
                stake,
                gross,
                net: gross - stake,
                boosted: matches!(bet, Bet::Straight(_)) && gross > stake * 20,
            });
        }
        self.history.push(round);
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        self.undo.clear();
        Ok(())
    }
    /// Draws one round from the AUTHORED model [`MODEL_ID`]; the wheel pocket is
    /// independent of every lightning draw.
    pub fn demonstration_round(&mut self) -> Round {
        let number = self.rng.random_range(0..=36);
        let mut picks = (0..=36).collect::<Vec<u8>>();
        picks.shuffle(&mut self.rng);
        let base = usize::from(weighted(&mut self.rng, &BASE_COUNT_WEIGHTS));
        let mut lightning = vec![];
        for &number in &picks[..base] {
            let multiplier = weighted(&mut self.rng, &BASE_VALUE_WEIGHTS);
            lightning.push(Lightning { number, multiplier });
        }
        let mut chains = vec![];
        if self.rng.random_range(0..1000) < CHAIN_PER_MILLE {
            let added = usize::from(weighted(&mut self.rng, &CHAIN_COUNT_WEIGHTS));
            for &to in &picks[base..base + added] {
                let from = lightning[self.rng.random_range(0..base)].number;
                let multiplier = weighted(&mut self.rng, &CHAIN_VALUE_WEIGHTS);
                chains.push(Chain { from, to });
                lightning.push(Lightning {
                    number: to,
                    multiplier,
                });
            }
        }
        let mut doubles = vec![];
        if self.rng.random_range(0..1000) < DOUBLE_PER_MILLE {
            let eligible = (0..base)
                .filter(|&i| lightning[i].multiplier >= DOUBLE_ELIGIBLE_MIN)
                .collect::<Vec<_>>();
            if !eligible.is_empty() {
                let target = eligible[self.rng.random_range(0..eligible.len())];
                let second = weighted(&mut self.rng, &DOUBLE_SECOND_WEIGHTS);
                let struck = &mut lightning[target];
                doubles.push(DoubleStrike {
                    number: struck.number,
                    first: struck.multiplier,
                    second,
                });
                struck.multiplier += second;
            }
        }
        Round {
            number,
            lightning,
            chains,
            doubles,
        }
    }
}
