//! Isolated portrait objects; geometry never authorizes a concealed identity.
use crate::{
    baccarat::rules::Card,
    dragon_tiger::{
        app::{App, DRAGON_FACE_MS, TIGER_FACE_MS},
        rules::Outcome,
    },
    presentation::{money, text, BG, GOLD, MUTED, RED, WHITE},
    rendering::CardTurnGeometry,
};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
use tachyonfx::{fx, Interpolation};

const TURN_MS: u64 = 240;
const RED_INK: Color = Color::Rgb(118, 24, 36);

fn back_width(app: &App, side: usize) -> f32 {
    if !app.busy() || app.reduced_motion {
        return 1.0;
    }
    let gate = if side == 0 {
        DRAGON_FACE_MS
    } else {
        TIGER_FACE_MS
    };
    let age = app.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    if age < gate.saturating_sub(TURN_MS) {
        1.0
    } else {
        (gate.saturating_sub(age) as f32 / TURN_MS as f32).clamp(0.0, 1.0)
    }
}

pub(super) fn render(frame: &mut Frame, app: &mut App, area: Rect) {
    let outcome = app.public_outcome();
    let new_result = outcome.is_some() && app.last_faces < 2;
    let mut faces = 0;
    for side in 0..2 {
        let column = Rect::new(
            area.x + area.width / 6 + side as u16 * (area.width / 3),
            area.y,
            area.width / 3,
            area.height,
        );
        let wins = (side == 0 && outcome == Some(Outcome::Dragon))
            || (side == 1 && outcome == Some(Outcome::Tiger));
        let tie = outcome == Some(Outcome::Tie) || outcome == Some(Outcome::SuitedTie);
        let title = format!(
            "{}{}",
            if side == 0 { "DRAGON" } else { "TIGER" },
            if wins {
                " · WINS"
            } else if tie {
                " · HALF RETURN"
            } else {
                ""
            }
        );
        let heading = Rect::new(column.x, column.y, column.width, 1);
        frame.render_widget(
            Paragraph::new(title)
                .centered()
                .style(Style::default().fg(if side == 0 && !tie { RED } else { GOLD })),
            heading,
        );
        let height = 5;
        let slot = Rect::new(column.x, column.y + 1, column.width, height);
        let Some(geometry) = CardTurnGeometry::fit(slot, 7) else {
            continue;
        };
        app.face_areas[side] = geometry.full;
        render_object(frame, app, side, geometry, wins || tie);
        caption(
            frame,
            app,
            side,
            Rect::new(column.x, geometry.full.bottom(), column.width, 1),
        );
        if app.public_card(side).is_some() {
            faces += 1;
            if faces > app.last_faces && !app.reduced_motion {
                app.effects.add_unique_effect(
                    if side == 0 {
                        "dragon-face"
                    } else {
                        "tiger-face"
                    },
                    fx::fade_from_fg(GOLD, (180, Interpolation::SineOut)).with_area(geometry.full),
                );
            }
        }
        if new_result && !app.reduced_motion && (wins || tie) {
            app.effects.add_unique_effect(
                if side == 0 {
                    "dragon-result"
                } else {
                    "tiger-result"
                },
                fx::fade_from_fg(WHITE, (500, Interpolation::SineOut)).with_area(heading),
            );
        }
    }
    app.last_faces = faces;
    if area.height >= 9 {
        render_result(
            frame,
            app,
            Rect::new(area.x, area.bottom() - 1, area.width, 1),
        );
    }
}

fn caption(frame: &mut Frame, app: &App, side: usize, area: Rect) {
    let copy = app.public_card(side).map_or_else(
        || {
            if app.dealt() {
                "FACE DOWN".into()
            } else if app.busy() {
                "WAIT · DEALING".into()
            } else {
                "READY".into()
            }
        },
        |c| {
            format!(
                "{} rank {}",
                if app.busy() { "Public" } else { "Last public" },
                c.rank
            )
        },
    );
    frame.render_widget(
        Paragraph::new(copy)
            .centered()
            .style(Style::default().fg(MUTED)),
        area,
    );
}

fn render_object(
    frame: &mut Frame,
    app: &App,
    side: usize,
    geometry: CardTurnGeometry,
    emphasis: bool,
) {
    if !app.dealt() {
        return;
    }
    if let Some(card) = app.public_card(side) {
        portrait(frame, geometry.full, Some(card), emphasis);
    } else if let Some(aperture) = geometry.aperture(back_width(app, side), geometry.full) {
        if aperture.width >= 3 {
            portrait(frame, aperture, None, false);
        } else {
            frame.render_widget(text("│\n│\n│\n│\n│\n│\n│\n│\n│\n│\n│", MUTED), aperture);
        }
    }
}

fn portrait(frame: &mut Frame, rect: Rect, card: Option<Card>, emphasis: bool) {
    let paper = if card.is_some() { WHITE } else { RED_INK };
    let ink = card.map_or(WHITE, |c| {
        if c.suit == 1 || c.suit == 2 {
            RED_INK
        } else {
            BG
        }
    });
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .style(Style::default().bg(paper))
        .border_style(Style::default().fg(if emphasis { GOLD } else { paper }));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let style = Style::default()
        .fg(ink)
        .bg(paper)
        .add_modifier(Modifier::BOLD);
    if let Some(card) = card {
        frame.render_widget(
            Paragraph::new(card.label()).style(style),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        frame.render_widget(
            Paragraph::new(card.label()).right_aligned().style(style),
            Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
        );
        frame.render_widget(
            Paragraph::new(card.label().chars().last().unwrap_or(' ').to_string())
                .centered()
                .style(style),
            Rect::new(inner.x, inner.y + inner.height / 2, inner.width, 1),
        );
    } else {
        for y in inner.y..inner.bottom() {
            frame.render_widget(
                Paragraph::new("╱╲".repeat(usize::from(inner.width.div_ceil(2)))).style(style),
                Rect::new(inner.x, y, inner.width, 1),
            );
        }
    }
}

fn render_result(frame: &mut Frame, app: &App, area: Rect) {
    let Some(outcome) = app.public_outcome() else {
        return;
    };
    let pending = app.public_pending_returns();
    let gross: i64 = pending.as_ref().map_or_else(
        || app.table.settlements.iter().map(|r| r.gross).sum(),
        |rows| rows.iter().map(|r| r.gross).sum(),
    );
    let copy = format!(
        "{:?} · Return {} · {}",
        outcome,
        money(gross),
        if pending.is_some() {
            "pending"
        } else {
            "last completed · v details"
        }
    );
    frame.render_widget(
        Paragraph::new(copy)
            .centered()
            .style(Style::default().fg(GOLD)),
        area,
    );
}
