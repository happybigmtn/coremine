//! Typed Golden session with local scenes; shared policy retains hand authority.
pub use crate::boosted_baccarat::app::{CaptureFixture, LIGHTNING_END_MS, SETTLEMENT_MS};
use crate::{boosted_baccarat::app::App as SharedApp, shell::TerminalGame};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::Frame;
use std::{
    ops::{Deref, DerefMut},
    time::Duration,
};
pub struct App {
    inner: SharedApp,
    rack: super::ui::RackState,
    board: crate::boosted_baccarat::board::BoardState,
    pub guide: Option<super::guide::Guide>,
}
impl App {
    pub(super) fn render_frame(&mut self, frame: &mut Frame, elapsed: Duration) {
        if self.inner.quote_inspector.is_open() {
            self.inner.render(frame, elapsed);
            return;
        }
        if let Some(guide) = &self.guide {
            guide.render(frame);
            return;
        }
        let rack = &mut self.rack;
        let board = &mut self.board;
        let mut selection = |frame: &mut Frame, app: &mut SharedApp, area, elapsed| {
            super::ui::render_selection(frame, app, area, elapsed, rack);
        };
        let mut painter = |frame: &mut Frame, app: &SharedApp, area, elapsed| {
            crate::boosted_baccarat::board::render_board(frame, app, area, elapsed, board)
        };
        self.inner.render_with_presenters(
            frame,
            if self.inner.help {
                Duration::ZERO
            } else {
                elapsed
            },
            Some(crate::boosted_baccarat::ui::SelectionPresenter {
                compact_height: 4,
                normal_height: 7,
                paint: &mut selection,
            }),
            Some(crate::boosted_baccarat::ui::BoardPresenter {
                paint: &mut painter,
            }),
        );
    }
    fn handle_guide_input(&mut self, key: KeyEvent) -> bool {
        if let Some(guide) = &mut self.guide {
            match guide.handle(key) {
                super::guide::Action::Stay => {}
                super::guide::Action::Close => self.guide = None,
                super::guide::Action::Notes => {
                    self.guide = None;
                    self.inner.help = true;
                }
            }
            return true;
        }
        false
    }
    fn open_table_help(&mut self, key: KeyEvent) -> bool {
        let modal =
            self.inner.menu.is_some() || self.inner.chip_menu.is_some() || self.inner.results.open;
        if !modal && key.kind == KeyEventKind::Press && key.modifiers.is_empty() {
            if key.code == KeyCode::Char('?') {
                self.inner.help = false;
                self.guide = Some(Default::default());
                return true;
            }
            if key.code == KeyCode::Char('e') {
                self.inner.help = !self.inner.help;
                return true;
            }
        }
        false
    }
    pub fn new(seed: u64, reduced: bool) -> Self {
        Self {
            inner: SharedApp::new(seed, reduced, &super::rules::RULES),
            rack: Default::default(),
            board: Default::default(),
            guide: Some(Default::default()),
        }
    }
    /// Seats this table at the casino's wallet (the adapter contract, ticket 20).
    #[must_use]
    pub fn with_wallet(mut self, wallet: crate::economy::adapter::Wallet) -> Self {
        self.inner = self.inner.with_wallet(wallet);
        self
    }
    pub fn capture_replay(fixture: CaptureFixture, reduced: bool) -> Result<Self, String> {
        SharedApp::capture_replay(fixture, reduced, &super::rules::RULES).map(|inner| Self {
            inner,
            rack: Default::default(),
            board: Default::default(),
            guide: None,
        })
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
        if self.presentation_paused() {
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
    }
    fn presentation_paused(&self) -> bool {
        self.guide.is_some() || self.inner.help || self.inner.quote_inspector.is_open()
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        self.render_frame(frame, elapsed);
    }
    fn key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        if key.code == KeyCode::Char('q')
            || key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.inner.key(key);
            return;
        }
        if self.inner.quote_inspector.is_open() {
            self.inner.key(key);
            return;
        }
        if self.handle_guide_input(key) {
            return;
        }
        if self.open_table_help(key) {
            return;
        }
        let skip = self.inner.busy() && matches!(key.code, KeyCode::Enter | KeyCode::Char(' '));
        self.inner.key(key);
        self.board.observe_events(&self.inner, Duration::ZERO);
        if skip && !self.inner.busy() {
            self.board.consume(&self.inner);
        }
    }
    fn mouse(&mut self, event: MouseEvent) {
        if !self.presentation_paused() {
            self.inner.mouse(event);
        }
    }
    fn resized(&mut self) {
        self.rack.cancel_effects();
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
