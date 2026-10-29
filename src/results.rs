//! Read-only projections of game-owned settled wagers. No payout authority.
use crate::presentation::{money, panel, text, GOLD, GREEN, MUTED, RED, WHITE};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use ratatui::{layout::Rect, widgets::Clear, Frame};
use std::{collections::BTreeMap, time::Duration};
use tachyonfx::{fx, Effect, Interpolation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompletedMeta {
    pub sequence: u64,
    pub round: u64,
    pub balance_after: i64,
}

/// Historical available balances around the original credit, supplied by its owner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreditBalances {
    pub before_credit: i64,
    pub after_credit: i64,
}
impl CreditBalances {
    fn legacy(meta: CompletedMeta, rows: &[ResultRow]) -> Self {
        Self {
            before_credit: meta.balance_after - rows.iter().map(|row| row.gross).sum::<i64>(),
            after_credit: meta.balance_after,
        }
    }
}
impl CompletedMeta {
    pub fn next(previous: Option<Self>, round: u64, balance_after: i64) -> Self {
        Self {
            sequence: previous.map_or(1, |p| p.sequence + 1),
            round,
            balance_after,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultKind {
    Win,
    Loss,
    Return,
    HalfReturn,
}
impl ResultKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Win => "WIN",
            Self::Loss => "LOSS",
            Self::Return => "RETURN",
            Self::HalfReturn => "HALF RETURN",
        }
    }
    fn color(self) -> ratatui::style::Color {
        match self {
            Self::Win => GREEN,
            Self::Loss => MUTED,
            Self::Return => GOLD,
            Self::HalfReturn => RED,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultRow {
    pub label: String,
    pub stake: i64,
    pub fee: i64,
    pub gross: i64,
    pub net: i64,
    pub kind: ResultKind,
    pub matched_multiplier: Option<i64>,
}
impl ResultRow {
    pub fn compact(&self) -> String {
        format!(
            "LAST {} {} {}",
            self.kind.label(),
            money(self.gross),
            signed(self.net)
        )
    }
    pub fn compact_for_width(&self, width: usize) -> String {
        let full = self.compact();
        if full.len() <= width {
            full
        } else {
            format!("LAST {} · v", self.kind.label())
        }
    }
}
pub fn signed(value: i64) -> String {
    format!("{}{}", if value >= 0 { "+" } else { "" }, money(value))
}

#[derive(Default)]
pub struct ResultView {
    pub open: bool,
    pub selected: usize,
    seen: BTreeMap<usize, u64>,
    owner: Option<usize>,
    effects: BTreeMap<usize, Effect>,
}
impl ResultView {
    pub fn open(&mut self) {
        self.open = true;
        self.selected = 0;
    }
    /// While open, every input is consumed; the view never invokes a wager.
    pub fn handle(&mut self, key: KeyEvent, count: usize) -> bool {
        if !self.open {
            return false;
        }
        if key.kind == KeyEventKind::Release {
            return true;
        }
        let key = crate::navigation::normalize_navigation_key(key);
        match key.code {
            KeyCode::Esc => self.open = false,
            KeyCode::Char('v') if key.kind != KeyEventKind::Repeat => self.open = false,
            KeyCode::Up | KeyCode::Left => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Right => {
                self.selected = (self.selected + 1).min(count.saturating_sub(1))
            }
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = count.saturating_sub(1),
            _ => {}
        }
        true
    }
    pub fn clear_effects(&mut self) {
        self.effects.clear();
    }
    pub fn observe(
        &mut self,
        owner: usize,
        meta: Option<CompletedMeta>,
        rows: &[ResultRow],
        reduced: bool,
    ) {
        if self.owner != Some(owner) {
            self.effects.clear();
            self.owner = Some(owner);
        }
        if let Some(meta) = meta.filter(|m| self.seen.get(&owner) != Some(&m.sequence)) {
            self.effects.clear();
            self.seen.insert(owner, meta.sequence);
            if !reduced {
                for (i, _) in rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.kind != ResultKind::Loss)
                {
                    self.effects
                        .insert(i, fx::fade_from_fg(GOLD, (350, Interpolation::SineOut)));
                }
            }
        }
        if reduced {
            self.effects.clear();
        }
        self.selected = self.selected.min(rows.len().saturating_sub(1));
    }
    /// Cues follow rendered receipt cells, independent of the next live book.
    pub fn process(&mut self, frame: &mut Frame, elapsed: Duration, areas: &[(usize, Rect)]) {
        self.effects.retain(|index, effect| {
            if let Some((_, rect)) = areas.iter().find(|(i, _)| i == index) {
                effect.process(elapsed.into(), frame.buffer_mut(), *rect);
            } else {
                // Invisible rows still age out; they must not flash on a later scroll.
                effect.process(elapsed.into(), frame.buffer_mut(), Rect::default());
            }
            effect.running()
        });
    }
}

/// Draw a summary or complete receipt. Values are projected, never settled here.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    meta: CompletedMeta,
    rows: &[ResultRow],
    selected: Option<usize>,
    context: &str,
) -> Vec<(usize, Rect)> {
    render_with_balances(
        frame,
        area,
        meta,
        rows,
        selected,
        context,
        CreditBalances::legacy(meta, rows),
    )
}

/// Draws an owner-projected receipt with its actual original available balances.
pub fn render_with_balances(
    frame: &mut Frame,
    area: Rect,
    meta: CompletedMeta,
    rows: &[ResultRow],
    selected: Option<usize>,
    context: &str,
    balances: CreditBalances,
) -> Vec<(usize, Rect)> {
    let title = format!(
        "{context} · LAST COMPLETED · R{} · v {}",
        meta.round,
        if selected.is_some() {
            "close"
        } else {
            "details"
        }
    );
    let block = panel(&title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 {
        return vec![];
    }
    let full = selected.is_some();
    let values: Vec<_> = rows
        .iter()
        .map(|r| {
            [
                r.label.clone(),
                r.kind.label().into(),
                money(r.stake),
                money(r.fee),
                money(r.gross),
                signed(r.net),
            ]
        })
        .collect();
    let headers = ["Target", "Result", "Stake", "Fee", "Return", "Net"];
    let totals = [
        "TOTAL".into(),
        "".into(),
        money(rows.iter().map(|r| r.stake).sum()),
        money(rows.iter().map(|r| r.fee).sum()),
        money(rows.iter().map(|r| r.gross).sum()),
        signed(rows.iter().map(|r| r.net).sum()),
    ];
    let widths: Vec<usize> = (0..6)
        .map(|i| {
            values
                .iter()
                .map(|v| v[i].len())
                .chain([headers[i].len(), totals[i].len()])
                .max()
                .unwrap()
        })
        .collect();
    let complete_columns = widths.iter().sum::<usize>() + 7 <= inner.width as usize;
    let columns: &[usize] = if complete_columns {
        &[0, 1, 2, 3, 4, 5]
    } else {
        &[0, 1, 4, 5]
    };
    let format_row = |v: &[String; 6], mark: &str| {
        format!(
            "{mark}{}",
            columns
                .iter()
                .map(|i| format!("{:<width$}", v[*i], width = widths[*i]))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    let capacity = usize::from(inner.height.saturating_sub(if full { 8 } else { 5 }));
    let start = selected
        .unwrap_or(0)
        .saturating_sub(capacity.saturating_sub(1))
        .min(rows.len().saturating_sub(capacity));
    let mut y = inner.y;
    let mut line = |frame: &mut Frame, value: String, color| {
        if y < inner.bottom() {
            frame.render_widget(text(value, color), Rect::new(inner.x, y, inner.width, 1));
        }
        y += 1;
    };
    line(frame, format_row(&headers.map(String::from), "  "), MUTED);
    let mut areas = vec![];
    for (i, row) in rows.iter().enumerate().skip(start).take(capacity) {
        let rect = Rect::new(inner.x, inner.y + 1 + (i - start) as u16, inner.width, 1);
        line(
            frame,
            format_row(&values[i], if selected == Some(i) { "› " } else { "  " }),
            row.kind.color(),
        );
        areas.push((i, rect));
    }
    if rows.is_empty() {
        line(frame, "FREE HAND · no wagers".into(), MUTED);
    }
    line(frame, format_row(&totals, "  "), WHITE);
    line(
        frame,
        format!("Balance before credit {}", money(balances.before_credit)),
        MUTED,
    );
    line(
        frame,
        format!(
            "Balance after R{} {}",
            meta.round,
            money(balances.after_credit)
        ),
        WHITE,
    );
    if full {
        if let Some(row) = rows.get(selected.unwrap_or(0)) {
            line(
                frame,
                format!(
                    "{} · {}{}",
                    row.label,
                    row.kind.label(),
                    row.matched_multiplier
                        .map_or(String::new(), |m| format!(" · matched {m}×"))
                ),
                GOLD,
            );
            line(
                frame,
                format!(
                    "Stake {} · Upfront fee {}",
                    money(row.stake),
                    money(row.fee)
                ),
                WHITE,
            );
            line(
                frame,
                format!("Returned {} · Net {}", money(row.gross), signed(row.net)),
                WHITE,
            );
        }
        line(
            frame,
            "hjkl / ↑↓ Home/End details · Esc/v close · read-only".into(),
            MUTED,
        );
    }
    areas
}

pub fn render_overlay(
    frame: &mut Frame,
    meta: Option<CompletedMeta>,
    rows: &[ResultRow],
    selected: usize,
    context: &str,
) {
    let balances = meta.map_or_else(CreditBalances::default, |meta| {
        CreditBalances::legacy(meta, rows)
    });
    render_overlay_with_balances(frame, meta, rows, selected, context, balances);
}

/// Opens the same read-only overlay using balances from the original settlement.
pub fn render_overlay_with_balances(
    frame: &mut Frame,
    meta: Option<CompletedMeta>,
    rows: &[ResultRow],
    selected: usize,
    context: &str,
    balances: CreditBalances,
) {
    let area = frame.area();
    // Preserve each game's explicit resize guidance below the supported layout.
    if area.width < 64 || area.height < 22 {
        return;
    }
    let rect = Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    );
    frame.render_widget(Clear, rect);
    if let Some(meta) = meta {
        render_with_balances(frame, rect, meta, rows, Some(selected), context, balances);
    } else {
        frame.render_widget(
            text("No completed hand yet · Esc/v close", MUTED)
                .block(panel(&format!("{context} · LAST COMPLETED"))),
            rect,
        );
    }
}
