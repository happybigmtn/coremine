//! Reuses the placed public card layouts; the owner prices every per-round stake.
use crate::{
    economy::{quote::types::QuoteRequest, run_session::RunRound},
    mega_ball::{app::App, economy, rules::STAKES},
};

impl App {
    pub(crate) fn run_notice(&mut self, notice: &str) {
        self.message = notice.to_owned();
    }

    pub(crate) fn run_request(&self) -> QuoteRequest {
        economy::request(self.cards.len(), STAKES[self.chip])
    }

    pub(crate) fn run_inspection_open(&self) -> bool {
        self.quote_inspector.is_open()
    }

    pub(crate) fn run_ready(&self) -> bool {
        !self.drawing
            && !self.pending_settlement
            && !self.recovering
            && self.fixture.is_none()
            && !self.run_inspection_open()
    }

    pub(crate) fn begin_run_round(&mut self, token: RunRound) -> Result<(), String> {
        if !self.run_ready() {
            return Err("Run waits for the card reveal/recovery".into());
        }
        let request = token.request();
        let price = request
            .legs
            .first()
            .ok_or("Run card book is empty")?
            .stake
            .0;
        let chip = STAKES
            .iter()
            .position(|value| *value == price)
            .ok_or("Run card price is unavailable")?;
        let cards = self.run_cards()?;
        if cards.len() != request.legs.len() {
            return Err("Run card book changed; no round played".into());
        }
        self.cards = cards;
        self.chip = chip;
        self.run_round = Some(token);
        self.start();
        Ok(())
    }

    fn run_cards(&self) -> Result<Vec<crate::mega_ball::rules::Card>, String> {
        if !self.cards.is_empty() {
            return Ok(self.cards.clone());
        }
        self.round
            .as_ref()
            .map(|round| round.cards.clone())
            .ok_or_else(|| "Run has no original card layouts".into())
    }
}
