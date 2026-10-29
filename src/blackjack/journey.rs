//! Actor-bound ordinary multi-seat traces. These are finite observed journeys,
//! not a source of new random hands or a general Cash Out pricing model.
use super::{
    capture::CaptureFixture,
    rules::{Bet, Card, CashOutOffer, Decision, Phase, Table, CHIPS, SEATS},
};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct CapturedSeat {
    pub seat: usize,
    pub stake_cents: i64,
    pub cards: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct PublicHand {
    pub seat: usize,
    pub hand: usize,
    pub cards: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Draw {
    pub seat: usize,
    pub hand: usize,
    pub card: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct DecisionStep {
    pub seat: usize,
    pub hand: usize,
    pub decision: String,
    pub public_cards: Vec<String>,
    pub available_decisions: Vec<String>,
    pub cash_out_gross_cents: Option<i64>,
    pub draws: Vec<Draw>,
    pub after_hands: Vec<PublicHand>,
    pub after_decision_balance_cents: i64,
}
impl DecisionStep {
    pub fn decision(&self) -> Option<Decision> {
        match self.decision.as_str() {
            "split" => Some(Decision::Split),
            "hit" => Some(Decision::Hit),
            "stand" => Some(Decision::Stand),
            _ => None,
        }
    }
    pub fn offered(&self, decision: Decision) -> bool {
        let name = match decision {
            Decision::CashOut => "EarlyCashOut",
            Decision::Hit => "Hit",
            Decision::Stand => "Stand",
            Decision::Double => "Double",
            Decision::Split => "Split",
            _ => return false,
        };
        self.available_decisions.iter().any(|d| d == name)
    }
    pub fn prepare(&self, table: &mut Table) -> Result<(), String> {
        if table.phase != Phase::Player
            || table.turn != Some((self.seat, self.hand))
            || self.decision().is_none_or(|d| !self.offered(d))
            || self.cash_out_gross_cents.is_some() != self.offered(Decision::CashOut)
        {
            return Err("Captured decision does not match the active actor/offer".into());
        }
        let hand = table
            .seats
            .get(self.seat)
            .and_then(|s| s.hands.get(self.hand))
            .ok_or("Captured active hand absent")?;
        if hand.cards != parse(&self.public_cards)? {
            return Err("Captured public decision cards disagree".into());
        }
        if let Some(gross_cents) = self.cash_out_gross_cents {
            if !self.offered(Decision::CashOut) {
                return Err("Quote has no captured offer".into());
            }
            table.install_cash_out_offer(CashOutOffer {
                round: table.round,
                seat: self.seat,
                hand: self.hand,
                stake_cents: hand.stake,
                public_player_cards: hand.cards.clone(),
                dealer_upcard: *table.dealer.first().ok_or("Dealer upcard absent")?,
                gross_cents,
            })?;
        }
        Ok(())
    }
    pub fn verify_after(&self, table: &Table) -> Result<(), String> {
        let count: usize = table.seats.iter().map(|s| s.hands.len()).sum();
        if table.balance != self.after_decision_balance_cents || self.after_hands.len() != count {
            return Err("Captured decision wallet/hand count disagrees".into());
        }
        // Ordered complete snapshots catch duplicates, missing actors and
        // aggregate-neutral reallocations between correlated hands.
        let actors = table.seats.iter().enumerate().flat_map(|(s, seat)| {
            seat.hands
                .iter()
                .enumerate()
                .map(move |(h, hand)| (s, h, hand))
        });
        for ((s, h, hand), captured) in actors.zip(&self.after_hands) {
            if (s, h) != (captured.seat, captured.hand) || hand.cards != parse(&captured.cards)? {
                return Err("Captured actor/card transition disagrees".into());
            }
        }
        for draw in &self.draws {
            let actual = table
                .seats
                .get(draw.seat)
                .and_then(|s| s.hands.get(draw.hand))
                .and_then(|h| h.cards.last());
            if actual != Some(&Card::parse(&draw.card)?) {
                return Err("Captured draw is assigned to a different actor".into());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Deserialize)]
pub struct Receipt {
    pub seat: usize,
    pub hand: usize,
    pub bet: String,
    pub stake_cents: i64,
    pub gross_cents: i64,
    pub multiplier: ReturnMultiplier,
    pub status: String,
    pub cards: Vec<String>,
}
/// Exact supported Main/Split return ratios, including the natural's 5/2.
/// JSON decimal spelling is parsed without floating-point money arithmetic.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "serde_json::Number")]
pub enum ReturnMultiplier {
    Lose,
    Push,
    Win,
    Blackjack,
}
impl TryFrom<serde_json::Number> for ReturnMultiplier {
    type Error = String;
    fn try_from(number: serde_json::Number) -> Result<Self, Self::Error> {
        match number.to_string().as_str() {
            "0" | "0.0" => Ok(Self::Lose),
            "1" | "1.0" => Ok(Self::Push),
            "2" | "2.0" => Ok(Self::Win),
            "2.5" => Ok(Self::Blackjack),
            _ => Err("Unsupported literal Main return multiplier".into()),
        }
    }
}
impl ReturnMultiplier {
    fn gross(&self, stake: i64) -> Option<i64> {
        let halves = match self {
            Self::Lose => 0,
            Self::Push => 2,
            Self::Win => 4,
            Self::Blackjack => 5,
        };
        let amount = stake.checked_mul(halves)?;
        // This supported100c book has no fractional-cent returns.
        (amount % 2 == 0).then_some(amount / 2)
    }
}
#[derive(Clone, Debug, Deserialize)]
pub struct CapturedJourney {
    pub chip_cents: i64,
    pub seats: Vec<CapturedSeat>,
    pub steps: Vec<DecisionStep>,
    pub receipts: Vec<Receipt>,
    pub restored_visible_balance_cents: i64,
    pub restored_footer_label: String,
    pub restored_footer_cents: i64,
    pub accounting_adaptation: String,
}
fn parse(cards: &[String]) -> Result<Vec<Card>, String> {
    cards.iter().map(|s| Card::parse(s)).collect()
}
impl CapturedJourney {
    pub fn original_book(&self, table: &Table) -> bool {
        (0..SEATS).all(|s| {
            let amount = self
                .seats
                .iter()
                .find(|c| c.seat == s)
                .map_or(0, |c| c.stake_cents);
            table.seats[s].stakes == [amount, 0, 0]
        })
    }
    pub fn card_sequence(&self, f: &CaptureFixture) -> Result<Vec<Card>, String> {
        if self.seats.len() != SEATS
            || self
                .seats
                .iter()
                .enumerate()
                .any(|(s, c)| c.seat != s || c.cards.len() != 2)
            || f.dealer_cards.len() < 2
        {
            return Err("Incomplete five-seat opening".into());
        }
        let sequence = self
            .seats
            .iter()
            .map(|s| &s.cards[0])
            .chain(f.dealer_cards.iter().take(1))
            .chain(self.seats.iter().map(|s| &s.cards[1]))
            .chain(f.dealer_cards.iter().skip(1).take(1))
            .chain(
                self.steps
                    .iter()
                    .flat_map(|s| s.draws.iter().map(|d| &d.card)),
            )
            .chain(f.dealer_cards.iter().skip(2))
            .map(|s| Card::parse(s))
            .collect::<Result<Vec<_>, _>>()?;
        if sequence != parse(&f.draw_sequence)? {
            return Err("Captured multi-seat actor queue disagrees".into());
        }
        Ok(sequence)
    }
    pub fn validate(&self, f: &CaptureFixture) -> Result<(), String> {
        if f.game_id != "blackjack"
            || f.observation_mode != "normal-demo"
            || !f.player_cards.is_empty()
            || !f.player_draw_cards.is_empty()
            || !f.decisions.is_empty()
            || !f.settlement_rows.is_empty()
            || f.cash_out_offer.is_some()
            || f.cash_out_acceptance.is_some()
            || !CHIPS.contains(&self.chip_cents)
            || self.chip_cents != 100
            || self.seats.iter().any(|s| s.stake_cents != self.chip_cents)
            || f.seat != 0
            || f.stake_cents != 500
            || f.initial_balance_cents != 100_000
            || f.after_place_balance_cents != 99_500
            || self.steps.is_empty()
            || self.steps.len() > 40
            || (self.restored_visible_balance_cents != f.final_balance_cents
                && Some(self.restored_visible_balance_cents) != f.after_decision_balance_cents)
            || self.restored_footer_label != "LAST WIN"
            || self.restored_footer_cents != f.gross_cents
            || self.accounting_adaptation.is_empty()
        {
            return Err("Invalid bounded ordinary five-seat projection".into());
        }
        let mut table = Table::new(0);
        table.balance = f.initial_balance_cents;
        table.replay_cards(self.card_sequence(f)?)?;
        for seat in &self.seats {
            table.place(seat.seat, Bet::Main, seat.stake_cents)?;
        }
        table.deal()?;
        table.reveal_opening()?;
        for step in &self.steps {
            step.prepare(&mut table)?;
            let decision = step.decision().ok_or("Unknown captured decision")?;
            let expected_draws = match decision {
                Decision::Split => 2,
                Decision::Hit => 1,
                _ => 0,
            };
            if step.draws.len() != expected_draws {
                return Err("Missing or extra decision draws".into());
            }
            table.decide(decision)?;
            step.verify_after(&table)?;
        }
        if table.phase != Phase::Dealer
            || Some(table.balance) != f.after_decision_balance_cents
            || f.after_place_balance_cents.checked_sub(table.balance)
                != Some(f.additional_stake_cents)
        {
            return Err("Captured decisions do not close the exact player book".into());
        }
        while table.dealer_draw()? {}
        if table.dealer != parse(&f.dealer_cards)? {
            return Err("Correlated dealer disagrees".into());
        }
        table.settle()?;
        if table.balance != f.final_balance_cents
            || table.last_gross != f.gross_cents
            || table.last_net != f.net_cents
            || self.receipts.len() != table.settlements.len()
        {
            return Err("Multi-seat aggregate receipt disagrees".into());
        }
        for (actual, expected) in table.settlements.iter().zip(&self.receipts) {
            let label = match expected.status.as_str() {
                "Lose" => "LOSS",
                "Push" => "PUSH",
                "Blackjack" => "BLACKJACK",
                _ => return Err("Unwitnessed multi-seat result".into()),
            };
            if actual.seat != expected.seat
                || actual.hand != Some(expected.hand)
                || actual.stake != expected.stake_cents
                || actual.gross != expected.gross_cents
                || actual.label != label
                || expected.bet != if expected.hand == 0 { "Main" } else { "Split" }
                || expected.multiplier.gross(expected.stake_cents) != Some(expected.gross_cents)
                || table.seats[expected.seat].hands[expected.hand].cards != parse(&expected.cards)?
            {
                return Err("Literal actor receipt disagrees".into());
            }
        }
        Ok(())
    }
}
