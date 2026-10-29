use super::{
    app::App,
    board::{FOCUS, TABLE},
    rules::{neighbours, Bet, CHIPS, WHEEL},
};
use crate::{
    navigation::render_popup,
    presentation::{figure, money, panel, text, BG, GOLD, GREEN, MUTED, RED, WHITE},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
fn account_header(frame: &mut Frame, app: &App, area: Rect, compact: bool) {
    if compact {
        let has_account = app.has_account();
        let header = Rect::new(area.x, area.y, area.width, if has_account { 3 } else { 2 });
        frame.render_widget(Clear, header);
        frame.render_widget(Block::default().style(Style::default().bg(BG)), header);
        let authority = if app.replay.is_some() {
            "CAPTURE REPLAY"
        } else {
            "LOCAL DEMO · UNIFORM 38-POCKET WHEEL"
        };
        let title = format!("AMERICAN ROULETTE / {authority}");
        frame.render_widget(
            Paragraph::new(title).style(Style::default().fg(GOLD).bg(BG).bold()),
            Rect::new(area.x, area.y, area.width, 1),
        );
        let mut strip_has_f2 = false;
        if has_account {
            let context = crate::economy::account_ui::StripContext {
                last_round: app.completed.map(|meta| format!("R{}", meta.round)),
                net: app.completed.map(|_| {
                    crate::economy::units::Cents(app.table.results.iter().map(|row| row.net).sum())
                }),
            };
            let strip = Rect::new(area.x + 1, area.y + 1, area.width.saturating_sub(2), 1);
            app.account.render_strip(
                frame,
                strip,
                &context,
                crate::economy::units::Cents(app.table.balance),
            );
            let buffer = frame.buffer_mut();
            let text = (strip.x..strip.right())
                .map(|x| buffer[(x, strip.y)].symbol())
                .collect::<String>();
            strip_has_f2 = text.contains("F2");
        }
        // The CMLOC unit on the balance applies to all three amounts. Put a missing
        // account shortcut first so long values cannot clip it off the right edge.
        let status = format!(
            "{}{} · On table {} · Chip {}",
            if has_account && !strip_has_f2 {
                "F2 · "
            } else {
                ""
            },
            app.balance_label("Balance"),
            figure(app.table.active()),
            figure(CHIPS[app.chip]),
        );
        frame.render_widget(
            Paragraph::new(status).style(Style::default().fg(WHITE).bg(BG)),
            Rect::new(
                area.x,
                area.y + if has_account { 2 } else { 1 },
                area.width,
                1,
            ),
        );
        return;
    }
    if !app.has_account() {
        return;
    }
    let context = crate::economy::account_ui::StripContext {
        last_round: app.completed.map(|meta| format!("R{}", meta.round)),
        net: app.completed.map(|_| {
            crate::economy::units::Cents(app.table.results.iter().map(|row| row.net).sum())
        }),
    };
    let strip = Rect::new(
        area.x + 1,
        area.y + if compact { 1 } else { 2 },
        area.width.saturating_sub(2),
        1,
    );
    app.account.render_strip(
        frame,
        strip,
        &context,
        crate::economy::units::Cents(app.table.balance),
    );
}

fn constraints(app: &App, compact: bool, area: Rect) -> [Constraint; 5] {
    let board = if compact {
        10
    } else {
        area.height.saturating_sub(13).min(22)
    };
    [
        Constraint::Length(if app.has_account() { 3 } else { 2 }),
        Constraint::Length(if compact { 4 } else { 5 }),
        Constraint::Length(board),
        Constraint::Min(4),
        Constraint::Length(if compact && app.has_account() { 1 } else { 2 }),
    ]
}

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
                "AMERICAN ROULETTE\nResize to64×22 · F1 games · F3 themes · q quit",
                GOLD,
            ),
            area,
        );
        return;
    }
    let compact = area.height < 32 || area.width < 100;
    let rows = Layout::vertical(constraints(app, compact, area)).split(area);
    let authority = if app.replay.is_some() {
        "CAPTURE REPLAY"
    } else {
        "LOCAL DEMO · UNIFORM 38-POCKET WHEEL"
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(format!("AMERICAN ROULETTE / {authority}"))
                .fg(GOLD)
                .bold(),
            Line::from(format!(
                "{} · On table {} · Chip {}",
                app.balance_label("Balance"),
                money(app.table.active()),
                money(CHIPS[app.chip])
            ))
            .fg(WHITE),
        ]),
        rows[0],
    );
    account_header(frame, app, rows[0], compact);
    stage(frame, app, rows[1]);
    board(frame, app, rows[2]);
    information(frame, app, rows[3]);
    let controls = if compact && app.has_account() {
        "v book/results · V receipt · ?"
    } else if compact {
        concat!(
            "Arrows/hjkl · Enter bet · b bets · i chips · Space spin/skip\n",
            "v book/results · V receipt · ?"
        )
    } else {
        concat!(
            "Arrows/hjkl move · Enter bets · b targets · i chips · Space spin/skip · ",
            "r reserve previous book\nv book/results · V receipt · ? help · ",
            "u undo · x clear · d double"
        )
    };
    frame.render_widget(text(controls, MUTED), rows[4]);
    menus(frame, app, area);
}

fn menus(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(menu) = &app.bet_menu {
        let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            frame,
            area,
            &format!(
                "AMERICAN BETS · {} · NEIGH ±{} (+/-)",
                app.placement_label(),
                app.neighbour_count
            ),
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
    let width = area.width.saturating_sub(2).min(92);
    let height = area.height.saturating_sub(2).min(22);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    let guide = [
        "Arrows/hjkl move focus; Enter places the shown cost.",
        "Center: Straight · edge: Split · intersection: Corner.",
        "0 and 00 are separate; Five covers 0,00,1,2,3.",
        "Covered numbers and the next debit appear below the board.",
        "b 17 bets17 · s1/4 Split · c1 Corner · co1 Column1.",
        "st1 Street · l1 Line · d1–3 Dozens · f5 Five · z1–3 trios.",
        "b, type n17: Neighbours; +/- previews count and full cost.",
        "Enter reserves every shown neighbour chip together.",
        "i chips · 1–7 select chip · Tab/Shift-Tab cycle all bets.",
        "u undo · x clear · d double · r reserves the previous book.",
        "Rebet reserves only; Space separately starts the next spin.",
        "v book/completed results · V previous receipt; read-only.",
        "Returns include stake: Straight36× · Split18× · Five7×.",
        "Street12× · Corner9× · Line6× · Column/Dozen3× · evens2×.",
        "0/00 lose outside bets. No lightning or extra fee.",
        "Space skips; reduced motion settles the same book once.",
        "Local demo credits; source timing/advanced controls partial.",
        "? reopens this guide · Esc closes without betting.",
    ]
    .join("\n");
    frame.render_widget(
        text(guide, WHITE)
            .block(panel("AMERICAN ROULETTE GUIDE"))
            .wrap(Wrap { trim: true }),
        rect,
    );
}

fn stage(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = panel("AMERICAN WHEEL / RESULT REVEAL");
    let inner = block.inner(area);
    app.result_area = inner;
    frame.render_widget(block, area);
    let number = app.public_number();
    let cursor = number
        .and_then(|n| WHEEL.iter().position(|v| *v == n))
        .unwrap_or((app.elapsed_ms() / 70) as usize % 38);
    let mut arc = vec![];
    for offset in -3_isize..=3 {
        let n = WHEEL[(cursor as isize + offset).rem_euclid(38) as usize];
        let label = if offset == 0 {
            format!("[ {} ]", n.label())
        } else {
            format!(" {} ", n.label())
        };
        arc.push(Span::styled(
            label,
            Style::default()
                .fg(if offset == 0 {
                    GOLD
                } else if n.zero() {
                    GREEN
                } else if n.red() {
                    RED
                } else {
                    WHITE
                })
                .add_modifier(if offset == 0 {
                    ratatui::style::Modifier::BOLD
                } else {
                    ratatui::style::Modifier::empty()
                }),
        ));
    }
    let mut lines = vec![
        Line::from(vec![
            Span::styled(format!("{}  ", app.status()), Style::default().fg(GOLD)),
            Span::styled(
                number.map_or("RESULT HIDDEN".into(), |n| {
                    format!("RESULT {} {}", n.label(), n.colour())
                }),
                Style::default().fg(WHITE).bold(),
            ),
        ]),
        Line::from(arc),
    ];
    add_completed_credit(&mut lines, app, inner.height);
    frame.render_widget(Paragraph::new(lines), inner);
}
fn add_completed_credit(lines: &mut Vec<Line<'static>>, app: &App, height: u16) {
    if height >= 3 && !app.busy() {
        if let Some(credit) = &app.completed_credit {
            lines.push(Line::from(format!("LAST COMPLETED · {credit}")).fg(WHITE));
        }
    }
}

fn board(frame: &mut Frame, app: &mut App, area: Rect) {
    super::board::render(frame, app, area);
}

pub(super) fn outside(frame: &mut Frame, app: &mut App, bet: Bet, area: Rect) {
    let stake = app.table.stakes.get(&bet).copied().unwrap_or(0);
    let label = match bet {
        Bet::Column(n) => format!("co{n}"),
        Bet::Dozen(n) => format!("D{n} {}–{}", (n - 1) * 12 + 1, n * 12),
        _ => bet.label(),
    };
    let receipt = (app.table.active() == 0 && app.completed.is_some())
        .then(|| app.table.results.iter().find(|r| r.bet == bet))
        .flatten();
    let amount = if stake > 0 {
        Some(("●", stake))
    } else {
        receipt.map(|row| {
            if row.gross > 0 {
                ("●", row.gross)
            } else {
                ("−", row.stake)
            }
        })
    };
    let value = amount.map(|(marker, cents)| format!("{marker}{}", compact_stake(cents)));
    let lines = if let Some(value) = value {
        if label.chars().count() + value.chars().count() <= usize::from(area.width) {
            vec![Line::from(format!("{label}{value}"))]
        } else if area.height > 1 {
            // Column regions have two rows: preserve the identity and exact
            // amount instead of clipping $1000 into a misleading $10.
            let (marker, cents) = amount.unwrap();
            vec![
                Line::from(format!("{label}{marker}")),
                Line::from(compact_stake(cents)),
            ]
        } else {
            let short = match bet {
                Bet::Black => "Blk",
                Bet::Low => "Low",
                Bet::High => "High",
                _ => &label,
            };
            vec![Line::from(format!("{short}{value}"))]
        }
    } else {
        vec![Line::from(label)]
    };
    let color = if receipt.is_some_and(|r| r.gross > 0) {
        GREEN
    } else if receipt.is_some() {
        MUTED
    } else if app.selected == bet {
        GOLD
    } else {
        WHITE
    };
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(color).bg(if app.selected == bet {
            FOCUS
        } else {
            TABLE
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
    if app.table.active() != 0 || app.completed.is_none() {
        return None;
    }
    app.table
        .results
        .iter()
        .find(|row| row.bet == bet)
        .map(|row| {
            if row.gross > 0 {
                ("●", row.gross, GREEN)
            } else {
                ("−", row.stake, MUTED)
            }
        })
}

fn next_cost(app: &App) -> Result<i64, String> {
    if app.busy() {
        return Err("Wagers locked".into());
    }
    if let Some((center, count)) = app.selected_neighbours {
        let bets = neighbours(center, count)?;
        app.table
            .bundle_eligibility(&bets, CHIPS[app.chip])
            .map_err(|e| crate::presentation::restate_amounts(&e))?;
        return Ok(CHIPS[app.chip] * bets.len() as i64);
    }
    let stake = app.table.stakes.get(&app.selected).copied().unwrap_or(0);
    if stake >= app.selected.limit() {
        return Err("Per-target limit reached".into());
    }
    let cost = CHIPS[app.chip].min(app.selected.limit() - stake);
    app.table
        .eligibility(app.selected, cost)
        .map_err(|e| crate::presentation::restate_amounts(&e))?;
    Ok(cost)
}

fn ordinary_information_message(app: &App, cost: &Result<i64, String>) -> Line<'static> {
    if app.refusal.as_deref() == Some(app.message.as_str()) {
        Line::from(app.message.clone()).fg(RED)
    } else if let Err(error) = cost {
        if !app.busy() {
            Line::from(error.clone()).fg(RED)
        } else {
            Line::from(app.message.clone()).fg(WHITE)
        }
    } else if app.table.active() == 0 && !app.table.results.is_empty() {
        let gross = app.table.results.iter().map(|r| r.gross).sum();
        let net = app.table.results.iter().map(|r| r.net).sum();
        Line::from(format!("RETURNED {} · NET {}", money(gross), money(net))).fg(WHITE)
    } else {
        Line::from(app.message.clone()).fg(WHITE)
    }
}

fn information(frame: &mut Frame, app: &App, area: Rect) {
    let stake = app.table.stakes.get(&app.selected).copied().unwrap_or(0);
    let selected = app.selected_neighbours.map_or_else(
        || app.selected.label(),
        |(n, c)| format!("Neighbours {} ±{c}", n.label()),
    );
    let cost = next_cost(app);
    let action = match &cost {
        Ok(amount) => format!("Enter +{}", money(*amount)),
        Err(_) if app.busy() => "Locked".into(),
        Err(_) => "Enter blocked".into(),
    };
    let members = app
        .selected_numbers()
        .iter()
        .map(|n| n.label())
        .collect::<Vec<_>>()
        .join(",");
    let selection = if app.message.starts_with("Run stopped") {
        app.message.clone()
    } else {
        format!("{selected} · Stake {} · {action}", money(stake))
    };
    let mut lines = vec![
        Line::from(selection).fg(GOLD),
        Line::from(format!("Covers {members}")).fg(WHITE),
    ];
    lines.push(ordinary_information_message(app, &cost));
    lines.push(crate::economy::quote_ui::book_line(
        &app.preview_book(),
        area.width,
    ));
    if area.height > 4 {
        lines.push(
            Line::from(format!(
                "Ordinary return {}× including stake · 0/00 never win outside",
                app.selected.profit_ratio() + 1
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
                    .map(|r| r.number.label())
                    .collect::<Vec<_>>()
                    .join(" · ")
            ))
            .fg(MUTED),
        );
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

pub(super) fn compact_stake(cents: i64) -> String {
    let amount = format!("{}.{:02}", cents / 100, cents % 100);
    let amount = amount.trim_end_matches('0').trim_end_matches('.');
    amount
        .strip_prefix("0.")
        .map_or_else(|| amount.to_owned(), |fraction| format!(".{fraction}"))
}

/// American-owned supplement; the shared wager table remains read-only and unchanged.
pub(super) fn credit_receipt(frame: &mut Frame, app: &App) {
    let area = frame.area();
    if area.width < 64 || area.height < 22 {
        return;
    }
    if let Some(credit) = &app.completed_credit {
        frame.render_widget(
            text(credit.as_str(), WHITE),
            Rect::new(
                area.x + 2,
                area.bottom() - 3,
                area.width.saturating_sub(4),
                1,
            ),
        );
    }
}
