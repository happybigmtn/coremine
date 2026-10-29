use super::{app::App, rules::CHIPS};
use crate::blackjack::rules::{Card, Decision, Phase};
use serde::Deserialize;
#[derive(Clone, Debug, Deserialize)]
pub struct CaptureFixture {
    pub schema_version: u8,
    pub game_id: String,
    pub fixture_id: String,
    pub observation_mode: String,
    pub initial_balance_cents: i64,
    pub stake_cents: i64,
    pub fee_cents: i64,
    pub after_place_balance_cents: i64,
    pub player_cards: Vec<String>,
    pub dealer_cards: Vec<String>,
    pub decisions: Vec<String>,
    pub current_multiplier: Option<u8>,
    pub initial_eligible_cents: i64,
    pub next_quotes: [u8; 6],
    pub next_multiplier: Option<u8>,
    pub next_eligible_cents: i64,
    pub gross_cents: i64,
    pub net_cents: i64,
    pub final_balance_cents: i64,
    /// Version2 joins independently observed rounds into one continuous replay.
    /// Each preceding projection remains a standalone version1 receipt.
    #[serde(default)]
    pub preceding_rounds: Vec<CaptureFixture>,
}
impl CaptureFixture {
    pub fn card_sequence(&self) -> Result<Vec<Card>, String> {
        if self.player_cards.len() != 2 || self.dealer_cards.len() < 2 {
            return Err("Missing recorded opening".into());
        }
        [
            &self.player_cards[0],
            &self.dealer_cards[0],
            &self.player_cards[1],
            &self.dealer_cards[1],
        ]
        .into_iter()
        .chain(self.dealer_cards.iter().skip(2))
        .map(|s| Card::parse(s))
        .collect()
    }
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            (self.schema_version, self.preceding_rounds.is_empty()),
            (1, true) | (2, false)
        ) || self.game_id != "lightning-blackjack"
            || self.observation_mode != "normal-demo"
            || self.decisions != ["stand"]
            || !CHIPS.contains(&self.stake_cents)
            || self.fee_cents != self.stake_cents
            || self.after_place_balance_cents
                != self.initial_balance_cents - self.stake_cents - self.fee_cents
            || self.final_balance_cents != self.after_place_balance_cents + self.gross_cents
            || self.net_cents != self.gross_cents - self.stake_cents - self.fee_cents
            || self.next_quotes.iter().any(|q| !(2..=25).contains(q))
        {
            return Err("Invalid ordinary Lightning projection".into());
        }
        if self.preceding_rounds.len() > 8 {
            return Err("Recorded journey exceeds eight preceding rounds".into());
        }
        for (i, previous) in self.preceding_rounds.iter().enumerate() {
            if previous.schema_version != 1 || !previous.preceding_rounds.is_empty() {
                return Err("Preceding rounds must be standalone projections".into());
            }
            previous.validate()?;
            let next = self.preceding_rounds.get(i + 1).unwrap_or(self);
            if previous.final_balance_cents != next.initial_balance_cents
                || previous.next_multiplier.unwrap_or(1) != next.current_multiplier.unwrap_or(1)
                || previous.next_eligible_cents != next.initial_eligible_cents
            {
                return Err("Recorded balance and earned carry do not join between rounds".into());
            }
        }
        let mut probe = App::new(0, true);
        probe.guide = None;
        probe.cards.table.balance = self.initial_balance_cents;
        probe.cards.table.replay_cards(self.card_sequence()?)?;
        probe.lightning.carried_multiplier = self.current_multiplier.unwrap_or(1);
        probe.lightning.eligible_limit = self.initial_eligible_cents;
        probe.lightning.quotes = self.next_quotes;
        probe.place(self.stake_cents);
        probe.start_deal();
        if probe.cards.table.phase != Phase::Player {
            return Err("Recorded Stand must be offered".into());
        }
        probe.decision(Decision::Stand);
        if probe.cards.table.balance != self.final_balance_cents
            || probe.cards.table.last_gross != self.gross_cents
            || probe.cards.table.last_net != self.net_cents
            || probe.lightning.carried_multiplier != self.next_multiplier.unwrap_or(1)
            || probe.lightning.eligible_limit != self.next_eligible_cents
            || probe.cards.table.dealer
                != self
                    .dealer_cards
                    .iter()
                    .map(|s| Card::parse(s))
                    .collect::<Result<Vec<_>, _>>()?
        {
            return Err("Cards, fee, carryover and claimed settlement disagree".into());
        }
        Ok(())
    }
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let f: Self = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        f.validate()?;
        Ok(f)
    }
}
