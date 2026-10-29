//! Current placed book and visual cadence; no Run pricing or balances are owned here.
use crate::economy::{quote::types::QuoteRequest, run_session::RunRound};
use crate::xxxtreme_lightning_roulette::{app::App, economy};

impl App {
    pub(crate) fn run_notice(&mut self, notice: &str) {
        self.message = notice.to_owned();
    }

    pub(crate) fn run_request(&self) -> QuoteRequest {
        economy::request(&self.table.stakes)
    }

    pub(crate) fn run_inspection_open(&self) -> bool {
        self.quote_inspector.is_open() || self.help || self.results.open
    }

    pub(crate) fn run_ready(&self) -> bool {
        !self.busy() && self.replay.is_none() && !self.run_inspection_open()
    }

    pub(crate) fn begin_run_round(&mut self, token: RunRound) -> Result<(), String> {
        if !self.run_ready() {
            return Err("Run waits for the table reveal/recovery".into());
        }
        let stakes = run_stakes(token.request())?;
        self.table.stakes = stakes;
        self.run_round = Some(token);
        self.start_spin();
        Ok(())
    }
}

fn run_stakes(
    request: &QuoteRequest,
) -> Result<std::collections::BTreeMap<crate::xxxtreme_lightning_roulette::rules::Bet, i64>, String>
{
    use crate::xxxtreme_lightning_roulette::rules::Bet;
    let mut stakes = std::collections::BTreeMap::new();
    for leg in &request.legs {
        let bet = Bet::roster()
            .into_iter()
            .find(|bet| economy::wager(*bet) == (leg.family.as_str(), leg.target))
            .ok_or("Run wager is unavailable")?;
        let total = stakes.entry(bet).or_insert(0_i64);
        *total = total.checked_add(leg.stake.0).ok_or("Run stake overflow")?;
    }
    Ok(stakes)
}
