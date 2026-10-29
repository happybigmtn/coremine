//! Host modal and cadence; the existing owner remains the sole Run/money authority.
use crate::{
    casino::{CasinoApp, Game},
    economy::{
        quote::types::{GameId, QuoteRequest, TableState},
        run_pricing::RunPolicy,
        run_session::{RunRound, RunStopReason},
        run_ui::{RunComposer, RunIntent},
    },
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::Frame;

#[derive(Default)]
pub(super) struct Controls {
    pub(super) composer: RunComposer,
    pub(super) game: Option<Game>,
    status: String,
    pending_notice: Option<Game>,
}

impl CasinoApp {
    fn run_request(&self) -> Option<QuoteRequest> {
        let request = match self.active? {
            Game::AmericanRoulette => self.american_roulette.run_request(),
            Game::XxxtremeLightningRoulette => self.xxxtreme_lightning_roulette.run_request(),
            Game::DreamCatcher => self.dream_catcher.run_request(),
            Game::MegaBall => self.mega_ball.run_request(),
            Game::Craps
            | Game::Baccarat
            | Game::LightningBaccarat
            | Game::Blackjack
            | Game::GoldenWealthBaccarat
            | Game::LightningBlackjack
            | Game::DragonTiger => self.unavailable_run_request()?,
        };
        Some(request)
    }

    fn unavailable_run_request(&self) -> Option<QuoteRequest> {
        Some(QuoteRequest {
            game: GameId::from_ledger_name(self.active_game_id()?)?,
            legs: Vec::new(),
            table: TableState::Stateless,
        })
    }

    fn run_ready(&self) -> bool {
        match self.active {
            Some(Game::AmericanRoulette) => self.american_roulette.run_ready(),
            Some(Game::XxxtremeLightningRoulette) => self.xxxtreme_lightning_roulette.run_ready(),
            Some(Game::DreamCatcher) => self.dream_catcher.run_ready(),
            Some(Game::MegaBall) => self.mega_ball.run_ready(),
            Some(
                Game::Craps
                | Game::Baccarat
                | Game::LightningBaccarat
                | Game::Blackjack
                | Game::GoldenWealthBaccarat
                | Game::LightningBlackjack
                | Game::DragonTiger,
            )
            | None => false,
        }
    }

    pub(super) fn cancel_run(&mut self) -> Result<(), String> {
        if self.runs.game.is_some() {
            let stopped = self.wallet.stop_run().map_err(|error| error.to_string())?;
            self.runs.pending_notice = self.runs.game.take();
            if let Some(stop) = stopped {
                self.runs.status =
                    format!("Run stopped before round {}: cancelled", stop.before_round);
                self.publish_run_notice();
            }
        }
        Ok(())
    }

    pub(super) fn run_key(&mut self, key: KeyEvent) -> bool {
        if self.menu_visible || self.theme_menu.is_some() {
            return false;
        }
        if self.runs.composer.is_open() {
            return self.composer_key(key);
        }
        if self.runs.game.is_some() {
            return self.active_run_key(key);
        }
        if key.kind != KeyEventKind::Press {
            return false;
        }
        self.closed_run_key(key)
    }

    fn closed_run_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::F(6) => self.composer_key(key),
            _ => false,
        }
    }

    fn active_run_key(&mut self, key: KeyEvent) -> bool {
        if self.run_inspection_open() {
            return false;
        }
        // Repeated play/edit keys never reach an ordinary commitment without a Run token.
        if key.kind != KeyEventKind::Press {
            return true;
        }
        match key.code {
            KeyCode::F(1..=5) | KeyCode::Char('?') => false,
            KeyCode::Char(' ') | KeyCode::Enter => self.run_ready(),
            KeyCode::Esc => self.cancel_from_key(),
            _ => true,
        }
    }

    pub(super) fn run_inspection_open(&self) -> bool {
        match self.active {
            Some(Game::AmericanRoulette) => self.american_roulette.run_inspection_open(),
            Some(Game::XxxtremeLightningRoulette) => {
                self.xxxtreme_lightning_roulette.run_inspection_open()
            }
            Some(Game::DreamCatcher) => self.dream_catcher.run_inspection_open(),
            Some(Game::MegaBall) => self.mega_ball.run_inspection_open(),
            Some(
                Game::Craps
                | Game::Baccarat
                | Game::LightningBaccarat
                | Game::Blackjack
                | Game::GoldenWealthBaccarat
                | Game::LightningBlackjack
                | Game::DragonTiger,
            )
            | None => false,
        }
    }

    fn cancel_from_key(&mut self) -> bool {
        if let Err(error) = self.cancel_run() {
            self.runs.status = format!("Run stop failed: {error}");
            self.publish_run_notice();
        }
        true
    }

    fn composer_key(&mut self, key: KeyEvent) -> bool {
        let Some(request) = self.run_request() else {
            return false;
        };
        let wallet = self.wallet.clone();
        let intent = {
            let economy = wallet.economy();
            self.runs.composer.key(key, economy.quotes(), &request)
        };
        if let Some(RunIntent::Accept(policy)) = intent {
            self.accept_run(&request, &policy);
        }
        true
    }

    fn accept_run(&mut self, request: &QuoteRequest, policy: &RunPolicy) {
        if !self.run_ready() {
            self.runs.status = "Run refused: wait for the current reveal/recovery".into();
            self.publish_run_notice();
            return;
        }
        match self.wallet.start_run(request, policy) {
            Ok(run) => {
                self.runs.pending_notice = None;
                self.runs.game = self.active;
                self.runs.status =
                    format!("Run {} accepted · Esc stops before the next round", run.0);
                self.advance_run();
            }
            Err(error) => self.runs.status = format!("Run refused: {error}"),
        }
        self.publish_run_notice();
    }

    pub(super) fn advance_run(&mut self) {
        self.finish_run_notice();
        if self.runs.game.is_none() || !self.run_ready() {
            return;
        }
        match self.wallet.next_run_round() {
            Ok(Some(token)) => {
                if let Err(error) = self.begin_run_round(token) {
                    self.stop_failed_run(&error);
                }
            }
            Ok(None) => self.finished_run(),
            Err(error) => self.stop_failed_run(&error.to_string()),
        }
    }

    fn finish_run_notice(&mut self) {
        if self.runs.pending_notice.is_some()
            && self.runs.pending_notice == self.active
            && self.run_ready()
        {
            self.publish_run_notice();
            self.runs.pending_notice = None;
        }
    }

    fn begin_run_round(&mut self, token: RunRound) -> Result<(), String> {
        match self.active {
            Some(Game::AmericanRoulette) => self.american_roulette.begin_run_round(token),
            Some(Game::XxxtremeLightningRoulette) => {
                self.xxxtreme_lightning_roulette.begin_run_round(token)
            }
            Some(Game::DreamCatcher) => self.dream_catcher.begin_run_round(token),
            Some(Game::MegaBall) => self.mega_ball.begin_run_round(token),
            Some(
                Game::Craps
                | Game::Baccarat
                | Game::LightningBaccarat
                | Game::Blackjack
                | Game::GoldenWealthBaccarat
                | Game::LightningBlackjack
                | Game::DragonTiger,
            )
            | None => Err("Run table changed; no round played".into()),
        }
    }

    fn stop_failed_run(&mut self, error: &str) {
        self.runs.status = match self.cancel_run() {
            Ok(()) => format!("Run stopped: {error}"),
            Err(stop) => format!("Run stopped: {error} · release failed: {stop}"),
        };
        self.publish_run_notice();
    }

    fn finished_run(&mut self) {
        self.runs.game = None;
        let stopped = self.wallet.economy().last_run_stop(self.wallet.account());
        if let Some(stop) = stopped {
            self.runs.status = format!(
                "Run stopped before round {}: {}",
                stop.before_round,
                stop_reason(stop.reason)
            );
            self.publish_run_notice();
        }
    }

    fn publish_run_notice(&mut self) {
        let notice = &self.runs.status;
        match self.active {
            Some(Game::AmericanRoulette) => self.american_roulette.run_notice(notice),
            Some(Game::XxxtremeLightningRoulette) => {
                self.xxxtreme_lightning_roulette.run_notice(notice)
            }
            Some(Game::DreamCatcher) => self.dream_catcher.run_notice(notice),
            Some(Game::MegaBall) => self.mega_ball.run_notice(notice),
            Some(
                Game::Craps
                | Game::Baccarat
                | Game::LightningBaccarat
                | Game::Blackjack
                | Game::GoldenWealthBaccarat
                | Game::LightningBlackjack
                | Game::DragonTiger,
            )
            | None => {}
        }
    }

    pub(super) fn render_runs(&mut self, frame: &mut Frame) {
        if self.menu_visible || self.theme_menu.is_some() {
            return;
        }
        let Some(request) = self.run_request() else {
            return;
        };
        let area = frame.area();
        let wallet = self.wallet.clone();
        self.runs
            .composer
            .render_owned(frame, area, &wallet, &request);
    }
}

fn stop_reason(reason: RunStopReason) -> String {
    match reason {
        RunStopReason::Completed | RunStopReason::StopLoss | RunStopReason::TakeProfit => {
            normal_stop_reason(reason).into()
        }
        RunStopReason::Cancelled => "cancelled".into(),
        RunStopReason::Voided => "voided".into(),
        RunStopReason::Refused(reason) => crate::economy::adapter::refusal_reason(reason).into(),
        RunStopReason::PricingChanged => "pricing changed".into(),
        RunStopReason::InsufficientLiquidFunds => "insufficient liquid funds".into(),
    }
}

fn normal_stop_reason(reason: RunStopReason) -> &'static str {
    match reason {
        RunStopReason::Completed => "completed",
        RunStopReason::StopLoss => "stop loss",
        RunStopReason::TakeProfit => "take profit",
        RunStopReason::Cancelled
        | RunStopReason::Voided
        | RunStopReason::Refused(_)
        | RunStopReason::PricingChanged
        | RunStopReason::InsufficientLiquidFunds => "stopped",
    }
}
