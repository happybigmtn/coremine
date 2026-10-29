use super::{AccountSection, AccountSnapshot};
use crate::economy::units::{AccountId, Cents, Seq, Tranche};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::{
    layout::Rect,
    widgets::{Block, Clear, Paragraph},
    Frame,
};
#[path = "holdings.rs"]
mod holdings;

/// Explicit text fallback preferences; the component has no animation clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct Accessibility {
    pub monochrome: bool,
    pub screen_reader: bool,
    pub reduced_motion: bool,
}

/// The host revalidates and executes these commands; this component never writes money.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountIntent {
    ClaimDistributions {
        account: AccountId,
        amount: Cents,
        seq: Option<Seq>,
    },
    PullQueue {
        account: AccountId,
        tranche: Tranche,
        seq: Option<Seq>,
    },
}

/// Modal state only; the host keeps economic time running while this is open.
#[derive(Default)]
pub struct AccountPanel {
    open: bool,
    section: AccountSection,
    scroll: u16,
    accessibility: Accessibility,
    force_text: bool,
}

impl AccountPanel {
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn set_accessibility(&mut self, accessibility: Accessibility) {
        self.accessibility = accessibility;
    }

    pub fn key(&mut self, key: KeyEvent, snapshot: &AccountSnapshot) -> Option<AccountIntent> {
        if !pressed(key) {
            return None;
        }
        match key.code {
            KeyCode::F(2) => {
                self.open = !self.open;
                return None;
            }
            KeyCode::Esc => {
                self.open = false;
                return None;
            }
            _ => {}
        }
        if self.open {
            return self.open_key(key.code, snapshot);
        }
        None
    }

    fn open_key(&mut self, code: KeyCode, snapshot: &AccountSnapshot) -> Option<AccountIntent> {
        match code {
            KeyCode::Char('c') => return self.claim(snapshot),
            KeyCode::Char('t') => self.force_text = !self.force_text,
            KeyCode::Tab | KeyCode::Right => self.select(self.section.next()),
            KeyCode::Char(digit) => {
                if let Some(section) = AccountSection::digit(digit) {
                    self.select(section);
                }
            }
            _ => self.scroll_key(code),
        }
        None
    }

    fn select(&mut self, section: AccountSection) {
        self.section = section;
        self.scroll = 0;
    }

    fn scroll_key(&mut self, code: KeyCode) {
        self.scroll = match code {
            KeyCode::Down => self.scroll.saturating_add(1),
            KeyCode::Up => self.scroll.saturating_sub(1),
            KeyCode::PageDown => self.scroll.saturating_add(10),
            KeyCode::PageUp => self.scroll.saturating_sub(10),
            KeyCode::Home => 0,
            KeyCode::End => u16::MAX,
            _ => self.scroll,
        };
    }

    fn claim(&self, snapshot: &AccountSnapshot) -> Option<AccountIntent> {
        if self.section == AccountSection::Queue {
            return snapshot
                .queue
                .entries
                .iter()
                .find(|entry| entry.claimable.0 > 0)
                .map(|entry| AccountIntent::PullQueue {
                    account: snapshot.account,
                    tranche: entry.tranche,
                    seq: snapshot.edge.seq,
                });
        }
        distribution_claim(snapshot)
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, snapshot: &AccountSnapshot) {
        self.render_supported(frame, area, snapshot);
    }

    /// Reports a visible account view only at the native minimum of 64×22 cells.
    pub(crate) fn render_supported(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        snapshot: &AccountSnapshot,
    ) -> bool {
        if !self.open {
            return false;
        }
        if area.width < 64 || area.height < 22 {
            frame.render_widget(
                Paragraph::new("Resize to at least 64×22 for account view"),
                area,
            );
            return false;
        }
        frame.render_widget(Clear, area);
        frame.render_widget(Block::default().style(super::style()), area);
        let heading = format!("ACCOUNT · {} · F2 / Esc close", self.section.title());
        frame.render_widget(
            Paragraph::new(heading),
            Rect::new(area.x, area.y, area.width, 1),
        );
        frame.render_widget(
            Paragraph::new(
                "1 Holdings · 2 Split · 3 Returns · 4 Queue\n5 Disclosures · 6 History · Tab next",
            ),
            Rect::new(area.x, area.y + 1, area.width, 2),
        );
        let body = Rect::new(area.x, area.y + 3, area.width, area.height - 4);
        if self.chart_visible(body.width) {
            super::chart::render(frame, body, snapshot);
        } else {
            self.render_text(frame, body, snapshot);
        }
        frame.render_widget(
            Paragraph::new("↑↓ / PgUp PgDn scroll · c claim to COREMINE"),
            Rect::new(area.x, area.bottom() - 1, area.width, 1),
        );
        true
    }

    fn chart_visible(&self, width: u16) -> bool {
        self.section == AccountSection::History
            && width >= 100
            && !self.accessibility.monochrome
            && !self.accessibility.screen_reader
            && !self.force_text
    }

    fn render_text(&mut self, frame: &mut Frame, body: Rect, snapshot: &AccountSnapshot) {
        let lines = wrapped(&self.text(snapshot), body.width);
        let maximum = lines.len().saturating_sub(usize::from(body.height));
        self.scroll = self.scroll.min(u16::try_from(maximum).unwrap_or(u16::MAX));
        frame.render_widget(
            Paragraph::new(lines.join("\n")).scroll((self.scroll, 0)),
            body,
        );
    }

    fn text(&self, snapshot: &AccountSnapshot) -> String {
        match self.section {
            AccountSection::Holdings => holdings::text(snapshot),
            AccountSection::Queue => super::queue::text(snapshot),
            AccountSection::Split => super::split::text(snapshot),
            AccountSection::Returns => super::returns::text(snapshot),
            AccountSection::Disclosures => super::disclosures::TEXT.into(),
            AccountSection::History => super::history::text(snapshot),
        }
    }
}

fn pressed(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press && key.modifiers.is_empty()
}

fn wrapped(text: &str, width: u16) -> Vec<String> {
    text.lines()
        .flat_map(|line| wrap_line(line, width))
        .collect()
}

fn wrap_line(line: &str, width: u16) -> Vec<String> {
    let mut rows = Vec::new();
    let mut current = String::new();
    for word in line
        .split_whitespace()
        .flat_map(|word| split_token(word, width))
    {
        let joined = if current.is_empty() {
            word.clone()
        } else {
            format!("{current} {word}")
        };
        if ratatui::text::Line::from(joined.as_str()).width() > usize::from(width)
            && !current.is_empty()
        {
            rows.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(&word);
    }
    rows.push(current);
    rows
}

// Exact fractions can exceed the compact panel width. Break at character boundaries;
// never discard a numerator/denominator digit or replace the value with an approximation.
fn split_token(word: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.max(1));
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut used = 0;
    for character in word.chars() {
        let cells = ratatui::text::Line::from(character.to_string()).width();
        if used + cells > width && !current.is_empty() {
            rows.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(character);
        used += cells;
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

fn distribution_claim(snapshot: &AccountSnapshot) -> Option<AccountIntent> {
    (snapshot.edge.claimable.0 > 0).then_some(AccountIntent::ClaimDistributions {
        account: snapshot.account,
        amount: snapshot.edge.claimable,
        seq: snapshot.edge.seq,
    })
}
