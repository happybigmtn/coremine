use crate::{
    baccarat::rules::{deal, Card, Hand, Winner},
    economy::quote::types::GameId,
};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Named, versioned selector distribution. Integer weights are sampled exactly; the
/// exact economics live in `research/economics/models/boosted_baccarat.py`.
pub struct BoostModel {
    pub id: &'static str,
    /// `(selected card count, weight)`.
    pub count_weights: &'static [(usize, u32)],
    /// `(multiplier, weight)` applied independently to each selected card.
    pub multiplier_weights: &'static [(u16, u32)],
}
impl BoostModel {
    fn draw<T: Copy>(weights: &[(T, u32)], rng: &mut StdRng) -> T {
        let total: u32 = weights.iter().map(|(_, w)| w).sum();
        let mut ticket = rng.random_range(0..total);
        for &(value, weight) in weights {
            if ticket < weight {
                return value;
            }
            ticket -= weight;
        }
        unreachable!("ticket is below the weight total")
    }
    pub fn supports_count(&self, count: usize) -> bool {
        self.count_weights.iter().any(|&(c, w)| c == count && w > 0)
    }
    pub fn supports_multiplier(&self, multiplier: u16) -> bool {
        self.multiplier_weights
            .iter()
            .any(|&(m, w)| m == multiplier && w > 0)
    }
}
pub struct Rules {
    pub game_id: &'static str,
    /// The economy's name for this table.
    pub game: GameId,
    pub title: &'static str,
    pub selection_name: &'static str,
    pub model: &'static BoostModel,
    pub chips: &'static [i64],
    pub limits: [i64; 3],
    pub ratios: [&'static str; 3],
    pub fee_divisor: i64,
    pub banker_principal_percent: i64,
    pub tie_profit: i64,
    pub pair_profit: i64,
    pub profit_cap: i64,
}
impl Rules {
    pub fn fee(&self, stake: i64) -> i64 {
        stake / self.fee_divisor
    }
    pub fn max(&self, bet: Bet) -> i64 {
        self.limits[match bet {
            Bet::Player | Bet::Banker => 0,
            Bet::Tie => 1,
            _ => 2,
        }]
    }
    /// Whether `settle_book` settles `stake` on `bet`: whole CHIP, at least 1 CHIP and at
    /// most the target's maximum.
    #[must_use]
    pub fn stake_allowed(&self, bet: Bet, stake: i64) -> bool {
        stake >= 100 && stake <= self.max(bet) && stake % 100 == 0
    }
    pub fn ratio(&self, bet: Bet) -> &'static str {
        self.ratios[match bet {
            Bet::Player | Bet::Banker => 0,
            Bet::Tie => 1,
            _ => 2,
        }]
    }
    pub fn validate_round(&self, round: &Round) -> Result<(), String> {
        round.validate()?;
        if !self.model.supports_count(round.lightning.len())
            || round
                .lightning
                .iter()
                .any(|c| !self.model.supports_multiplier(c.multiplier))
        {
            return Err(format!(
                "Invalid {} selection for {}",
                self.selection_name, self.title
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bet {
    Player,
    Banker,
    Tie,
    PlayerPair,
    BankerPair,
}
impl Bet {
    pub const ALL: [Self; 5] = [
        Self::Player,
        Self::Banker,
        Self::Tie,
        Self::PlayerPair,
        Self::BankerPair,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Player => "Player",
            Self::Banker => "Banker",
            Self::Tie => "Tie",
            Self::PlayerPair => "Player Pair",
            Self::BankerPair => "Banker Pair",
        }
    }
    pub fn mnemonic(self) -> &'static str {
        match self {
            Self::Player => "p",
            Self::Banker => "b",
            Self::Tie => "t",
            Self::PlayerPair => "pp",
            Self::BankerPair => "bp",
        }
    }
    pub fn pair(self) -> bool {
        matches!(self, Self::PlayerPair | Self::BankerPair)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightningCard {
    pub card: Card,
    pub multiplier: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    pub hand: Hand,
    pub lightning: Vec<LightningCard>,
}
impl Round {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=5).contains(&self.lightning.len()) {
            return Err("Lightning card count must be 1–5".into());
        }
        let valid_card = |c: &Card| (1..=13).contains(&c.rank) && c.suit < 4;
        if self
            .lightning
            .iter()
            .any(|c| !valid_card(&c.card) || c.multiplier == 0)
        {
            return Err("Invalid Lightning card or multiplier".into());
        }
        for (i, c) in self.lightning.iter().enumerate() {
            if self.lightning[..i].iter().any(|other| other.card == c.card) {
                return Err("Repeated identity in virtual Lightning selection".into());
            }
        }
        if !(2..=3).contains(&self.hand.player.len())
            || !(2..=3).contains(&self.hand.banker.len())
            || self
                .hand
                .player
                .iter()
                .chain(&self.hand.banker)
                .any(|c| !valid_card(c))
        {
            return Err("Invalid dealt hand".into());
        }
        let mut cards = vec![
            self.hand.player[0],
            self.hand.banker[0],
            self.hand.player[1],
            self.hand.banker[1],
        ];
        if let Some(c) = self.hand.player.get(2) {
            cards.push(*c)
        }
        if let Some(c) = self.hand.banker.get(2) {
            cards.push(*c)
        }
        let mut it = cards.into_iter();
        if deal(&mut it)? != self.hand || it.next().is_some() {
            return Err("Hand disagrees with independently observed third-card rules".into());
        }
        Ok(())
    }
    pub fn multiplier(&self, bet: Bet) -> i64 {
        let cards: Vec<_> = match bet {
            Bet::Player => self.hand.player.iter().collect(),
            Bet::Banker => self.hand.banker.iter().collect(),
            Bet::Tie => self.hand.player.iter().chain(&self.hand.banker).collect(),
            Bet::PlayerPair => self.hand.player.iter().take(2).collect(),
            Bet::BankerPair => self.hand.banker.iter().take(2).collect(),
        };
        cards
            .into_iter()
            .map(|c| {
                self.lightning
                    .iter()
                    .find(|l| l.card == *c)
                    .map_or(1, |l| i64::from(l.multiplier))
            })
            .product()
    }
}
/// Pro-rata round cap: each winning profit receives `floor(profit * cap / total)`; leftover
/// cents go one each to the largest remainders, ties to the earlier target in `Bet` order.
fn allocate_cap(profits: &[i64], cap: i64) -> Vec<i64> {
    let total: i128 = profits.iter().map(|&p| i128::from(p)).sum();
    if total <= i128::from(cap) {
        return profits.to_vec();
    }
    let scaled: Vec<i128> = profits
        .iter()
        .map(|&p| i128::from(p) * i128::from(cap))
        .collect();
    let mut shares: Vec<i64> = scaled
        .iter()
        .map(|s| i64::try_from(s / total).expect("share never exceeds its profit"))
        .collect();
    let mut order: Vec<usize> = (0..profits.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(scaled[i] % total), i));
    let leftover = cap - shares.iter().sum::<i64>();
    for &i in order
        .iter()
        .take(usize::try_from(leftover).expect("leftover below count"))
    {
        shares[i] += 1;
    }
    shares
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settlement {
    pub bet: Bet,
    pub stake: i64,
    pub fee: i64,
    pub multiplier: i64,
    pub gross: i64,
    pub net: i64,
    pub push: bool,
}
/// Variant policy remains supplied by the independently captured game pack.
pub fn settle_book(
    book: &BTreeMap<Bet, i64>,
    round: &Round,
    rules: &Rules,
) -> Result<Vec<Settlement>, String> {
    rules.validate_round(round)?;
    if book
        .iter()
        .any(|(&bet, &stake)| !rules.stake_allowed(bet, stake))
    {
        return Err("Unsupported stake quantum or limit".into());
    }
    Ok(pay(book, round, rules))
}
/// The settlement of a book whose stakes pass [`Rules::stake_allowed`] on a round that passes
/// [`Rules::validate_round`]; the economy adapter validates the book before it is accepted
/// and the round comes from [`Table::next_round`], so the gross it pays cannot fail.
#[must_use]
pub fn pay(book: &BTreeMap<Bet, i64>, round: &Round, rules: &Rules) -> Vec<Settlement> {
    let mut result = Vec::new();
    let mut profits = Vec::new();
    for (&bet, &stake) in book {
        let push = round.hand.winner == Winner::Tie && matches!(bet, Bet::Player | Bet::Banker);
        let win = match bet {
            Bet::Player => round.hand.winner == Winner::Player,
            Bet::Banker => round.hand.winner == Winner::Banker,
            Bet::Tie => round.hand.winner == Winner::Tie,
            Bet::PlayerPair => round.hand.player[0].rank == round.hand.player[1].rank,
            Bet::BankerPair => round.hand.banker[0].rank == round.hand.banker[1].rank,
        };
        let multiplier = round.multiplier(bet);
        let profit = if win {
            stake
                * multiplier
                * match bet {
                    Bet::Tie => rules.tie_profit,
                    Bet::PlayerPair | Bet::BankerPair => rules.pair_profit,
                    _ => 1,
                }
        } else {
            0
        };
        profits.push(profit);
        let returned = if push {
            stake
        } else if win && bet == Bet::Banker {
            stake * rules.banker_principal_percent / 100
        } else if win {
            stake
        } else {
            0
        };
        result.push(Settlement {
            bet,
            stake,
            fee: rules.fee(stake),
            multiplier,
            gross: returned,
            net: 0,
            push,
        });
    }
    for (s, profit) in result
        .iter_mut()
        .zip(allocate_cap(&profits, rules.profit_cap))
    {
        s.gross += profit;
        s.net = s.gross - s.stake - s.fee;
    }
    result
}
#[derive(Clone)]
struct Snapshot {
    balance: i64,
    book: BTreeMap<Bet, i64>,
}
pub mod continuation;

#[derive(Clone)]
pub struct Table {
    pub rules: &'static Rules,
    pub balance: i64,
    pub book: BTreeMap<Bet, i64>,
    pub last_book: BTreeMap<Bet, i64>,
    pub history: Vec<Round>,
    pub settlements: Vec<Settlement>,
    pub completed: Option<crate::results::CompletedMeta>,
    pub rounds: u64,
    pub cards_dealt: usize,
    shoe: Vec<Card>,
    /// The face-down burn of the current shoe: never seen, so still in the public unseen
    /// composition the quotes condition on.
    burned: Vec<Card>,
    rng: StdRng,
    origin_seed: u64,
    undo: Vec<Snapshot>,
}
impl Table {
    pub fn new(seed: u64, rules: &'static Rules) -> Self {
        let mut table = Self {
            rules,
            balance: 100_000,
            book: BTreeMap::new(),
            last_book: BTreeMap::new(),
            history: vec![],
            settlements: vec![],
            completed: None,
            rounds: 0,
            cards_dealt: 0,
            shoe: vec![],
            burned: vec![],
            rng: StdRng::seed_from_u64(seed),
            origin_seed: seed,
            undo: vec![],
        };
        table.shuffle();
        table
    }
    fn shuffle(&mut self) {
        self.shoe = (0..8)
            .flat_map(|_| (0..4).flat_map(|suit| (1..=13).map(move |rank| Card { rank, suit })))
            .collect();
        self.shoe.shuffle(&mut self.rng);
        let first = self.shoe.pop().expect("Eight-deck shoe");
        let burn = usize::from(first.rank.min(10));
        self.burned = self.shoe.split_off(self.shoe.len() - burn);
        self.cards_dealt = burn + 1;
    }
    /// A new shoe when fewer than six cards remain. The adapter runs it before the quote, so
    /// the quoted shoe is the shoe the coup is dealt from (D72).
    pub fn reshuffle_if_short(&mut self) {
        if self.shoe.len() < 6 {
            self.shuffle();
        }
    }
    /// The public unseen composition: every card not yet seen, the face-down burn included
    /// (ECONOMY §3.1).
    pub fn unseen_cards(&self) -> impl Iterator<Item = Card> + '_ {
        self.shoe.iter().chain(&self.burned).copied()
    }
    pub fn principal(&self) -> i64 {
        self.book.values().sum()
    }
    pub fn fees(&self) -> i64 {
        self.book.values().map(|s| self.rules.fee(*s)).sum()
    }
    pub fn active(&self) -> i64 {
        self.principal() + self.fees()
    }
    fn snapshot(&mut self) {
        if self.undo.len() == 128 {
            self.undo.remove(0);
        }
        self.undo.push(Snapshot {
            balance: self.balance,
            book: self.book.clone(),
        });
    }
    pub fn eligibility(&self, bet: Bet, amount: i64) -> Result<(), String> {
        let stake = self.book.get(&bet).copied().unwrap_or(0) + amount;
        if amount <= 0 || amount % 100 != 0 || stake < 100 || stake > self.rules.max(bet) {
            return Err(format!(
                "{} limits $1–{}; whole-dollar chips",
                bet.name(),
                self.rules.max(bet) / 100
            ));
        }
        if amount + self.rules.fee(amount) > self.balance {
            return Err("Balance must cover chip plus 20% fee".into());
        }
        let main: i64 = [Bet::Player, Bet::Banker, Bet::Tie]
            .iter()
            .map(|b| self.book.get(b).copied().unwrap_or(0))
            .sum();
        if self.cards_dealt >= 312 && bet.pair() && stake > main / 5 {
            return Err("After 312 cards Pair stake cannot exceed 20% of main book".into());
        }
        Ok(())
    }
    /// Projects native placement without reserving funds or recording an undo edit.
    ///
    /// # Errors
    /// Returns the same native placement refusal as [`Self::place`].
    pub fn preview_place(&self, bet: Bet, amount: i64) -> Result<BTreeMap<Bet, i64>, String> {
        self.eligibility(bet, amount)?;
        let mut book = self.book.clone();
        *book.entry(bet).or_default() += amount;
        Ok(book)
    }
    pub fn place(&mut self, bet: Bet, amount: i64) -> Result<(), String> {
        let book = self.preview_place(bet, amount)?;
        let amount =
            book.get(&bet).copied().unwrap_or(0) - self.book.get(&bet).copied().unwrap_or(0);
        self.snapshot();
        self.balance -= amount + self.rules.fee(amount);
        self.book = book;
        Ok(())
    }
    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.balance = s.balance;
            self.book = s.book;
        }
    }
    pub fn clear(&mut self) {
        if !self.book.is_empty() {
            self.snapshot();
            self.balance += self.active();
            self.book.clear();
        }
    }
    pub fn remove(&mut self, bet: Bet, amount: i64) -> Result<(), String> {
        let current = self.book.get(&bet).copied().unwrap_or(0);
        let remove = current.min(amount);
        if remove <= 0 {
            return Ok(());
        }
        let mut next = self.book.clone();
        if current == remove {
            next.remove(&bet);
        } else {
            next.insert(bet, current - remove);
        }
        let main: i64 = [Bet::Player, Bet::Banker, Bet::Tie]
            .iter()
            .map(|b| next.get(b).copied().unwrap_or(0))
            .sum();
        if self.cards_dealt >= 312 && next.iter().any(|(b, s)| b.pair() && *s > main / 5) {
            return Err("Remove dependent Pair wagers before the main wager".into());
        }
        self.snapshot();
        self.book = next;
        self.balance += remove + self.rules.fee(remove);
        Ok(())
    }
    fn add_book(&mut self, book: BTreeMap<Bet, i64>) -> Result<(), String> {
        if book.is_empty() {
            return Err("No previous wagers to repeat".into());
        }
        let mut candidate = self.book.clone();
        let amount: i64 = book.values().map(|s| s + self.rules.fee(*s)).sum();
        if amount > self.balance {
            return Err("Balance must cover complete book plus fees".into());
        }
        for (b, s) in book {
            *candidate.entry(b).or_default() += s;
        }
        let main: i64 = [Bet::Player, Bet::Banker, Bet::Tie]
            .iter()
            .map(|b| candidate.get(b).copied().unwrap_or(0))
            .sum();
        if candidate.iter().any(|(b, s)| {
            *s > self.rules.max(*b) || (self.cards_dealt >= 312 && b.pair() && *s > main / 5)
        }) {
            return Err("Complete book exceeds current limits".into());
        }
        self.snapshot();
        self.balance -= amount;
        self.book = candidate;
        Ok(())
    }
    pub fn double(&mut self) -> Result<(), String> {
        self.add_book(self.book.clone())
    }
    pub fn repeat(&mut self) -> Result<(), String> {
        self.add_book(self.last_book.clone())
    }
    pub fn next_round(&mut self) -> Round {
        // A new local shoe at exhaustion is a declared adaptation. The captured
        // interactive shuffle/cut journey remains open in the pack ledger.
        self.reshuffle_if_short();
        let before = self.shoe.len();
        let hand = deal(&mut std::iter::from_fn(|| self.shoe.pop())).expect("Six available cards");
        self.cards_dealt += before - self.shoe.len();
        let mut virtual_deck: Vec<_> = (0..4)
            .flat_map(|suit| (1..=13).map(move |rank| Card { rank, suit }))
            .collect();
        virtual_deck.shuffle(&mut self.rng);
        let model = self.rules.model;
        let count = BoostModel::draw(model.count_weights, &mut self.rng);
        let lightning = virtual_deck
            .into_iter()
            .take(count)
            .map(|card| LightningCard {
                card,
                multiplier: BoostModel::draw(model.multiplier_weights, &mut self.rng),
            })
            .collect();
        Round { hand, lightning }
    }
    pub fn settle(&mut self, round: Round) -> Result<(), String> {
        let settlements = settle_book(&self.book, &round, self.rules)?;
        self.balance += settlements.iter().map(|s| s.gross).sum::<i64>();
        self.settlements = settlements;
        self.last_book = std::mem::take(&mut self.book);
        self.undo.clear();
        self.history.push(round);
        self.rounds += 1;
        self.completed = Some(crate::results::CompletedMeta::next(
            self.completed,
            self.rounds,
            self.balance,
        ));
        Ok(())
    }
}
