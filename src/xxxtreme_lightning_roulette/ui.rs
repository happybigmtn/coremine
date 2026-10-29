use super::{
    app::{betting_anchor, App},
    rules::{red, Bet, CHIPS, WHEEL},
};
use crate::{
    navigation::render_popup,
    presentation::{
        money, panel, text, BG, FELT, FELT_LIGHT, GOLD, GREEN, LINE, MUTED, RED, WHITE,
    },
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    app.hits.clear();
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        frame.render_widget(
            text(
                "XXXTREME LIGHTNING ROULETTE\nResize to64×22 · F1 games · F3 themes · q quit",
                GOLD,
            ),
            area,
        );
        return;
    }
    let compact = area.height < 32 || area.width < 100;
    let rows = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(if compact { 4 } else { 7 }),
        Constraint::Length(if compact { 10 } else { 16 }),
        Constraint::Min(4),
        Constraint::Length(2),
    ])
    .split(area);
    let authority = if app.replay.is_some() {
        "CAPTURE REPLAY"
    } else {
        "LOCAL DEMO · SYNTHETIC LIGHTNING"
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(format!("XXXTREME LIGHTNING ROULETTE / {authority}"))
                .fg(GOLD)
                .bold(),
            Line::from(format!(
                "{} · On table {} · Chip {}",
                app.balance_label(),
                money(app.table.active()),
                money(CHIPS[app.chip])
            ))
            .fg(WHITE),
        ]),
        rows[0],
    );
    stage(frame, app, rows[1]);
    board(frame, app, rows[2]);
    super::ceremony::links(frame, app, rows[2]);
    information(frame, app, rows[3]);
    let controls = if compact {
        "Arrows/hjkl · Enter bet · b bets · i chips · Space spin/skip\nv book/results · V receipt · ?"
    } else {
        "Arrows/hjkl · Enter bet · b bets · i chips · Space spin/skip\nv book/results · V receipt · ? help · u undo · x clear · d double · r rebet"
    };
    frame.render_widget(text(controls, MUTED), rows[4]);
    if let Some(menu) = &app.bet_menu {
        let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            frame,
            area,
            &format!("PLACE {} / EUROPEAN BETS", app.placement_label()),
            &projected,
            &app.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
    }
    if let Some(menu) = &app.book_menu {
        render_popup(frame, area, "ACTIVE WAGER BOOK / EXACT STAKES", menu);
    }
    if let Some(menu) = &app.chip_menu {
        render_popup(frame, area, "ROULETTE CHIP", menu);
    }
    if app.help {
        guide(frame, area);
    }
}

fn guide(frame: &mut Frame, area: Rect) {
    let width = area.width.saturating_sub(4).min(90);
    let height = area.height.saturating_sub(4).min(24);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    frame.render_widget(
            text(
                "Arrows/hjkl move focus; Enter places one chip.\nCenter: Straight · edge: Split · intersection: Corner.\nCovered numbers and the next cost appear below the board.\nb, type 17, Enter bets 17; typing alone never debits.\ni chips · 1–7 select chip · Tab/Shift-Tab all bets.\nu undo · x clear · d double · r rebet · Space spin/skip.\nv book/completed results · V previous receipt.\nOnly winning straights get lightning; other bets do not.\nOrdinary straight returns 20×; lightning returns 50–2000×.\nReturns include stake. LAST means the previous round.\nYellow reveals numbers. Chain adds numbers.\nDouble adds strikes: 100 + 500 = 600×.\nSpace skips; reduced motion settles the same book once.\nLocal demo credits; generated lightning is synthetic.\n● stake/return · − lost stake · receipts are read-only.\n? reopens this guide · Esc closes.",
                WHITE,
            )
            .block(panel("ROULETTE GUIDE"))
            .wrap(Wrap { trim: true }),
            rect,
        );
}
fn stage(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = panel("WHEEL / LIGHTNING: STRAIGHTS ONLY");
    let inner = block.inner(area);
    app.result_area = inner;
    frame.render_widget(block, area);
    let number = app.public_number();
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("{}  ", app.status()), Style::default().fg(GOLD)),
            Span::styled(
                number.map_or("RESULT HIDDEN".into(), |n| {
                    format!("{} {n}", if app.busy() { "RESULT" } else { "LAST RESULT" })
                }),
                Style::default().fg(WHITE).bold(),
            ),
            Span::styled(
                if app.busy() || app.table.history.is_empty() {
                    ""
                } else {
                    " · LAST LIGHTNING"
                },
                Style::default().fg(GREEN),
            ),
        ])),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );
    if inner.height > 2 {
        super::ceremony::rack(frame, app, Rect::new(inner.x, inner.y + 1, inner.width, 3));
    }
    let detail = super::ceremony::detail(app).unwrap_or_else(|| wheel_line(app));
    frame.render_widget(
        Paragraph::new(detail),
        Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1),
    );
}

fn wheel_line(app: &App) -> Line<'static> {
    if !app.busy() && app.table.history.is_empty() {
        return Line::from("Centers: Straight · edges: Split · corners: Corner").fg(WHITE);
    }
    let cursor = app
        .public_number()
        .and_then(|n| WHEEL.iter().position(|v| *v == n))
        .unwrap_or((app.elapsed_ms() / 70) as usize % 37);
    Line::from(
        (-3_isize..=3)
            .map(|offset| {
                let n = WHEEL[(cursor as isize + offset).rem_euclid(37) as usize];
                Span::styled(
                    if offset == 0 {
                        format!("[ {n:02} ]")
                    } else {
                        format!(" {n:02} ")
                    },
                    Style::default().fg(if offset == 0 {
                        GOLD
                    } else if n == 0 {
                        GREEN
                    } else if red(n) {
                        RED
                    } else {
                        WHITE
                    }),
                )
            })
            .collect::<Vec<_>>(),
    )
}
fn board(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = panel("EUROPEAN TABLE / ARROWS MOVE · ENTER BETS");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Block::default().style(Style::default().bg(FELT)), inner);
    let roomy = inner.height >= 14;
    let pitch_y = if roomy { 4 } else { 2 };
    let zero_width = if inner.width >= 100 { 6 } else { 4 };
    let column_width = if inner.width >= 100 { 7 } else { 4 };
    let pitch_x = (inner.width.saturating_sub(zero_width + column_width + 2) / 12).max(4);
    let grid_x = inner.x + zero_width + 1;
    let grid_end = grid_x + 12 * pitch_x;
    let grid_bottom = inner.y + 3 * pitch_y - 1;
    let columns_x = grid_end + 1;
    let columns_width = inner.right().saturating_sub(columns_x);
    let cells_height = pitch_y - 1;
    let zero_rect = Rect::new(inner.x, inner.y, zero_width, 3 * pitch_y - 1);
    number_cell(frame, app, 0, zero_rect, roomy);
    let geometry = BoardGeometry {
        inner,
        pitch_x,
        pitch_y,
        grid_x,
        grid_bottom,
    };
    grid_cells(frame, app, geometry, roomy);
    for row in 0..3_u16 {
        outside(
            frame,
            app,
            Bet::Column((3 - row) as u8),
            Rect::new(
                columns_x,
                inner.y + row * pitch_y,
                columns_width,
                cells_height,
            ),
            roomy,
        );
    }
    let dozen_y = grid_bottom + 1;
    let outside_y = grid_bottom + 2;
    let dozen_width = 4 * pitch_x;
    for index in 0..3_u16 {
        outside(
            frame,
            app,
            Bet::Dozen((index + 1) as u8),
            Rect::new(grid_x + index * dozen_width, dozen_y, dozen_width, 1),
            false,
        );
    }
    for (index, bet) in [
        Bet::Low,
        Bet::Even,
        Bet::Red,
        Bet::Black,
        Bet::Odd,
        Bet::High,
    ]
    .into_iter()
    .enumerate()
    {
        outside(
            frame,
            app,
            bet,
            Rect::new(
                grid_x + index as u16 * 2 * pitch_x,
                outside_y,
                2 * pitch_x,
                1,
            ),
            false,
        );
    }
    boundaries(frame, app, geometry);
}

#[derive(Clone, Copy)]
struct BoardGeometry {
    inner: Rect,
    pitch_x: u16,
    pitch_y: u16,
    grid_x: u16,
    grid_bottom: u16,
}

fn grid_cells(frame: &mut Frame, app: &mut App, geometry: BoardGeometry, roomy: bool) {
    let BoardGeometry {
        inner,
        pitch_x,
        pitch_y,
        grid_x,
        grid_bottom,
    } = geometry;
    let cells_height = pitch_y - 1;
    for col in 0..=12_u16 {
        let x = grid_x + col * pitch_x;
        if x >= inner.right() {
            continue;
        }
        for y in inner.y..=grid_bottom {
            frame.render_widget(text("│", LINE), Rect::new(x, y, 1, 1));
        }
    }
    for row in 0..3_u16 {
        let line_y = inner.y + (row + 1) * pitch_y - 1;
        if line_y >= inner.bottom() {
            continue;
        }
        frame.render_widget(
            text("─".repeat(usize::from(12 * pitch_x + 1)), LINE),
            Rect::new(grid_x, line_y, 12 * pitch_x + 1, 1),
        );
        for col in 0..=12_u16 {
            frame.render_widget(
                text(if row == 2 { "┴" } else { "┼" }, LINE),
                Rect::new(grid_x + col * pitch_x, line_y, 1, 1),
            );
        }
    }
    for col in 0..12_u16 {
        for row in 0..3_u16 {
            let rect = Rect::new(
                grid_x + col * pitch_x + 1,
                inner.y + row * pitch_y,
                pitch_x - 1,
                cells_height,
            );
            number_cell(frame, app, (col * 3 + 3 - row) as u8, rect, roomy);
        }
    }
}

fn boundaries(frame: &mut Frame, app: &mut App, geometry: BoardGeometry) {
    let BoardGeometry {
        inner,
        pitch_x,
        pitch_y,
        grid_x,
        grid_bottom,
    } = geometry;
    let cells_height = pitch_y - 1;
    // Boundary regions are distinct from the numbers they cover. Register them
    // first so a click on an edge or intersection never falls through to zero.
    let mut boundaries = Vec::new();
    for bet in Bet::roster() {
        if matches!(
            bet,
            Bet::Straight(_)
                | Bet::Column(_)
                | Bet::Dozen(_)
                | Bet::Low
                | Bet::Even
                | Bet::Red
                | Bet::Black
                | Bet::Odd
                | Bet::High
        ) {
            continue;
        }
        let Some((x, y)) = betting_anchor(bet) else {
            continue;
        };
        let px = if x == 1 {
            grid_x
        } else if x % 2 == 0 {
            grid_x + ((x - 2) / 2) as u16 * pitch_x + pitch_x / 2
        } else {
            grid_x + ((x - 1) / 2) as u16 * pitch_x
        };
        let py = if y == 5 {
            grid_bottom
        } else if y % 2 == 0 {
            inner.y + (y / 2) as u16 * pitch_y + cells_height / 2
        } else {
            inner.y + ((y + 1) / 2) as u16 * pitch_y - 1
        };
        let rect = Rect::new(px, py, 1, 1);
        if px >= inner.right() || py >= inner.bottom() {
            continue;
        }
        let badge = target_badge(app, bet);
        let symbol = if let Some((marker, _, _)) = badge {
            marker
        } else if app.selected == bet {
            "◆"
        } else {
            "·"
        };
        frame.render_widget(
            text(
                symbol,
                if let Some((_, _, color)) = badge {
                    color
                } else if app.selected == bet {
                    GOLD
                } else {
                    LINE
                },
            )
            .style(Style::default().bg(if app.selected == bet {
                FELT_LIGHT
            } else {
                FELT
            })),
            rect,
        );
        boundaries.push((rect, bet));
    }
    boundaries.append(&mut app.hits);
    app.hits = boundaries;
}
fn number_cell(frame: &mut Frame, app: &mut App, number: u8, area: Rect, roomy: bool) {
    let bet = Bet::Straight(number);
    let badge = target_badge(app, bet);
    let selected = app.selected == bet;
    let lightning = app
        .visible_lightning()
        .into_iter()
        .find(|l| l.number == number);
    let fg = if selected {
        GOLD
    } else if number == 0 {
        GREEN
    } else if red(number) {
        RED
    } else {
        WHITE
    };
    let mut lines = vec![Line::from(vec![
        Span::styled(format!("{number:02}"), Style::default().fg(fg).bold()),
        Span::styled(
            if roomy { "" } else { badge.map_or("", |b| b.0) },
            Style::default().fg(badge.map_or(GOLD, |b| b.2)),
        ),
    ])];
    if roomy {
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
        lines.push(
            Line::from(lightning.map_or(String::new(), |l| format!("{}×", l.multiplier))).fg(GREEN),
        );
    }
    let content_area = if number == 0 {
        Rect::new(
            area.x,
            area.y + if roomy { 4 } else { 2 },
            area.width,
            if roomy { 3 } else { 1 },
        )
    } else {
        area
    };
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(ratatui::layout::Alignment::Center)
            .style(Style::default().bg(super::ceremony::target_background(app, number, selected))),
        content_area,
    );
    app.hits.push((area, bet));
}
fn outside(frame: &mut Frame, app: &mut App, bet: Bet, area: Rect, roomy: bool) {
    let badge = target_badge(app, bet);
    let label = match bet {
        Bet::Column(n) => format!("C{n}"),
        Bet::Dozen(n) => format!("D{n}"),
        _ => bet.label(),
    };
    let label = match (roomy, badge) {
        (false, Some((marker, _, _))) => format!("{label}{marker}"),
        _ => label,
    };
    let mut lines = vec![Line::from(label).fg(if app.selected == bet {
        GOLD
    } else {
        badge.map_or(WHITE, |b| b.2)
    })];
    if roomy {
        if let Some((marker, amount, color)) = badge {
            lines.push(Line::from(format!("{marker}{}", compact_stake(amount))).fg(color));
        }
    }
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(ratatui::layout::Alignment::Center)
            .style(Style::default().bg(if app.selected == bet {
                FELT_LIGHT
            } else {
                FELT
            })),
        area,
    );
    app.hits.push((area, bet));
}
pub(super) fn target_badge(
    app: &App,
    bet: Bet,
) -> Option<(&'static str, i64, ratatui::style::Color)> {
    if let Some(stake) = app.table.stakes.get(&bet) {
        return Some(("●", *stake, GOLD));
    }
    if app.table.active() > 0 || app.completed.is_none() {
        return None;
    }
    let row = app.table.results.iter().find(|r| r.bet == bet)?;
    Some(if row.gross > 0 {
        ("●", row.gross, GREEN)
    } else {
        ("−", row.stake, MUTED)
    })
}
fn lightning_label(app: &App) -> &'static str {
    if app.busy() {
        "PUBLIC LIGHTNING"
    } else if app.table.history.is_empty() {
        "LIGHTNING"
    } else {
        "LAST LIGHTNING"
    }
}

fn next_cost(app: &App) -> Result<i64, String> {
    let stake = app.table.stakes.get(&app.selected).copied().unwrap_or(0);
    let amount = CHIPS[app.chip].min(app.selected.limit() - stake);
    app.table
        .eligibility(app.selected, amount)
        .map_err(|e| crate::presentation::restate_amounts(&e))?;
    Ok(amount)
}

fn readiness_message(app: &App, summary: &str) -> String {
    if app.refusal.as_deref() == Some(app.message.as_str()) {
        return app.message.clone();
    }
    let status = if app.message.starts_with("RESULT ") {
        summary
    } else {
        &app.message
    };
    if app.busy() {
        return status.to_owned();
    }
    match next_cost(app) {
        Ok(amount) => format!("Enter +{} · {status}", money(amount)),
        Err(error) => format!("Enter blocked · {error}"),
    }
}

fn information(frame: &mut Frame, app: &App, area: Rect) {
    let compact = area.width < 100 || frame.area().height < 32;
    let members = app
        .selected
        .numbers()
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let lights = app
        .visible_lightning()
        .iter()
        .map(|l| format!("{}:{}×", l.number, l.multiplier))
        .collect::<Vec<_>>()
        .join(" ");
    let gross = app.table.results.iter().map(|r| r.gross).sum();
    let net = app.table.results.iter().map(|r| r.net).sum();
    let summary = format!("RETURNED {} · NET {}", money(gross), money(net));
    let refused = app.refusal.as_deref() == Some(app.message.as_str());
    let message = readiness_message(app, &summary);
    let mut lines = vec![
        crate::economy::quote_ui::book_line(&app.preview_book(), area.width),
        Line::from(format!("Covers {members}")).fg(WHITE),
        Line::from(message).fg(if refused { RED } else { WHITE }),
    ];
    if compact {
        lines.push(Line::from(format!("{} {lights}", lightning_label(app))).fg(GREEN));
    } else {
        lines.push(
            Line::from(if app.table.stakes.is_empty() {
                summary
            } else {
                format!(
                    "BOOK {} targets · on table {} · v exact stakes",
                    app.table.stakes.len(),
                    money(app.table.active())
                )
            })
            .fg(WHITE),
        );
        lines.push(
            Line::from(format!(
                "{}:1 ordinary profit · {}",
                app.selected.profit_ratio(),
                if matches!(app.selected, Bet::Straight(_)) {
                    "only winning straights get lightning"
                } else {
                    "lightning never boosts this bet"
                }
            ))
            .fg(MUTED),
        );
        lines.push(
            Line::from(format!(
                "HISTORY {}",
                app.table
                    .history
                    .iter()
                    .rev()
                    .take(14)
                    .map(|r| r.number.to_string())
                    .collect::<Vec<_>>()
                    .join(" · ")
            ))
            .fg(MUTED),
        );
    }
    frame.render_widget(Paragraph::new(lines), area);
}

pub(super) fn compact_stake(cents: i64) -> String {
    let amount = format!("{}.{:02}", cents / 100, cents % 100);
    let amount = amount.trim_end_matches('0').trim_end_matches('.');
    amount
        .strip_prefix("0.")
        .map_or_else(|| amount.to_owned(), |fraction| format!(".{fraction}"))
}
