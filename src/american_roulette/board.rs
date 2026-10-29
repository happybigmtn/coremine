//! Original American table graphics, anchored to the own wager topology.
use super::{
    app::App,
    grid::betting_anchor,
    rules::{Bet, Pocket},
    ui::{compact_stake, outside, target_badge},
};
use crate::presentation::{panel, text, GOLD, WHITE};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Paragraph},
    Frame,
};

// Own palette translates the observed American red felt and dark/red pockets.
pub(super) const TABLE: Color = Color::Rgb(99, 31, 29);
pub(super) const FOCUS: Color = Color::Rgb(143, 84, 40);
const GRID_LINE: Color = Color::Rgb(226, 213, 195);
const POCKET_RED: Color = Color::Rgb(151, 40, 35);
const POCKET_BLACK: Color = Color::Rgb(32, 23, 20);
const POCKET_ZERO: Color = Color::Rgb(26, 92, 75);

struct Geometry {
    inner: Rect,
    grid_x: u16,
    pitch_x: u16,
    pitch_y: u16,
}
impl Geometry {
    fn new(inner: Rect) -> Self {
        let zero_width = if inner.width >= 100 { 6 } else { 4 };
        let column_width = if inner.width >= 100 { 7 } else { 4 };
        Self {
            inner,
            grid_x: inner.x + zero_width + 1,
            pitch_x: (inner.width.saturating_sub(zero_width + column_width + 2) / 12).max(4),
            pitch_y: (inner.height.saturating_sub(2) / 3).max(2),
        }
    }
    fn bottom(&self) -> u16 {
        self.inner.y + 3 * self.pitch_y - 1
    }
    fn end(&self) -> u16 {
        self.grid_x + 12 * self.pitch_x
    }
    fn boundary(&self, x: i16, y: i16) -> Rect {
        let px = match x {
            0 => self.inner.x + (self.grid_x - self.inner.x - 1) / 2,
            1 => self.grid_x,
            _ if x % 2 == 0 => self.grid_x + ((x - 2) / 2) as u16 * self.pitch_x + self.pitch_x / 2,
            _ => self.grid_x + ((x - 1) / 2) as u16 * self.pitch_x,
        };
        let py = if y == 5 {
            self.bottom()
        } else if y % 2 == 0 {
            self.inner.y + (y / 2) as u16 * self.pitch_y + (self.pitch_y - 1) / 2
        } else {
            self.inner.y + ((y + 1) / 2) as u16 * self.pitch_y - 1
        };
        Rect::new(px, py, 1, 1)
    }
}

pub(super) fn render(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = panel("AMERICAN TABLE / CENTERS · EDGES · CORNERS");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Block::default().style(Style::default().bg(TABLE)), inner);
    let geometry = Geometry::new(inner);
    lines(frame, &geometry);
    numbers(frame, app, &geometry);
    outside_targets(frame, app, &geometry);
    boundaries(frame, app, &geometry);
}

fn lines(frame: &mut Frame, g: &Geometry) {
    for col in 0..=12 {
        let x = g.grid_x + col * g.pitch_x;
        for y in g.inner.y..=g.bottom() {
            frame.render_widget(text("│", GRID_LINE), Rect::new(x, y, 1, 1));
        }
    }
    for row in 0..3 {
        let y = g.inner.y + (row + 1) * g.pitch_y - 1;
        frame.render_widget(
            text("─".repeat(usize::from(12 * g.pitch_x + 1)), GRID_LINE),
            Rect::new(g.grid_x, y, 12 * g.pitch_x + 1, 1),
        );
        for col in 0..=12 {
            frame.render_widget(
                text(if row == 2 { "┴" } else { "┼" }, GRID_LINE),
                Rect::new(g.grid_x + col * g.pitch_x, y, 1, 1),
            );
        }
    }
}

fn numbers(frame: &mut Frame, app: &mut App, g: &Geometry) {
    let width = g.grid_x - g.inner.x - 1;
    for (number, row) in [(Pocket::DoubleZero, 0), (Pocket::Number(0), 2)] {
        number_cell(
            frame,
            app,
            number,
            Rect::new(g.inner.x, g.inner.y + row * g.pitch_y, width, g.pitch_y - 1),
        );
    }
    for col in 0..12 {
        for row in 0..3 {
            number_cell(
                frame,
                app,
                Pocket::Number((col * 3 + 3 - row) as u8),
                Rect::new(
                    g.grid_x + col * g.pitch_x + 1,
                    g.inner.y + row * g.pitch_y,
                    g.pitch_x - 1,
                    g.pitch_y - 1,
                ),
            );
        }
    }
}

fn number_cell(frame: &mut Frame, app: &mut App, number: Pocket, area: Rect) {
    let bet = Bet::Straight(number);
    let selected = app.selected == bet
        || app.selected_neighbours.is_some() && app.selected_numbers().contains(&number);
    let badge = target_badge(app, bet);
    let color = if selected { GOLD } else { WHITE };
    let background = if selected {
        FOCUS
    } else if number.zero() {
        POCKET_ZERO
    } else if number.red() {
        POCKET_RED
    } else {
        POCKET_BLACK
    };
    let label = match number {
        Pocket::DoubleZero => "00".into(),
        Pocket::Number(0) => "0".into(),
        Pocket::Number(n) => format!("{n:02}"),
    };
    let mut lines = vec![Line::from(vec![
        Span::styled(label, Style::default().fg(color).bold()),
        Span::styled(
            if area.height == 1 {
                badge.map_or("", |b| b.0)
            } else {
                ""
            },
            Style::default().fg(badge.map_or(GOLD, |b| b.2)),
        ),
    ])];
    if area.height > 1 {
        lines.push(
            Line::from(badge.map_or(String::new(), |(marker, amount, _)| {
                let value = format!("{marker}{}", compact_stake(amount));
                if value.chars().count() <= usize::from(area.width) {
                    value
                } else {
                    marker.into()
                }
            }))
            .fg(badge.map_or(GOLD, |b| b.2)),
        );
    }
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(background)),
        area,
    );
    app.hits.push((area, bet));
}

fn outside_targets(frame: &mut Frame, app: &mut App, g: &Geometry) {
    for row in 0..3 {
        let x = g.end() + 1;
        outside(
            frame,
            app,
            Bet::Column((3 - row) as u8),
            Rect::new(
                x,
                g.inner.y + row * g.pitch_y,
                g.inner.right().saturating_sub(x),
                // The free row beside each number-row boundary preserves a
                // complete amount below co1/co2/co3 when one line is too short.
                g.pitch_y,
            ),
        );
    }
    for i in 0..3 {
        outside(
            frame,
            app,
            Bet::Dozen((i + 1) as u8),
            Rect::new(
                g.grid_x + i * 4 * g.pitch_x,
                g.bottom() + 1,
                4 * g.pitch_x,
                1,
            ),
        );
    }
    let regions = Layout::horizontal([Constraint::Ratio(1, 6); 6]).split(Rect::new(
        g.inner.x,
        g.bottom() + 2,
        g.inner.width,
        1,
    ));
    for (bet, rect) in [
        Bet::Low,
        Bet::Even,
        Bet::Red,
        Bet::Black,
        Bet::Odd,
        Bet::High,
    ]
    .into_iter()
    .zip(regions.iter())
    {
        outside(frame, app, bet, *rect);
    }
}

fn boundaries(frame: &mut Frame, app: &mut App, g: &Geometry) {
    let mut hits = Vec::new();
    for bet in Bet::roster() {
        if let Bet::Straight(_)
        | Bet::Column(_)
        | Bet::Dozen(_)
        | Bet::Low
        | Bet::Even
        | Bet::Red
        | Bet::Black
        | Bet::Odd
        | Bet::High = bet
        {
            continue;
        }
        let Some((x, y)) = betting_anchor(bet) else {
            continue;
        };
        let rect = g.boundary(x, y);
        let badge = target_badge(app, bet);
        if let Some((marker, amount, color)) = badge {
            let (label, label_area) = boundary_label(g, x, y, marker, amount);
            let style = if app.selected == bet {
                Style::default().bg(FOCUS)
            } else {
                Style::default()
            };
            frame.render_widget(text(label, color).style(style), label_area);
        } else if app.selected == bet {
            frame.render_widget(text("◆", GOLD).bg(FOCUS), rect);
        }
        hits.push((rect, bet));
    }
    hits.append(&mut app.hits);
    app.hits = hits;
}

/// Only use spare cells up to the next boundary anchor. A complete amount or
/// just its marker is shown; a clipped prefix must never imply another stake.
fn boundary_label(g: &Geometry, x: i16, y: i16, marker: &str, amount: i64) -> (String, Rect) {
    let mut rect = g.boundary(x, y);
    if g.pitch_y < 5 || x <= 1 {
        return (marker.into(), rect);
    }
    let available = if y % 2 == 0 {
        // Number labels and straight amounts occupy the first two cell rows;
        // these vertical splits are on a later, otherwise empty row.
        g.pitch_x
    } else if x % 2 == 0 {
        g.pitch_x - g.pitch_x / 2
    } else {
        g.pitch_x / 2
    };
    let label = format!("{marker}{}", compact_stake(amount));
    if label.chars().count() <= usize::from(available) {
        rect.width = label.chars().count() as u16;
        (label, rect)
    } else {
        (marker.into(), rect)
    }
}
