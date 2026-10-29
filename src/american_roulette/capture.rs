//! Sanitized project semantic fixture. This is not a fabricated REA schema.
use super::rules::{Bet, Round, Table};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CapturedBet {
    pub bet: Bet,
    pub stake_cents: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CapturedReturn {
    pub bet: Bet,
    pub gross_cents: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapturedInput {
    PlaceBook,
    Rebet,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_bet_returns: Option<Vec<CapturedReturn>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<CapturedInput>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subsequent_rounds: Vec<CaptureFixture>,
}
impl CaptureFixture {
    pub fn validate(&self) -> Result<(), String> {
        if self.subsequent_rounds.len() > 99
            || (!self.subsequent_rounds.is_empty() && self.schema_version != 3)
        {
            return Err("A bounded continuous American journey requires schema3".into());
        }
        self.validate_round()?;
        if self.schema_version == 3 && self.input != Some(CapturedInput::PlaceBook) {
            return Err("A captured journey starts with a placed book".into());
        }
        let mut previous = self;
        for next in &self.subsequent_rounds {
            if next.schema_version != 3
                || !next.subsequent_rounds.is_empty()
                || next.configuration != self.configuration
                || next.initial_balance_cents != previous.final_balance_cents
            {
                return Err(
                    "Continuous capture disagrees with prior settlement/configuration".into(),
                );
            }
            next.validate_round()?;
            if next.input == Some(CapturedInput::Rebet) {
                let book = |round: &CaptureFixture| {
                    round
                        .bets
                        .iter()
                        .map(|b| (b.bet, b.stake_cents))
                        .collect::<std::collections::BTreeMap<_, _>>()
                };
                if book(next) != book(previous) {
                    return Err("Captured Rebet must restore the exact preceding book".into());
                }
            }
            previous = next;
        }
        Ok(())
    }
    fn validate_round(&self) -> Result<(), String> {
        if ![1, 2, 3].contains(&self.schema_version)
            || self.game_id != "american-roulette"
            || self.observation_mode != "normal-demo"
            || self.evidence.is_empty()
        {
            return Err("Replay requires an attributable ordinary capture".into());
        }
        if self.schema_version >= 2 && self.per_bet_returns.is_none() {
            return Err("Schema2/3 replay requires literal per-target returns".into());
        }
        if self.schema_version == 3 && (self.input.is_none() || self.configuration.is_empty()) {
            return Err("Schema3 requires an explicit captured input and configuration".into());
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
        if let Some(returns) = &self.per_bet_returns {
            let mut expected = std::collections::BTreeMap::new();
            for row in returns {
                if row.gross_cents < 0 || expected.insert(row.bet, row.gross_cents).is_some() {
                    return Err("Invalid or duplicate captured return target".into());
                }
            }
            let actual = t.results.iter().map(|r| (r.bet, r.gross)).collect();
            if expected != actual {
                return Err("Captured per-target returns disagree".into());
            }
        }
        if t.balance != self.final_balance_cents
            || t.results.iter().map(|r| r.gross).sum::<i64>() != self.gross_return_cents
            || t.results.iter().map(|r| r.net).sum::<i64>() != self.net_cents
        {
            return Err("Captured settlement does not reconcile".into());
        }
        Ok(())
    }
}
