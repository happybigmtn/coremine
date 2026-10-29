//! Current placed book and visual cadence; no Run pricing or balances are owned here.
use crate::american_roulette::{app::App, economy};
use crate::economy::{quote::types::QuoteRequest, run_session::RunRound};

impl App {
    pub(crate) fn run_notice(&mut self, notice: &str) {
        self.message = notice.to_owned();
    }

    pub(crate) fn run_request(&self) -> QuoteRequest {
        economy::request(&self.table.stakes)
    }

    pub(crate) fn run_inspection_open(&self) -> bool {
        self.account.is_open() || self.quote_inspector.is_open() || self.help || self.results.open
    }

    pub(crate) fn run_ready(&self) -> bool {
        !self.busy() && self.replay.is_none() && !self.run_inspection_open()
    }

    pub(crate) fn begin_run_round(&mut self, token: RunRound) -> Result<(), String> {
        if !self.run_ready() {
            return Err("Run waits for the table reveal/recovery".into());
        }
        let stakes = crate::american_roulette::app::recovered_stakes(token.request())?;
        self.table.stakes = stakes;
        self.run_round = Some(token);
        self.start_spin();
        Ok(())
    }
}
