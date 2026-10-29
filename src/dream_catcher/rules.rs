//! Own captured help/config authority; cap basis is a documented provisional policy.
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
pub const CHIPS: [i64; 7] = [10, 50, 100, 500, 2500, 10000, 50000];
/// The stake step and minimum per number, $0.10.
pub const STAKE_QUANTUM: i64 = 10;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Bet {
    One,
    Two,
    Five,
    Ten,
    Twenty,
    Forty,
}
impl Bet {
    pub const ALL: [Self; 6] = [
        Self::One,
        Self::Two,
        Self::Five,
        Self::Ten,
        Self::Twenty,
        Self::Forty,
    ];
    pub fn number(self) -> u32 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Five => 5,
            Self::Ten => 10,
            Self::Twenty => 20,
            Self::Forty => 40,
        }
    }
    pub fn label(self) -> String {
        self.number().to_string()
    }
    pub fn limit(self) -> i64 {
        match self {
            Self::One | Self::Two => 500000,
            Self::Five => 300000,
            Self::Ten => 200000,
            Self::Twenty => 100000,
            Self::Forty => 50000,
        }
    }
    pub fn segments(self) -> u8 {
        match self {
            Self::One => 23,
            Self::Two => 15,
            Self::Five => 7,
            Self::Ten => 4,
            Self::Twenty => 2,
            Self::Forty => 1,
        }
    }
    pub fn from_number(n: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.number() == n)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum Sector {
    Number(Bet),
    Multiplier(u8),
}
impl Sector {
    pub fn label(self) -> String {
        match self {
            Self::Number(b) => b.label(),
            Self::Multiplier(m) => format!("{m}X"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    pub spins: Vec<Sector>,
}
impl Round {
    pub fn validate(&self) -> Result<(), String> {
        if self.spins.is_empty() || !matches!(self.spins.last(), Some(Sector::Number(_))) {
            return Err("Round requires final numbered settlement".into());
        }
        if self.spins[..self.spins.len() - 1]
            .iter()
            .any(|s| !matches!(s, Sector::Multiplier(2 | 7)))
        {
            return Err("Only2X/7X may precede final number".into());
        }
        Ok(())
    }
    pub fn winner(&self) -> Option<Bet> {
        match self.spins.last() {
            Some(Sector::Number(b)) => Some(*b),
            _ => None,
        }
    }
    pub fn multiplier(&self) -> u64 {
        self.spins.iter().fold(1_u64, |m, s| match s {
            Sector::Multiplier(n) => m.saturating_mul(u64::from(*n)),
            _ => m,
        })
    }
    /// Provisional: cap profit odds at20,000, profit atUSD500k, return winning stake.
    /// Exact cap basis needs an ordinary or server-calculation witness.
    pub fn gross(&self, bet: Bet, stake: i64) -> i64 {
        if self.winner() != Some(bet) {
            return 0;
        }
        let odds = u64::from(bet.number())
            .saturating_mul(self.multiplier())
            .min(20000);
        stake.saturating_mul(odds as i64).min(50000000) + stake
    }
}
#[derive(Clone, Debug)]
pub struct ResultRow {
    pub bet: Bet,
    pub stake: i64,
    pub gross: i64,
    pub net: i64,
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
    pub locked: bool,
    previous: BTreeMap<Bet, i64>,
    undo: Vec<Book>,
    rng: StdRng,
}
impl Table {
    pub fn new(seed: u64) -> Self {
        Self {
            balance: 100000,
            stakes: BTreeMap::new(),
            history: vec![],
            results: vec![],
            locked: false,
            previous: BTreeMap::new(),
            undo: vec![],
            rng: StdRng::seed_from_u64(seed),
        }
    }
    pub fn active(&self) -> i64 {
        self.stakes.values().sum()
    }
    pub fn eligibility(&self, bet: Bet, amount: i64) -> Result<(), String> {
        if self.locked {
            return Err("Committed wagers retained; betting locked".into());
        }
        if amount < STAKE_QUANTUM || amount % STAKE_QUANTUM != 0 {
            return Err("Local provisional minimum/step0.10".into());
        }
        if amount > self.balance {
            return Err("Insufficient balance".into());
        }
        if self.stakes.get(&bet).copied().unwrap_or(0) + amount > bet.limit() {
            return Err("Target limit reached".into());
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
    /// Projects the complete six-target addition atomically, using native clamps.
    ///
    /// # Errors
    /// Refuses locked, full, invalid or unaffordable books as [`Self::all`] does.
    pub fn preview_all(&self, amount: i64) -> Result<BTreeMap<Bet, i64>, String> {
        let mut additions = vec![];
        for bet in Bet::ALL {
            let cost = amount.min(bet.limit() - self.stakes.get(&bet).copied().unwrap_or(0));
            if cost > 0 {
                self.eligibility(bet, cost)?;
                additions.push((bet, cost));
            }
        }
        let cost = additions.iter().map(|(_, c)| c).sum::<i64>();
        if cost == 0 || cost > self.balance {
            return Err("Bet on all requires affordable available targets".into());
        }
        let mut book = self.stakes.clone();
        for (b, c) in additions {
            *book.entry(b).or_default() += c;
        }
        Ok(book)
    }
    pub fn all(&mut self, amount: i64) -> Result<(), String> {
        let book = self.preview_all(amount)?;
        let cost = book.values().sum::<i64>() - self.active();
        self.remember();
        self.balance -= cost;
        self.stakes = book;
        Ok(())
    }
    pub fn undo(&mut self) -> Result<(), String> {
        if self.locked {
            return Err("Committed wagers cannot be removed".into());
        }
        let b = self.undo.pop().ok_or("No edit to undo")?;
        self.balance = b.balance;
        self.stakes = b.stakes;
        Ok(())
    }
    pub fn clear(&mut self) -> Result<(), String> {
        if self.locked {
            return Err("Committed wagers cannot be cleared".into());
        }
        if !self.stakes.is_empty() {
            self.remember();
            self.balance += self.active();
            self.stakes.clear();
        }
        Ok(())
    }
    pub fn double(&mut self) -> Result<(), String> {
        if self.locked || self.stakes.is_empty() {
            return Err("Double requires unlocked wagers".into());
        }
        let changed = self
            .stakes
            .iter()
            .map(|(b, s)| (*b, (*s * 2).min(b.limit())))
            .collect::<BTreeMap<_, _>>();
        let cost = changed.values().sum::<i64>() - self.active();
        if cost > self.balance {
            return Err("Insufficient balance to double all wagers".into());
        }
        self.remember();
        self.balance -= cost;
        self.stakes = changed;
        Ok(())
    }
    pub fn rebet(&mut self) -> Result<(), String> {
        if self.locked || !self.stakes.is_empty() {
            return Err("Rebet requires empty unlocked book".into());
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
    pub fn commit(&mut self) -> Result<(), String> {
        if self.locked || self.stakes.is_empty() {
            return Err("Spin requires fresh wagers".into());
        }
        self.locked = true;
        self.undo.clear();
        Ok(())
    }
    /// The gross the book returns on `round`, the sum `settle` credits.
    pub fn gross(&self, round: &Round) -> i64 {
        self.stakes
            .iter()
            .map(|(bet, stake)| round.gross(*bet, *stake))
            .sum()
    }
    pub fn settle(&mut self, round: Round) -> Result<(), String> {
        round.validate()?;
        if !self.locked || self.stakes.is_empty() {
            return Err("No committed book to settle".into());
        }
        self.previous = self.stakes.clone();
        self.results.clear();
        for (bet, stake) in std::mem::take(&mut self.stakes) {
            let gross = round.gross(bet, stake);
            self.balance += gross;
            self.results.push(ResultRow {
                bet,
                stake,
                gross,
                net: gross - stake,
            });
        }
        self.history.push(round);
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        self.locked = false;
        Ok(())
    }
    /// Published sector counts, uniform local segment model; not the server RNG code.
    pub fn demonstration_round(&mut self) -> Round {
        let mut spins = vec![];
        loop {
            let index = self.rng.random_range(0..54);
            let mut cursor = 0;
            let mut sector = Sector::Multiplier(if index == 52 { 2 } else { 7 });
            for bet in Bet::ALL {
                cursor += bet.segments();
                if index < cursor {
                    sector = Sector::Number(bet);
                    break;
                }
            }
            spins.push(sector);
            if matches!(sector, Sector::Number(_)) {
                return Round { spins };
            }
        }
    }
}
