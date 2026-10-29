//! The F5 modal owns only focus and scroll position, never financial state.
use super::QuoteRows;
use crate::{
    economy::{
        adapter::{PreviewError, Wallet},
        hash::Digest,
        quote::{types::Quote, validate::ValidateBook},
        units::{EventId, Seq},
    },
    presentation::{panel, GOLD, PANEL, WHITE},
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::{
    style::Style,
    text::Line,
    widgets::{Clear, Paragraph, Wrap},
    Frame,
};

#[derive(Default)]
pub struct Inspector {
    open: bool,
    scroll: u16,
    cached: Option<Cached>,
}

struct Cached {
    quote: Digest,
    head: Option<(Seq, EventId)>,
    rows: QuoteRows,
}

impl Inspector {
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Returns true only when the quote modal owns this input.
    pub fn handle(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return self.open;
        }
        if key.code == KeyCode::F(5) {
            self.toggle(key);
            return true;
        }
        if !self.open {
            return false;
        }
        match key.code {
            KeyCode::Esc => self.open = false,
            KeyCode::Down | KeyCode::PageDown => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Up | KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(1),
            _ => {}
        }
        true
    }

    fn toggle(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Press && key.modifiers.is_empty() {
            self.open = !self.open;
            self.scroll = 0;
        }
    }

    pub fn render(&self, frame: &mut Frame, rows: &QuoteRows) {
        let area = frame.area();
        frame.render_widget(Clear, area);
        let block = panel("PRE-COMMIT QUOTE · F5 / Esc closes");
        let inner = block.inner(area);
        frame.render_widget(block.style(Style::default().bg(PANEL).fg(GOLD)), area);
        frame.render_widget(
            Paragraph::new(
                rows.details
                    .iter()
                    .map(|row| Line::from(row.as_str()))
                    .collect::<Vec<_>>(),
            )
            .style(Style::default().fg(WHITE).bg(PANEL))
            .wrap(Wrap { trim: false })
            .scroll((self.scroll, 0)),
            inner,
        );
    }

    /// Limits are cached only while both the sealed quote and journal head are unchanged.
    pub fn render_table(
        &mut self,
        frame: &mut Frame,
        preview: &Result<Quote, PreviewError>,
        wallet: Option<&Wallet>,
        rules: &dyn ValidateBook,
    ) {
        self.render_with(frame, preview, wallet, |quote| {
            wallet.map_or_else(Vec::new, |wallet| super::limits::rows(quote, wallet, rules))
        });
    }

    /// Craps retains its accepted contracts' draw key when reading capacity.
    pub fn render_seat(
        &mut self,
        frame: &mut Frame,
        preview: &Result<Quote, PreviewError>,
        seat: Option<&crate::craps::economy::Seat>,
    ) {
        self.render_with(
            frame,
            preview,
            seat.map(crate::craps::economy::Seat::wallet),
            |quote| seat.map_or_else(Vec::new, |seat| super::limits::seat_rows(quote, seat)),
        );
    }

    /// Each Craps commitment keeps its real quote and limit context in the full view.
    pub fn render_books(
        &self,
        frame: &mut Frame,
        preview: &Result<Vec<Quote>, PreviewError>,
        seat: Option<&crate::craps::economy::Seat>,
        refusal: Option<String>,
    ) {
        let first = preview.as_ref().ok().and_then(|quotes| quotes.first());
        let mut rows = first.map_or_else(
            || {
                QuoteRows::new(
                    &Err(PreviewError::Detached),
                    seat.map(crate::craps::economy::Seat::wallet),
                )
            },
            |quote| {
                QuoteRows::new(
                    &Ok(quote.clone()),
                    seat.map(crate::craps::economy::Seat::wallet),
                )
            },
        );
        rows.details = vec![super::books::text(preview)];
        match preview {
            Ok(quotes) => {
                for (index, quote) in quotes.iter().enumerate() {
                    rows.details
                        .push(format!("Commitment {} · quote {}", index + 1, quote.id));
                    rows.details.extend(super::terms::details(
                        quote,
                        seat.map(crate::craps::economy::Seat::wallet),
                    ));
                    rows.details.extend(super::disclosures::all(
                        quote,
                        seat.map(crate::craps::economy::Seat::wallet),
                    ));
                    if let Some(seat) = seat {
                        rows.details.extend(super::limits::seat_rows(quote, seat));
                    }
                }
            }
            Err(error) => rows.details.push(error.to_string()),
        }
        if let Some(refusal) = refusal {
            rows.details.insert(1, refusal);
        }
        self.render(frame, &rows);
    }

    fn render_with(
        &mut self,
        frame: &mut Frame,
        preview: &Result<Quote, PreviewError>,
        wallet: Option<&Wallet>,
        limits: impl FnOnce(&Quote) -> Vec<String>,
    ) {
        let (Ok(quote), Some(wallet)) = (preview, wallet) else {
            self.render(frame, &QuoteRows::new(preview, wallet));
            return;
        };
        let head = wallet.economy().journal().head();
        if !self
            .cached
            .as_ref()
            .is_some_and(|cached| cached.quote == quote.id && cached.head == head)
        {
            let mut rows = QuoteRows::new(preview, Some(wallet));
            rows.details.extend(limits(quote));
            self.cached = Some(Cached {
                quote: quote.id,
                head,
                rows,
            });
        }
        if let Some(cached) = &self.cached {
            self.render(frame, &cached.rows);
        }
    }
}
