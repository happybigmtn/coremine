//! Eight-deck, five-hand reference. Unwitnessed branches remain ledger assumptions.
pub mod continuation;

use crate::economy::quote::shoe::ShoeState;
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub type Money = i64;
/// Six denominations visible in the captured fresh $1,000 configuration.
pub const CHIPS: [Money; 6] = [50, 100, 200, 500, 2500, 10000];
pub const SEATS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub rank: u8,
    pub suit: u8,
}
impl Card {
    pub fn parse(text: &str) -> Result<Self, String> {
        if !text.is_ascii() {
            return Err("Invalid card encoding".into());
        }
        let (rank, suit) = text.split_at(text.len().checked_sub(1).ok_or("Empty card")?);
        let rank = match rank {
            "A" => 1,
            "J" => 11,
            "Q" => 12,
            "K" => 13,
            "T" => 10,
            _ => rank.parse().map_err(|_| "Invalid rank")?,
        };
        let suit = match suit {
            "C" => 0,
            "D" => 1,
            "H" => 2,
            "S" => 3,
            _ => return Err("Invalid suit".into()),
        };
        if !(1..=13).contains(&rank) {
            return Err("Invalid rank".into());
        }
        Ok(Self { rank, suit })
    }
    pub fn label(self) -> String {
        let rank = match self.rank {
            1 => "A".into(),
            11 => "J".into(),
            12 => "Q".into(),
            13 => "K".into(),
            n => n.to_string(),
        };
        format!("{}{}", rank, ["♣", "♦", "♥", "♠"][self.suit as usize])
    }
    pub fn red(self) -> bool {
        self.suit == 1 || self.suit == 2
    }
}
pub fn score(cards: &[Card]) -> (u8, bool) {
    let mut total = cards
        .iter()
        .fold(0u8, |sum, c| sum.saturating_add(c.rank.min(10)));
    let soft = cards.iter().any(|c| c.rank == 1) && total <= 11;
    if soft {
        total += 10;
    }
    (total, soft)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bet {
    Main,
    PerfectPairs,
    TwentyOneThree,
}
impl Bet {
    pub const ALL: [Self; 3] = [Self::Main, Self::PerfectPairs, Self::TwentyOneThree];
    pub fn name(self) -> &'static str {
        match self {
            Self::Main => "Blackjack",
            Self::PerfectPairs => "Perfect Pairs",
            Self::TwentyOneThree => "21+3",
        }
    }
    pub fn mnemonic(self) -> &'static str {
        match self {
            Self::Main => "m",
            Self::PerfectPairs => "p",
            Self::TwentyOneThree => "t",
        }
    }
    pub fn index(self) -> usize {
        match self {
            Self::Main => 0,
            Self::PerfectPairs => 1,
            Self::TwentyOneThree => 2,
        }
    }
    pub fn maximum(self) -> Money {
        if self == Self::Main {
            500_000
        } else {
            50_000
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    Hit,
    Stand,
    Double,
    Split,
    Insure,
    DeclineInsurance,
    CashOut,
}
impl Decision {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hit => "Hit",
            Self::Stand => "Stand",
            Self::Double => "Double",
            Self::Split => "Split",
            Self::Insure => "Insurance",
            Self::DeclineInsurance => "No insurance",
            Self::CashOut => "Cash Out",
        }
    }
    pub fn mnemonic(self) -> &'static str {
        match self {
            Self::Hit => "h",
            Self::Stand => "s",
            Self::Double => "d",
            Self::Split => "p",
            Self::Insure => "y",
            Self::DeclineInsurance => "n",
            Self::CashOut => "c",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Betting,
    Opening,
    Insurance,
    Player,
    Dealer,
    Settled,
}
#[derive(Clone, Debug)]
pub struct Hand {
    pub cards: Vec<Card>,
    pub stake: Money,
    pub stood: bool,
    pub from_split: bool,
    /// Accepted return closes live exposure; principal remains for display.
    pub cash_out_gross: Option<Money>,
}

/// A supplied public offer, never a calculation from committed hidden cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashOutOffer {
    pub round: usize,
    pub seat: usize,
    pub hand: usize,
    pub stake_cents: Money,
    pub public_player_cards: Vec<Card>,
    pub dealer_upcard: Card,
    pub gross_cents: Money,
}
#[derive(Clone, Debug, Default)]
pub struct Seat {
    pub stakes: [Money; 3],
    pub hands: Vec<Hand>,
    pub insurance: Money,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settlement {
    pub seat: usize,
    pub hand: Option<usize>,
    pub label: String,
    pub stake: Money,
    pub gross: Money,
    pub net: Money,
}
#[derive(Clone, Debug)]
struct Book {
    balance: Money,
    seats: [Seat; SEATS],
}
pub struct Table {
    pub balance: Money,
    pub seats: [Seat; SEATS],
    pub dealer: Vec<Card>,
    pub phase: Phase,
    pub turn: Option<(usize, usize)>,
    pub round: usize,
    pub settlements: Vec<Settlement>,
    pub last_net: Money,
    pub last_gross: Money,
    pub history: Vec<(u8, Money)>,
    shoe: VecDeque<Card>,
    rng: StdRng,
    origin_seed: u64,
    undo: Vec<Book>,
    previous: [[Money; 3]; SEATS],
    replay_only: bool,
    cash_out_offer: Option<CashOutOffer>,
    /// Hands one seat may hold after splits; classic Blackjack allows four.
    pub max_hands: usize,
    /// Whether a hand created by a split may double.
    pub double_after_split: bool,
    /// Whether every round is dealt from a freshly shuffled shoe (Lightning Blackjack v2,
    /// ECONOMY §14); classic Blackjack deals its shoe to exhaustion.
    pub reshuffle_every_round: bool,
}
impl Table {
    pub fn new(seed: u64) -> Self {
        let mut table = Self {
            balance: 100_000,
            seats: std::array::from_fn(|_| Seat::default()),
            dealer: vec![],
            phase: Phase::Betting,
            turn: None,
            round: 0,
            settlements: vec![],
            last_net: 0,
            last_gross: 0,
            history: vec![],
            shoe: VecDeque::new(),
            rng: StdRng::seed_from_u64(seed),
            origin_seed: seed,
            undo: vec![],
            previous: [[0; 3]; SEATS],
            replay_only: false,
            cash_out_offer: None,
            max_hands: 4,
            double_after_split: true,
            reshuffle_every_round: false,
        };
        table.shuffle();
        table
    }
    fn shuffle(&mut self) {
        let mut cards = Vec::with_capacity(416);
        for _ in 0..8 {
            for rank in 1..=13 {
                for suit in 0..4 {
                    cards.push(Card { rank, suit });
                }
            }
        }
        cards.shuffle(&mut self.rng);
        self.shoe = cards.into();
    }
    pub fn replay_cards(&mut self, cards: Vec<Card>) -> Result<(), String> {
        if cards
            .iter()
            .any(|c| !(1..=13).contains(&c.rank) || c.suit > 3)
        {
            return Err("Invalid recorded card".into());
        }
        self.shoe = cards.into();
        self.replay_only = true;
        Ok(())
    }
    /// Whether cards come from a recorded sequence rather than the shuffled shoe.
    pub fn replays_recorded_cards(&self) -> bool {
        self.replay_only
    }
    fn draw(&mut self) -> Result<Card, String> {
        if self.shoe.is_empty() && !self.replay_only {
            self.shuffle();
        }
        self.shoe
            .pop_front()
            .ok_or_else(|| "Recorded cards exhausted; no random fallback".into())
    }
    pub fn active(&self) -> Money {
        self.seats
            .iter()
            .map(|s| {
                if s.hands.is_empty() {
                    s.stakes.iter().sum::<Money>()
                } else {
                    s.hands
                        .iter()
                        .filter(|h| h.cash_out_gross.is_none())
                        .map(|h| h.stake)
                        .sum::<Money>()
                        + s.stakes[1]
                        + s.stakes[2]
                        + s.insurance
                }
            })
            .sum()
    }
    pub fn betting(&self) -> bool {
        matches!(self.phase, Phase::Betting | Phase::Settled)
    }
    pub fn can_place(&self, seat: usize, bet: Bet, amount: Money) -> Result<(), String> {
        if !self.betting() {
            return Err("Round committed; betting locked".into());
        }
        let s = self.seats.get(seat).ok_or("Unknown hand")?;
        if amount < 50 {
            return Err("Minimum chip is $0.50".into());
        }
        if s.stakes[bet.index()] + amount > bet.maximum() {
            return Err("Wager maximum exceeded".into());
        }
        if amount > self.balance {
            return Err("Insufficient demo funds".into());
        }
        if bet != Bet::Main && s.stakes[0] == 0 {
            return Err("Place the hand's main wager before a side bet".into());
        }
        Ok(())
    }
    fn snapshot(&mut self) {
        if self.undo.len() == 128 {
            self.undo.remove(0);
        }
        self.undo.push(Book {
            balance: self.balance,
            seats: self.seats.clone(),
        });
    }
    pub fn place(&mut self, seat: usize, bet: Bet, amount: Money) -> Result<(), String> {
        self.can_place(seat, bet, amount)?;
        self.snapshot();
        if self.phase == Phase::Settled {
            for seat in &mut self.seats {
                seat.hands.clear();
            }
            self.phase = Phase::Betting;
        }
        self.balance -= amount;
        self.seats[seat].stakes[bet.index()] += amount;
        Ok(())
    }
    pub fn undo(&mut self) -> Result<(), String> {
        if !self.betting() {
            return Err("Round committed".into());
        }
        if let Some(book) = self.undo.pop() {
            self.balance = book.balance;
            self.seats = book.seats;
        }
        Ok(())
    }
    pub fn clear(&mut self) -> Result<(), String> {
        if !self.betting() {
            return Err("Round committed".into());
        }
        self.snapshot();
        self.balance += self.active();
        self.seats = std::array::from_fn(|_| Seat::default());
        Ok(())
    }
    pub fn repeat(&mut self) -> Result<(), String> {
        if !self.betting() || self.active() != 0 {
            return Err("Repeat requires an empty betting book".into());
        }
        let total: Money = self.previous.iter().flatten().sum();
        if total == 0 || total > self.balance {
            return Err("Previous book absent or insufficient funds".into());
        }
        self.snapshot();
        self.balance -= total;
        for (seat, stakes) in self.seats.iter_mut().zip(self.previous) {
            seat.stakes = stakes;
            seat.hands.clear();
        }
        self.phase = Phase::Betting;
        Ok(())
    }
    /// Whether the book on the table can be dealt now.
    ///
    /// # Errors
    ///
    /// Betting is closed, no hand has a Main, or a recorded sequence lacks the opening cards.
    pub fn can_deal(&self) -> Result<(), String> {
        if !self.betting() || self.seats.iter().all(|s| s.stakes[0] == 0) {
            return Err("Place a main wager before dealing".into());
        }
        let count = self.seats.iter().filter(|s| s.stakes[0] > 0).count();
        if self.replay_only && self.shoe.len() < count * 2 + 2 {
            return Err("Recorded opening cards exhausted".into());
        }
        Ok(())
    }
    /// Locks the book and deals two cards to every hand with a Main and two to the dealer.
    ///
    /// # Errors
    ///
    /// As [`Table::can_deal`], or a recorded card sequence runs out.
    pub fn deal(&mut self) -> Result<(), String> {
        self.can_deal()?;
        if self.reshuffle_every_round && !self.replay_only {
            self.shuffle();
        }
        self.previous = std::array::from_fn(|i| self.seats[i].stakes);
        self.cash_out_offer = None;
        self.settlements.clear();
        self.last_net = 0;
        self.last_gross = 0;
        self.undo.clear();
        self.dealer.clear();
        for i in 0..SEATS {
            self.seats[i].hands.clear();
            self.seats[i].insurance = 0;
            if self.seats[i].stakes[0] > 0 {
                let card = self.draw()?;
                self.seats[i].hands.push(Hand {
                    cards: vec![card],
                    stake: self.seats[i].stakes[0],
                    stood: false,
                    from_split: false,
                    cash_out_gross: None,
                });
            }
        }
        let up = self.draw()?;
        self.dealer.push(up);
        for i in 0..SEATS {
            if !self.seats[i].hands.is_empty() {
                let c = self.draw()?;
                self.seats[i].hands[0].cards.push(c);
            }
        }
        let hole = self.draw()?;
        self.dealer.push(hole);
        self.phase = Phase::Opening;
        self.round += 1;
        self.turn = None;
        Ok(())
    }
    fn result(
        &mut self,
        seat: usize,
        hand: Option<usize>,
        label: String,
        stake: Money,
        gross: Money,
    ) {
        self.balance += gross;
        self.last_gross += gross;
        self.last_net += gross - stake;
        self.settlements.push(Settlement {
            seat,
            hand,
            label,
            stake,
            gross,
            net: gross - stake,
        });
    }
    pub fn reveal_opening(&mut self) -> Result<(), String> {
        if self.phase != Phase::Opening {
            return Ok(());
        }
        for side in self.side_settlements() {
            self.result(side.seat, side.hand, side.label, side.stake, side.gross);
        }
        for seat in &mut self.seats {
            if !seat.hands.is_empty() {
                seat.stakes[Bet::PerfectPairs.index()] = 0;
                seat.stakes[Bet::TwentyOneThree.index()] = 0;
            }
        }
        if self.dealer[0].rank == 1 {
            self.phase = Phase::Insurance;
        } else {
            self.after_insurance()?;
        }
        Ok(())
    }
    fn after_insurance(&mut self) -> Result<(), String> {
        if score(&self.dealer).0 == 21 {
            self.phase = Phase::Dealer;
            return Ok(());
        }
        self.phase = Phase::Player;
        for seat in &mut self.seats {
            for hand in &mut seat.hands {
                if score(&hand.cards).0 == 21 {
                    hand.stood = true;
                }
            }
        }
        self.advance();
        Ok(())
    }
    fn advance(&mut self) {
        self.turn = self.seats.iter().enumerate().find_map(|(s, seat)| {
            seat.hands
                .iter()
                .enumerate()
                .find_map(|(h, hand)| (!hand.stood).then_some((s, h)))
        });
        if self.turn.is_none() {
            self.phase = Phase::Dealer;
        }
    }
    pub fn can_decide(&self, decision: Decision) -> Result<(), String> {
        if self.phase == Phase::Insurance {
            return match decision {
                Decision::DeclineInsurance => Ok(()),
                Decision::Insure
                    if self.balance
                        >= self.seats.iter().map(|s| s.stakes[0] / 2).sum::<Money>() =>
                {
                    Ok(())
                }
                _ => Err("Choose insurance or decline".into()),
            };
        }
        if self.phase != Phase::Player {
            return Err("No player decision is available".into());
        }
        let (s, h) = self.turn.ok_or("No focused hand")?;
        let hand = &self.seats[s].hands[h];
        match decision {
            Decision::CashOut => self
                .cash_out_offer
                .as_ref()
                .ok_or_else(|| "No supplied Cash Out offer for this hand".into())
                .and_then(|offer| self.validate_cash_out_offer(offer)),
            Decision::Hit | Decision::Stand => Ok(()),
            Decision::Double
                if hand.cards.len() == 2
                    && (self.double_after_split || !hand.from_split)
                    && hand.stake <= self.balance =>
            {
                Ok(())
            }
            Decision::Split
                if hand.cards.len() == 2
                    && hand.cards[0].rank.min(10) == hand.cards[1].rank.min(10)
                    && self.seats[s].hands.len() < self.max_hands
                    && hand.stake <= self.balance =>
            {
                Ok(())
            }
            _ => Err("Decision unavailable for this hand/funds".into()),
        }
    }
    fn validate_cash_out_offer(&self, offer: &CashOutOffer) -> Result<(), String> {
        if self.phase != Phase::Player
            || self.turn != Some((offer.seat, offer.hand))
            || self.round != offer.round
        {
            return Err("Cash Out offer does not match the active round/hand".into());
        }
        let hand = self
            .seats
            .get(offer.seat)
            .and_then(|s| s.hands.get(offer.hand))
            .ok_or("Cash Out hand absent")?;
        if hand.stood
            || hand.cash_out_gross.is_some()
            || hand.stake != offer.stake_cents
            || hand.cards != offer.public_player_cards
            || self.dealer.first() != Some(&offer.dealer_upcard)
            || offer.stake_cents <= 0
            || offer.gross_cents < 0
        {
            return Err("Cash Out offer does not match the public cards/principal".into());
        }
        for amount in [self.balance, self.last_gross] {
            amount
                .checked_add(offer.gross_cents)
                .ok_or("Cash Out accounting overflow")?;
        }
        self.last_net
            .checked_add(offer.gross_cents - offer.stake_cents)
            .ok_or("Cash Out accounting overflow")?;
        Ok(())
    }
    pub fn install_cash_out_offer(&mut self, offer: CashOutOffer) -> Result<(), String> {
        self.validate_cash_out_offer(&offer)?;
        self.cash_out_offer = Some(offer);
        Ok(())
    }
    pub fn cash_out_offer(&self) -> Option<&CashOutOffer> {
        self.cash_out_offer
            .as_ref()
            .filter(|offer| self.validate_cash_out_offer(offer).is_ok())
    }
    pub fn decide(&mut self, decision: Decision) -> Result<(), String> {
        self.can_decide(decision)?;
        if self.phase == Phase::Insurance {
            if decision == Decision::Insure {
                for seat in 0..SEATS {
                    let stake = self.seats[seat].stakes[0] / 2;
                    if stake > 0 {
                        self.balance -= stake;
                        self.seats[seat].insurance = stake;
                    }
                }
            }
            self.after_insurance()?;
            return Ok(());
        }
        let (s, h) = self.turn.ok_or("No focused hand")?;
        match decision {
            Decision::CashOut => {
                let offer = self.cash_out_offer.take().ok_or("Cash Out offer absent")?;
                self.result(
                    s,
                    Some(h),
                    "CASH OUT".into(),
                    offer.stake_cents,
                    offer.gross_cents,
                );
                self.seats[s].hands[h].cash_out_gross = Some(offer.gross_cents);
                self.seats[s].hands[h].stood = true;
            }
            Decision::Stand => self.seats[s].hands[h].stood = true,
            Decision::Hit | Decision::Double => {
                let card = self.draw()?;
                if decision == Decision::Double {
                    let stake = self.seats[s].hands[h].stake;
                    self.balance -= stake;
                    self.seats[s].hands[h].stake *= 2;
                }
                let hand = &mut self.seats[s].hands[h];
                hand.cards.push(card);
                if decision == Decision::Double || score(&hand.cards).0 >= 21 {
                    hand.stood = true;
                }
            }
            Decision::Split => {
                if self.replay_only && self.shoe.len() < 2 {
                    return Err("Recorded split cards exhausted".into());
                }
                let first = self.draw()?;
                let second = self.draw()?;
                let stake = self.seats[s].hands[h].stake;
                let card = self.seats[s].hands[h]
                    .cards
                    .pop()
                    .ok_or("Split card absent")?;
                let ace = card.rank == 1;
                self.balance -= stake;
                let hand = &mut self.seats[s].hands[h];
                hand.from_split = true;
                hand.cards.push(first);
                hand.stood = ace || score(&hand.cards).0 == 21;
                self.seats[s].hands.insert(
                    h + 1,
                    Hand {
                        cards: vec![card, second],
                        stake,
                        stood: ace || score(&[card, second]).0 == 21,
                        from_split: true,
                        cash_out_gross: None,
                    },
                );
            }
            _ => unreachable!(),
        }
        self.cash_out_offer = None;
        self.advance();
        Ok(())
    }
    pub fn dealer_draw(&mut self) -> Result<bool, String> {
        if self.phase != Phase::Dealer {
            return Err("Dealer reveal unavailable".into());
        }
        if self.dealer_must_draw() {
            let card = self.draw()?;
            self.dealer.push(card);
            Ok(true)
        } else {
            Ok(false)
        }
    }
    /// Whether the dealer's hand still takes a card: some hand can still win or push
    /// against it and it stands below 17.
    fn dealer_must_draw(&self) -> bool {
        let needs = self.seats.iter().flat_map(|s| &s.hands).any(|h| {
            score(&h.cards).0 <= 21
                && !(h.cards.len() == 2 && score(&h.cards).0 == 21 && !h.from_split)
        });
        needs && score(&self.dealer).0 < 17
    }
    /// Draws every card the dealer's hand still takes, completing it in one call.
    ///
    /// # Errors
    ///
    /// Not in the dealer phase, or a recorded card sequence is exhausted.
    pub fn complete_dealer(&mut self) -> Result<(), String> {
        while self.dealer_draw()? {}
        Ok(())
    }
    /// The Perfect Pairs and 21+3 results the opening reveal credits.
    fn side_settlements(&self) -> Vec<Settlement> {
        let mut sides = vec![];
        for (seat, model) in self.seats.iter().enumerate() {
            let Some(hand) = model.hands.first() else {
                continue;
            };
            let cards = &hand.cards;
            for bet in [Bet::PerfectPairs, Bet::TwentyOneThree] {
                let stake = model.stakes[bet.index()];
                if stake == 0 {
                    continue;
                }
                let ratio = if bet == Bet::PerfectPairs {
                    perfect_pairs(cards)
                } else {
                    twenty_one_three([cards[0], cards[1], self.dealer[0]])
                };
                let gross = if ratio > 0 { stake * (ratio + 1) } else { 0 };
                sides.push(Settlement {
                    seat,
                    hand: None,
                    label: bet.name().into(),
                    stake,
                    gross,
                    net: gross - stake,
                });
            }
        }
        sides
    }
    /// The insurance and hand results `settle` credits against the dealer's hand as it is.
    fn closing_settlements(&self) -> Vec<Settlement> {
        let dealer = score(&self.dealer).0;
        let dealer_natural = dealer == 21 && self.dealer.len() == 2;
        let mut closing = vec![];
        let mut push = |seat, hand, label: &str, stake, gross| {
            closing.push(Settlement {
                seat,
                hand,
                label: label.into(),
                stake,
                gross,
                net: gross - stake,
            });
        };
        for (seat, model) in self.seats.iter().enumerate() {
            if model.insurance > 0 {
                let gross = if dealer_natural {
                    model.insurance * 3
                } else {
                    0
                };
                push(seat, None, "Insurance", model.insurance, gross);
            }
            for (h, hand) in model.hands.iter().enumerate() {
                if hand.cash_out_gross.is_none() {
                    let (label, gross) = hand_result(hand, dealer, dealer_natural);
                    push(seat, Some(h), label, hand.stake, gross);
                }
            }
        }
        closing
    }
    /// Every result of the round once its outcome is fixed by the cards already drawn:
    /// the results credited so far plus those the reveal will credit. `None` while a player
    /// decision or a dealer card is still to come. A round fixed at the deal (no Ace up, and
    /// a dealer natural or a natural on every hand) needs no dealer card.
    #[must_use]
    pub fn projected_settlements(&self) -> Option<Vec<Settlement>> {
        let mut all = self.settlements.clone();
        match self.phase {
            Phase::Opening if self.opening_ends_round() => all.extend(self.side_settlements()),
            Phase::Dealer if !self.dealer_must_draw() => {}
            Phase::Opening
            | Phase::Betting
            | Phase::Insurance
            | Phase::Player
            | Phase::Dealer
            | Phase::Settled => return None,
        }
        all.extend(self.closing_settlements());
        Some(all)
    }
    fn opening_ends_round(&self) -> bool {
        let natural = |cards: &[Card]| cards.len() == 2 && score(cards).0 == 21;
        self.dealer.first().is_some_and(|up| up.rank != 1)
            && (natural(&self.dealer)
                || self
                    .seats
                    .iter()
                    .flat_map(|s| &s.hands)
                    .all(|h| natural(&h.cards)))
    }
    /// The unseen composition: every card still in the shoe (each dealt card is public by
    /// the time the next book is quoted).
    #[must_use]
    pub fn unseen(&self) -> ShoeState {
        let mut counts = [[0_u16; 4]; 13];
        for card in &self.shoe {
            if let Some(slot) = counts
                .get_mut(usize::from(card.rank.saturating_sub(1)))
                .and_then(|ranks| ranks.get_mut(usize::from(card.suit)))
            {
                *slot = slot.saturating_add(1);
            }
        }
        ShoeState { counts }
    }
    pub fn settle(&mut self) -> Result<(), String> {
        if self.phase != Phase::Dealer {
            return Err("Settlement is not available".into());
        }
        if self.dealer_must_draw() {
            return Err("Dealer drawing must complete before settlement".into());
        }
        let dealer = score(&self.dealer).0;
        for closing in self.closing_settlements() {
            self.result(
                closing.seat,
                closing.hand,
                closing.label,
                closing.stake,
                closing.gross,
            );
        }
        for seat in &mut self.seats {
            seat.stakes = [0; 3];
            seat.insurance = 0;
            for hand in &mut seat.hands {
                hand.stake = 0;
            }
        }
        self.phase = Phase::Settled;
        self.turn = None;
        self.history.push((dealer, self.last_net));
        if self.history.len() > 24 {
            self.history.remove(0);
        }
        Ok(())
    }
}
fn hand_result(hand: &Hand, dealer: u8, dealer_natural: bool) -> (&'static str, Money) {
    let total = score(&hand.cards).0;
    let natural = total == 21 && hand.cards.len() == 2 && !hand.from_split;
    if total > 21 {
        ("BUST", 0)
    } else if natural && !dealer_natural {
        ("BLACKJACK", hand.stake * 5 / 2)
    } else if dealer_natural && !natural {
        ("LOSS", 0)
    } else if total == dealer {
        ("PUSH", hand.stake)
    } else if dealer > 21 || total > dealer {
        ("WIN", hand.stake * 2)
    } else {
        ("LOSS", 0)
    }
}
pub fn perfect_pairs(cards: &[Card]) -> Money {
    if cards.len() < 2 || cards[0].rank != cards[1].rank {
        0
    } else if cards[0].suit == cards[1].suit {
        25
    } else if cards[0].red() == cards[1].red() {
        12
    } else {
        6
    }
}
pub fn twenty_one_three(cards: [Card; 3]) -> Money {
    let flush = cards.iter().all(|c| c.suit == cards[0].suit);
    let trips = cards.iter().all(|c| c.rank == cards[0].rank);
    let mut ranks = cards.map(|c| c.rank);
    ranks.sort();
    let straight = ranks == [1, 12, 13] || (ranks[1] == ranks[0] + 1 && ranks[2] == ranks[1] + 1);
    match (flush, trips, straight) {
        (true, true, _) => 100,
        (true, _, true) => 40,
        (_, true, _) => 30,
        (_, _, true) => 10,
        (true, _, _) => 5,
        _ => 0,
    }
}

impl Table {
    pub(crate) fn origin_seed(&self) -> u64 {
        self.origin_seed
    }

    pub(crate) fn continuation_identity(&self) -> String {
        format!(
            "{:?}",
            (
                self.origin_seed,
                &self.shoe,
                &self.seats,
                &self.dealer,
                self.phase,
                self.turn,
                self.round,
                self.balance,
                &self.previous,
                (
                    self.replay_only,
                    self.max_hands,
                    self.double_after_split,
                    self.reshuffle_every_round
                ),
            )
        )
    }
}
