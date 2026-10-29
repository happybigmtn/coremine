//! Original card geometry. Every mark and qualification uses public numbers.
use super::{app::App, rules::line_cells};
use crate::presentation::{money, panel, text, FELT, FELT_LIGHT, GOLD, GREEN, MUTED, WHITE};
use ratatui::{
    layout::{Alignment, Rect},
    style::{Color, Style},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub(super) fn line_name(line: usize) -> String {
    match line {
        0..=4 => format!("R{}", line + 1),
        5..=9 => format!("C{}", line - 4),
        10 => "DLR".into(),
        _ => "DRL".into(),
    }
}

pub(super) fn qualification(a: &App, index: usize) -> Vec<(u8, u16)> {
    let Some(card) = a.display_cards().get(index) else {
        return vec![];
    };
    let lines = card.lines(&a.public_balls());
    a.round
        .as_ref()
        .into_iter()
        .flat_map(|r| 0..r.megas.len())
        .filter_map(|i| match a.public_mega(i) {
            (Some(number), Some(multiplier))
                if lines.iter().any(|line| {
                    line_cells(*line)
                        .iter()
                        .any(|cell| card.numbers[*cell] == number)
                }) =>
            {
                Some((number, multiplier))
            }
            _ => None,
        })
        .collect()
}

pub(super) fn render_card(f: &mut Frame, a: &mut App, area: Rect) {
    let cards = a.display_cards();
    let selected = a.selected.min(cards.len().saturating_sub(1));
    let stake = a
        .round
        .as_ref()
        .filter(|_| a.cards.is_empty())
        .map_or(super::rules::STAKES[a.chip], |r| r.stake_cents);
    let title = format!(
        "CARD {}/{} · STAKE {}",
        if cards.is_empty() { 0 } else { selected + 1 },
        cards.len(),
        money(stake)
    );
    let block = panel(&title);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let Some(card) = cards.get(selected) else {
        f.render_widget(text("b · choose a card bundle then Enter", GOLD), inner);
        a.effect_area = Rect::default();
        return;
    };
    let balls = a.public_balls();
    let completed = card.lines(&balls);
    let qualified = qualification(a, selected);
    let large = inner.height >= 16 && inner.width >= 40;
    let cell_width = (inner.width / 5).min(if large { 10 } else { 7 });
    let cell_height = if large { 3 } else { 1 };
    let origin_x = inner.x + (inner.width.saturating_sub(cell_width * 5)) / 2;
    let mut impact = Rect::default();
    for col in 0..5 {
        for row in 0..5 {
            let index = col * 5 + row;
            let n = card.numbers[index];
            let hit = n == 0 || balls.contains(&n);
            let on_line = completed
                .iter()
                .any(|line| line_cells(*line).contains(&index));
            let mega = qualified.iter().find(|(number, _)| *number == n);
            let rect = Rect::new(
                origin_x + col as u16 * cell_width,
                inner.y + row as u16 * cell_height,
                cell_width,
                cell_height,
            );
            render_cell(
                f,
                rect,
                n,
                hit,
                on_line,
                mega.map(|(_, multiplier)| *multiplier),
            );
            if a.drawing && balls.last() == Some(&n) {
                impact = rect;
            }
        }
    }
    if inner.height > cell_height * 5 {
        f.render_widget(
            text(
                format!("{} completed lines · ←/→ select card", completed.len()),
                MUTED,
            ),
            Rect::new(inner.x, inner.y + cell_height * 5, inner.width, 1),
        );
    }
    a.effect_area = impact;
}

fn render_cell(
    f: &mut Frame,
    rect: Rect,
    number: u8,
    hit: bool,
    on_line: bool,
    multiplier: Option<u16>,
) {
    let qualified = multiplier.is_some();
    let label = if number == 0 {
        "★".into()
    } else if let Some(multiplier) = multiplier {
        format!("{number:02}×{multiplier}")
    } else {
        format!("{number:02}{}", if hit { "•" } else { " " })
    };
    let style = Style::default()
        .fg(if qualified || on_line {
            GOLD
        } else if hit {
            GREEN
        } else {
            WHITE
        })
        .bg(if qualified {
            Color::Rgb(25, 61, 104)
        } else if on_line {
            FELT_LIGHT
        } else {
            FELT
        });
    let widget = Paragraph::new(label)
        .alignment(Alignment::Center)
        .style(style);
    if rect.height > 1 {
        f.render_widget(
            widget.block(Block::default().borders(Borders::ALL).style(style)),
            rect,
        );
    } else {
        f.render_widget(widget, rect);
    }
}
