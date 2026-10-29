//! Lightning owns onboarding and public ceremony; shared rules retain money authority.
pub use crate::boosted_baccarat::app::{CaptureFixture, LIGHTNING_END_MS, SETTLEMENT_MS};
use crate::{
    boosted_baccarat::{
        app::App as SharedApp,
        board::{render_board, BoardState},
    },
    lightning_baccarat::{
        rules::Bet,
        tutorial::{Guide, GuideAction},
        ui::Ceremony,
    },
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::Frame;
use std::{
    ops::{Deref, DerefMut},
    time::Duration,
};

pub struct App {
    inner: SharedApp,
    ceremony: Ceremony,
    board: BoardState,
    pub guide: Option<Guide>,
    notes: bool,
}
impl App {
    pub fn new(seed: u64, reduced: bool) -> Self {
        Self {
            inner: SharedApp::new(seed, reduced, &crate::lightning_baccarat::rules::RULES),
            ceremony: Ceremony::default(),
            board: BoardState::default(),
            guide: Some(Guide::default()),
            notes: false,
        }
    }
    /// Seats this table at the casino's wallet (the adapter contract, ticket 20).
    #[must_use]
    pub fn with_wallet(mut self, wallet: crate::economy::adapter::Wallet) -> Self {
        self.inner = self.inner.with_wallet(wallet);
        self
    }
    pub fn capture_replay(fixture: CaptureFixture, reduced: bool) -> Result<Self, String> {
        let inner =
            SharedApp::capture_replay(fixture, reduced, &crate::lightning_baccarat::rules::RULES)?;
        Ok(Self {
            inner,
            ceremony: Ceremony::default(),
            board: BoardState::default(),
            guide: None,
            notes: false,
        })
    }
    pub fn place(&mut self, bet: Bet) {
        if self.guide.is_none() && !self.notes {
            self.inner.place(bet);
            self.board.observe_events(&self.inner, Duration::ZERO);
        }
    }
    pub fn start_deal(&mut self, free: bool) {
        if self.guide.is_none() && !self.notes {
            self.inner.start_deal(free);
            self.ceremony.observe(&self.inner, false);
        }
    }
    pub fn finish(&mut self) {
        if self.guide.is_none() && !self.notes {
            self.inner.finish();
            self.ceremony.observe(&self.inner, false);
            self.board.consume(&self.inner);
        }
    }
    fn handle_overlay_input(&mut self, key: KeyEvent) -> bool {
        if let Some(guide) = &mut self.guide {
            match guide.handle(key) {
                GuideAction::Stay => {}
                GuideAction::Close => self.guide = None,
                GuideAction::Notes => {
                    self.guide = None;
                    self.notes = true;
                }
            }
            return true;
        }
        if self.notes {
            if key.kind != KeyEventKind::Press {
                return true;
            }
            match key.code {
                KeyCode::Char('?') => {
                    self.notes = false;
                    self.guide = Some(Guide::default());
                }
                KeyCode::Esc | KeyCode::Char('e') => self.notes = false,
                _ => {}
            }
            return true;
        }
        false
    }
    fn handle_table_key(&mut self, key: KeyEvent) {
        let table_owns_input =
            self.inner.menu.is_none() && self.inner.chip_menu.is_none() && !self.inner.results.open;
        if table_owns_input && key.kind == KeyEventKind::Press && key.code == KeyCode::Char('?') {
            self.guide = Some(Guide::default());
        } else if table_owns_input
            && key.kind == KeyEventKind::Press
            && key.code == KeyCode::Char('e')
        {
            self.notes = true;
        } else {
            let skip = self.inner.busy() && matches!(key.code, KeyCode::Enter | KeyCode::Char(' '));
            self.inner.handle_key(key);
            self.ceremony.observe(&self.inner, false);
            self.board.observe_events(&self.inner, Duration::ZERO);
            if skip && !self.inner.busy() {
                self.board.consume(&self.inner);
            }
        }
    }
    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        if key.code == KeyCode::Char('q')
            || key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.inner.handle_key(key);
            return;
        }
        if self.inner.quote_inspector.is_open() {
            self.inner.handle_key(key);
            return;
        }
        if self.handle_overlay_input(key) {
            return;
        }
        self.handle_table_key(key);
    }
    pub(super) fn render_frame(&mut self, frame: &mut Frame, elapsed: Duration) {
        if self.inner.quote_inspector.is_open() {
            self.inner.render(frame, elapsed);
            return;
        }
        if let Some(guide) = &self.guide {
            guide.render(frame, self.inner.reduced_motion);
            return;
        }
        if self.notes {
            crate::lightning_baccarat::tutorial::notes(frame);
            return;
        }
        let state = &mut self.ceremony;
        let board = &mut self.board;
        let mut painter =
            |frame: &mut Frame, app: &mut SharedApp, area, _| state.selection(frame, app, area);
        let mut board_painter = |frame: &mut Frame, app: &SharedApp, area, elapsed| {
            render_board(frame, app, area, elapsed, board)
        };
        self.inner.render_with_presenters(
            frame,
            elapsed,
            Some(crate::boosted_baccarat::ui::SelectionPresenter {
                compact_height: 4,
                normal_height: 7,
                paint: &mut painter,
            }),
            Some(crate::boosted_baccarat::ui::BoardPresenter {
                paint: &mut board_painter,
            }),
        );
        if self.inner.menu.is_none() && self.inner.chip_menu.is_none() && !self.inner.results.open {
            self.ceremony.strikes(frame, self.inner.stage_area);
        }
    }
}
impl Deref for App {
    type Target = SharedApp;
    fn deref(&self) -> &SharedApp {
        &self.inner
    }
}
impl DerefMut for App {
    fn deref_mut(&mut self) -> &mut SharedApp {
        &mut self.inner
    }
}
impl TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if self.inner.quote_inspector.is_open() {
            return;
        }
        if let Some(guide) = &mut self.guide {
            guide.tick(elapsed);
            return;
        }
        if self.notes {
            return;
        }
        let completion_age = if self.inner.busy() {
            elapsed.saturating_sub(
                Duration::from_millis(SETTLEMENT_MS).saturating_sub(self.inner.elapsed()),
            )
        } else {
            Duration::ZERO
        };
        self.board.tick(elapsed);
        self.inner.tick(elapsed);
        self.board.observe_events(&self.inner, completion_age);
        self.ceremony.advance(&self.inner, elapsed);
    }
    fn presentation_paused(&self) -> bool {
        self.guide.is_some() || self.notes || self.inner.quote_inspector.is_open()
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        self.render_frame(frame, elapsed);
    }
    fn key(&mut self, key: KeyEvent) {
        self.handle_key(key);
    }
    fn mouse(&mut self, event: MouseEvent) {
        if self.guide.is_none() && !self.notes {
            self.inner.mouse(event);
        }
    }
    fn resized(&mut self) {
        self.ceremony.cancel();
        self.board.cancel();
        self.inner.resized();
    }
    fn quitting(&self) -> bool {
        self.inner.quitting()
    }
    fn menu_requested(&self) -> bool {
        self.inner.menu_requested()
    }
    fn take_menu_request(&mut self) -> bool {
        self.inner.take_menu_request()
    }
}
