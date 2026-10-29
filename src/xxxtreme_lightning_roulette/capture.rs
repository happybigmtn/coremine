//! Sanitized project semantic fixture. This is not a fabricated REA schema.
use super::rules::{Bet, Round, Table};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CapturedBet {
    pub bet: Bet,
    pub stake_cents: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CaptureFixture {
    pub schema_version: u32,
    pub game_id: String,
    pub observation_mode: String,
    pub configuration: String,
    pub initial_balance_cents: i64,
    pub after_place_balance_cents: i64,
    pub final_balance_cents: i64,
    pub gross_return_cents: i64,
    pub net_cents: i64,
    pub bets: Vec<CapturedBet>,
    pub round: Round,
    pub evidence: Vec<String>,
}
impl CaptureFixture {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1
            || self.game_id != "xxxtreme-lightning-roulette"
            || self.observation_mode != "normal-demo"
            || self.evidence.is_empty()
        {
            return Err("Replay requires an attributable ordinary capture".into());
        }
        if self.initial_balance_cents < 0 || self.bets.is_empty() {
            return Err("Invalid initial fixture state".into());
        }
        let mut t = Table::new(0);
        t.balance = self.initial_balance_cents;
        for b in &self.bets {
            if t.stakes.contains_key(&b.bet) {
                return Err("Captured fixture must use one aggregate entry per target".into());
            }
            t.place(b.bet, b.stake_cents)?;
            if t.stakes.get(&b.bet) != Some(&b.stake_cents) {
                return Err("Captured stake was silently clamped".into());
            }
        }
        if t.balance != self.after_place_balance_cents {
            return Err("Captured stake debit does not reconcile".into());
        }
        t.settle(self.round.clone())?;
        if t.balance != self.final_balance_cents
            || t.results.iter().map(|r| r.gross).sum::<i64>() != self.gross_return_cents
            || t.results.iter().map(|r| r.net).sum::<i64>() != self.net_cents
        {
            return Err("Captured settlement does not reconcile".into());
        }
        Ok(())
    }
}
