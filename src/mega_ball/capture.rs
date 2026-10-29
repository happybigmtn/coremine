use super::rules::Round;
use serde::Deserialize;
#[derive(Clone, Debug, Deserialize)]
pub struct CaptureFixture {
    pub schema_version: u8,
    pub game_id: String,
    pub fixture_id: String,
    pub observation_mode: String,
    pub initial_balance_cents: i64,
    pub after_place_balance_cents: i64,
    pub final_balance_cents: i64,
    pub round: Round,
    pub gross_cents: i64,
    pub net_cents: i64,
}
impl CaptureFixture {
    pub fn validate(&self) -> Result<(), String> {
        self.round.validate()?;
        let cost = self.round.stake_cents * self.round.cards.len() as i64;
        if self.schema_version != 1
            || self.game_id != "mega-ball"
            || self.observation_mode != "normal-demo"
            || self.initial_balance_cents < cost
            || self.after_place_balance_cents != self.initial_balance_cents - cost
            || self.round.gross()? != self.gross_cents
            || self.net_cents != self.gross_cents - cost
            || self.final_balance_cents != self.after_place_balance_cents + self.gross_cents
        {
            return Err("Invalid ordinary Mega Ball projection".into());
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
