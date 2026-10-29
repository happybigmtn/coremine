//! Read-only Run composer. A policy intent never reserves, accepts or draws a book.
use crate::economy::run_pricing::{availability, price_run, RunPolicy, RunPricingError, RunQuote};
use crate::economy::{
    adapter::Wallet,
    quote::{types::QuoteRequest, QuoteService},
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::Rect,
    widgets::{Clear, Paragraph},
    Frame,
};
#[path = "run_ui/context.rs"]
mod context;
#[path = "run_ui/draft.rs"]
mod draft;
#[path = "run_ui/numbers.rs"]
mod numbers;
#[path = "run_ui/preview.rs"]
mod preview;
use draft::{Draft, Field};

/// The host must reprice and check current account funds/capacity before acceptance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunIntent {
    Accept(RunPolicy),
}
#[derive(Debug, thiserror::Error)]
enum UiError {
    #[error("Length must be 1..100")]
    Length,
    #[error("Schedule needs one flat multiple or exactly L positive integer multiples")]
    Schedule,
    #[error("Stops require positive whole hundredths, or blank for off")]
    Stop,
    #[error("Input limit reached (2048 characters); nothing appended")]
    InputLimit,
    #[error("Preview changed; review the refreshed quote before confirming")]
    PreviewChanged,
    #[error("{kind}: {0}", kind = .0.refusal_reason())]
    Pricing(#[from] RunPricingError),
    #[error("Preview identity encoding failed: {0}")]
    Encoding(#[from] serde_json::Error),
}
/// Modal presentation state only, independent of wallet and economic clocks.
#[derive(Default)]
pub struct RunComposer {
    open: bool,
    scroll: usize,
    field: Field,
    draft: Draft,
    shown: Option<String>,
    status: Option<String>,
}
impl RunComposer {
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.open
    }
    pub fn key(
        &mut self,
        key: KeyEvent,
        service: &QuoteService,
        request: &QuoteRequest,
    ) -> Option<RunIntent> {
        if !valid_key(key) {
            return None;
        }
        match key.code {
            KeyCode::F(6) => {
                self.open = !self.open;
                self.shown = None;
            }
            KeyCode::Esc => {
                self.open = false;
                self.shown = None;
            }
            code if self.open => return self.open_key(code, service, request),
            _ => {}
        }
        None
    }
    fn open_key(
        &mut self,
        code: KeyCode,
        service: &QuoteService,
        request: &QuoteRequest,
    ) -> Option<RunIntent> {
        match code {
            KeyCode::Enter => return self.confirm(service, request),
            KeyCode::Tab | KeyCode::BackTab => {
                self.field = self.field.next(code == KeyCode::BackTab);
                self.scroll = 0;
            }
            _ => self.edit_or_scroll(code),
        }
        None
    }
    fn edit_or_scroll(&mut self, code: KeyCode) {
        match self.draft.edit(self.field, code) {
            Ok(true) => {
                self.shown = None;
                self.status = None;
                self.scroll = 0;
            }
            Ok(false) => self.scroll = scroll(self.scroll, code),
            Err(error) => {
                self.shown = None;
                self.status = Some(error.to_string());
            }
        }
    }
    fn quote(&self, service: &QuoteService, request: &QuoteRequest) -> Result<RunQuote, UiError> {
        availability(request.game).map_err(RunPricingError::Unavailable)?;
        Ok(price_run(service, request, &self.draft.policy()?)?)
    }
    fn confirm(&mut self, service: &QuoteService, request: &QuoteRequest) -> Option<RunIntent> {
        if self.field != Field::Confirm {
            return None;
        }
        match self.confirmed_policy(service, request) {
            Ok(policy) => {
                self.open = false;
                self.shown = None;
                Some(RunIntent::Accept(policy))
            }
            Err(error) => {
                self.status = Some(error.to_string());
                None
            }
        }
    }
    fn confirmed_policy(
        &self,
        service: &QuoteService,
        request: &QuoteRequest,
    ) -> Result<RunPolicy, UiError> {
        let quote = self.quote(service, request)?;
        if self.shown.as_deref() != Some(serde_json::to_string(&quote)?.as_str()) {
            return Err(UiError::PreviewChanged);
        }
        Ok(quote.policy)
    }
    pub fn render(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        service: &QuoteService,
        request: &QuoteRequest,
    ) {
        if !self.open || area.width == 0 || area.height < 3 {
            return;
        }
        let lines = self.lines(service, request, None);
        self.render_lines(frame, area, &lines);
    }

    /// Renders the policy and a read-only whole-Run owner preflight at the applied head.
    /// Stale clocks remain explicit; only later acceptance catches up and reserves funds.
    pub fn render_owned(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        wallet: &Wallet,
        request: &QuoteRequest,
    ) {
        if !self.open || area.width == 0 || area.height < 3 {
            return;
        }
        let owner = wallet.economy();
        let lines = self.lines(owner.quotes(), request, Some(wallet));
        self.render_lines(frame, area, &lines);
    }

    fn render_lines(&mut self, frame: &mut Frame, area: Rect, lines: &[String]) {
        let wrapped = preview::wrap(lines, usize::from(area.width));
        let height = usize::from(area.height - 2);
        self.scroll = self.scroll.min(wrapped.len().saturating_sub(height));
        frame.render_widget(Clear, area);
        frame.render_widget(Paragraph::new("RUN COMPOSER · F6 / Esc close"), area);
        frame.render_widget(
            Paragraph::new(wrapped[self.scroll..].join("\n")),
            Rect::new(area.x, area.y + 1, area.width, area.height - 2),
        );
        frame.render_widget(
            Paragraph::new("PgUp/PgDn scroll · Tab field · Enter on Confirm"),
            Rect::new(area.x, area.bottom() - 1, area.width, 1),
        );
    }
    fn lines(
        &mut self,
        service: &QuoteService,
        request: &QuoteRequest,
        wallet: Option<&Wallet>,
    ) -> Vec<String> {
        let mut rows = self.draft.rows(self.field);
        if let Some(status) = &self.status {
            rows.push(status.clone());
        }
        match self.quote(service, request) {
            Ok(quote) => {
                self.shown = serde_json::to_string(&quote).ok();
                rows.extend(preview::rows(&quote, request));
                rows.extend(owner_rows(wallet, request, &quote));
            }
            Err(error) => {
                self.shown = None;
                rows.push(format!("Cannot confirm: {error}"));
            }
        }
        rows
    }
}
fn valid_key(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press
        && (key.modifiers.is_empty()
            || key.code == KeyCode::BackTab && key.modifiers == KeyModifiers::SHIFT)
}
fn scroll(current: usize, code: KeyCode) -> usize {
    match code {
        KeyCode::Down => current.saturating_add(1),
        KeyCode::Up => current.saturating_sub(1),
        KeyCode::PageDown => current.saturating_add(8),
        KeyCode::PageUp => current.saturating_sub(8),
        KeyCode::Home => 0,
        KeyCode::End => usize::MAX,
        _ => current,
    }
}

fn owner_rows(wallet: Option<&Wallet>, request: &QuoteRequest, quote: &RunQuote) -> Vec<String> {
    match wallet {
        Some(wallet) => context::rows(wallet, request, quote),
        None => vec![
            "Live house context unavailable: detached composer".into(),
            "No funds reserved; host must reprice and preflight before acceptance".into(),
        ],
    }
}
