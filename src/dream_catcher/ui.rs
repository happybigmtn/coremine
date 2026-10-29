use crate::dream_catcher::{
    app::App,
    rules::{Bet, Sector, CHIPS},
    wheel as physical_wheel,
};
use crate::{
    navigation::render_popup,
    presentation::{money, panel, text, BG, FELT, FELT_LIGHT, GOLD, GREEN, MUTED, RED, WHITE},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
/// A refusal or an economy error is red while it is the message (CLIENT §5.8).
fn message_colour(a: &App) -> ratatui::style::Color {
    if a.refusal.as_deref() == Some(a.message.as_str()) {
        RED
    } else {
        WHITE
    }
}
pub fn render(f: &mut Frame, a: &mut App) {
    let area = f.area();
    a.hits.clear();
    f.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        f.render_widget(
            text(
                "DREAM CATCHER\nResize to64×22 · F1 games · F3 themes · q quit",
                GOLD,
            ),
            area,
        );
        return;
    }
    let compact = area.height < 32 || area.width < 96;
    let rows = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(10),
        Constraint::Length(if compact { 6 } else { 8 }),
        Constraint::Length(if compact { 2 } else { 4 }),
        Constraint::Length(2),
    ])
    .split(area);
    let mode = if a.replay.is_some() {
        "CAPTURE REPLAY"
    } else {
        "LOCAL54-SECTOR MODEL"
    };
    f.render_widget(
        Paragraph::new(vec![
            Line::from(format!("DREAM CATCHER / {mode}"))
                .fg(GOLD)
                .bold(),
            Line::from(format!(
                "{} · On table {} · Chip {}",
                a.balance_label(),
                money(a.table.active()),
                money(CHIPS[a.chip])
            ))
            .fg(WHITE),
        ]),
        rows[0],
    );
    wheel(f, a, rows[1]);
    table(f, a, rows[2]);
    render_info(f, a, rows[3], compact);
    let action = if a.continuation_seconds().is_some() {
        "Space next spin now · automatic countdown · wagers locked"
    } else if a.busy() {
        "Space quick reveal · wagers locked until final number"
    } else {
        "b bets · i chips · a all · Space spin · V receipt"
    };
    crate::presentation::render_local_controls(
        f,
        rows[4],
        &[action, "u undo x clear d 2× r rebet ? help"],
    );
    if let Some(m) = &a.bet_menu {
        let projected = m.clone().with_selected_refusal(a.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            f,
            area,
            &format!("PLACE {} / SIX TARGETS", a.placement_label()),
            &projected,
            &a.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
    }
    if let Some(m) = &a.chip_menu {
        render_popup(f, area, "SELECT CHIP", m);
    }
    if a.help {
        render_help(f, area);
    }
}
fn render_info(f: &mut Frame, a: &App, area: Rect, compact: bool) {
    let returned = a.table.results.iter().map(|row| row.gross).sum::<i64>();
    let net = a.table.results.iter().map(|row| row.net).sum::<i64>();
    let receipt = if a.table.active() == 0 && !a.table.results.is_empty() {
        Line::from(format!("RETURNED {} · NET {}", money(returned), money(net))).fg(WHITE)
    } else {
        Line::from(format!(
            "BOOK {} · {}",
            money(a.table.active()),
            if a.busy() { "WAGERS HELD" } else { "EDITABLE" }
        ))
        .fg(WHITE)
    };
    let mut info = if compact {
        vec![
            if let Some(seconds) = a.continuation_seconds() {
                Line::from(format!(
                    "Space continues · auto in{seconds}s · stakes retained"
                ))
                .fg(GREEN)
            } else if a.table.stakes.is_empty() && !a.table.results.is_empty() {
                receipt
            } else {
                crate::economy::quote_ui::book_line(&a.preview_book(), area.width)
            },
            Line::from(a.message.clone()).fg(message_colour(a)),
        ]
    } else {
        vec![
            crate::economy::quote_ui::book_line(&a.preview_book(), area.width),
            Line::from(a.message.clone()).fg(message_colour(a)),
            receipt,
        ]
    };
    if !compact {
        info.push(
            Line::from(format!(
                "HISTORY {}",
                a.table
                    .history
                    .iter()
                    .rev()
                    .take(8)
                    .map(|round| round
                        .spins
                        .iter()
                        .map(|sector| sector.label())
                        .collect::<Vec<_>>()
                        .join("→"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            ))
            .fg(MUTED),
        );
    }
    f.render_widget(Paragraph::new(info), area);
}
fn render_help(f: &mut Frame, area: Rect) {
    let w = area.width.saturating_sub(4).min(90);
    let h = area.height.saturating_sub(4).min(24);
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    f.render_widget(Clear, r);
    f.render_widget(
        text(
            concat!(
                "b then1/2/5/10/20/40 thenEnter places the selected chip. i selects chips; ",
                "on-table1–7 selects only the chip. a increments all six available targets ",
                "atomically. Each cell shows its exact wager. Arrow/Tab focus; Enter adds a ",
                "chip. u undo, x clear, d double, r rebet.\n\n",
                "Space starts a wagered spin; during motion it quick-reveals the CURRENT ",
                "spin. After2X/7X it starts the continuation without another stake debit. New ",
                "bets/undo/chip changes remain locked until a number settles. First ",
                "multiplier auto-continues5s after reveal; subsequent multipliers continue ",
                "automatically. Ordinary automatic 2X → 1 is captured with six held chips and ",
                "no second debit; manual and 7X/chains remain unobserved.\n\n",
                "Number odds multiply:2X then7X then5 pays70:1 PROFIT and returns the winning ",
                "stake. Losing wagers remain committed through bonuses, then lose at final ",
                "number. Winning profit caps at20000×/500k CMLOC under a PROVISIONAL ",
                "interpretation; actual cap basis unresolved.\n\n",
                "The local draw uses independently captured54-sector counts. The wheel uses ",
                "the retained branding’s54-sector category order and colors; its orientation, ",
                "easing and public-only representative stop are terminal adaptations because ",
                "the physical source sector ID is unavailable. This is an offline ",
                "mathematical model, not the server RNG implementation. Original terminal ",
                "wheel/pointer, impact pulses and compressed pacing replace3D camera/physics. ",
                "Browser Space repeat/double is deliberately adapted to common terminal ",
                "SpaceSpin.\n\n",
                "Manual continuation, 7X/chains/cap edges, all-outcome coverage, ",
                "autoplay/stop, speedFast/Normal/Relax, reconnect, live support and ",
                "hold-clear remain open. Paid native rounds reopen with their original ",
                "result. V opens the last completed receipt. Public value readiness remains ",
                "unqualified. Esc closes.",
            ),
            WHITE,
        )
        .block(panel("DREAM CATCHER / INPUT AND CAPTURE BOUNDARY"))
        .wrap(Wrap { trim: true }),
        r,
    );
}
/// Source-ordered annulus with public-only representative landing; source physics remain open.
fn wheel(f: &mut Frame, a: &mut App, area: Rect) {
    let b = panel("DREAM CATCHER / WHEEL");
    let r = b.inner(area);
    f.render_widget(b, area);
    f.render_widget(
        text(a.status(), GOLD).bold(),
        Rect::new(r.x, r.y, r.width, 1),
    );
    let wide = r.width >= 96 && r.height >= 13;
    let wheel_width = if wide { r.width * 3 / 5 } else { r.width };
    let disc_height = r
        .height
        .saturating_sub(2)
        .min((wheel_width.saturating_sub(6)) / 2)
        .max(5);
    let disc_width = disc_height * 2 + 3;
    let disc = Rect::new(
        r.x + (wheel_width - disc_width) / 2,
        r.y + 2,
        disc_width,
        disc_height,
    );
    let center_x = disc.x + disc.width / 2;
    f.render_widget(
        text("▼", GOLD).bold(),
        Rect::new(center_x, disc.y - 1, 1, 1),
    );
    let revealed = !a.busy() || a.elapsed_ms() >= 2300;
    let receipt = a.table.stakes.is_empty() && !a.table.results.is_empty();
    let returned = a.table.results.iter().map(|row| row.gross).sum::<i64>();
    let hub = if a.busy() && !revealed {
        "?".to_owned()
    } else if a.busy() || receipt {
        a.public_sector().map_or("DC".to_owned(), Sector::label)
    } else {
        "DC".to_owned()
    };
    let accent = if receipt && returned > 0 { GREEN } else { GOLD };
    let public = if revealed && (a.busy() || receipt) {
        a.public_sector()
    } else {
        None
    };
    let angle =
        physical_wheel::rotation(a.busy().then_some(a.elapsed_ms()), public, a.reduced_motion);
    let hub_rect = physical_wheel::render(f, disc, angle, &hub, accent);
    a.wheel_area = hub_rect;
    let public = public_trail(a);
    let caption = wheel_caption(a, receipt, returned);
    if wide {
        let details = Rect::new(
            r.x + wheel_width + 2,
            r.y + 4,
            r.width - wheel_width - 2,
            r.height - 4,
        );
        wheel_details(f, a, details, &caption, public);
    } else {
        let label = if receipt && returned > 0 {
            caption
        } else {
            public
        };
        let label_width = center_x.saturating_sub(r.x + 2);
        f.render_widget(
            text(label, accent).bold(),
            Rect::new(r.x, r.y + 1, label_width, 1),
        );
    }
    continuation_badge(f, a, r, hub_rect);
}
fn public_trail(a: &App) -> String {
    let labels = a
        .public_spins()
        .iter()
        .copied()
        .map(Sector::label)
        .collect::<Vec<_>>()
        .join(" → ");
    if labels.is_empty() {
        "PUBLIC –".to_owned()
    } else {
        format!("PUBLIC {labels}")
    }
}

fn wheel_caption(a: &App, receipt: bool, returned: i64) -> String {
    if receipt && returned > 0 {
        return format!("YOU WIN {}", money(returned));
    }
    if receipt {
        return "ROUND COMPLETE".to_owned();
    }
    if a.continuation_seconds().is_some() {
        return format!("{}× PROFIT", a.public_multiplier());
    }
    if a.busy() && a.elapsed_ms() < 600 {
        return "WAGERS LOCKED".to_owned();
    }
    if a.busy() && a.elapsed_ms() < 2300 {
        return "IN MOTION".to_owned();
    }
    if a.busy() {
        return "NUMBER REVEALED · SETTLEMENT PENDING".to_owned();
    }
    "PLACE YOUR BETS".to_owned()
}

fn wheel_details(f: &mut Frame, a: &App, details: Rect, caption: &str, public: String) {
    let receipt = a.table.stakes.is_empty() && !a.table.results.is_empty();
    let returned = a.table.results.iter().map(|row| row.gross).sum::<i64>();
    let accent = if returned > 0 { GREEN } else { GOLD };
    let mut lines = if receipt {
        vec![
            Line::from(caption.to_owned()).fg(accent).bold(),
            Line::from(format!("RETURNED {}", money(returned)))
                .fg(GREEN)
                .bold(),
            Line::from(format!(
                "NET {}",
                money(a.table.results.iter().map(|row| row.net).sum())
            ))
            .fg(WHITE),
            Line::from(public).fg(GOLD),
            Line::from(format!("LAST ROUND MULTIPLIER {}×", a.public_multiplier())).fg(MUTED),
            Line::from(""),
        ]
    } else {
        vec![
            Line::from(caption.to_owned()).fg(GOLD).bold(),
            Line::from(public).fg(GOLD),
            Line::from(format!("PROFIT MULTIPLIER {}×", a.public_multiplier())).fg(GOLD),
            Line::from(""),
        ]
    };
    if let Some(seconds) = a.continuation_seconds() {
        lines.push(Line::from(format!("auto in{seconds}s · stakes retained")).fg(GREEN));
        lines.push(
            Line::from(format!(
                "● {} remains on the table",
                money(a.table.active())
            ))
            .fg(GOLD),
        );
        lines.push(Line::from("Space continues").fg(WHITE));
    } else if a.busy() && !receipt {
        lines.push(Line::from(format!("● {} committed", money(a.table.active()))).fg(GOLD));
        lines.push(Line::from("Controls restore after settlement").fg(MUTED));
    } else if receipt && a.busy() {
        lines.push(Line::from("Settlement credited · restoring controls").fg(MUTED));
    } else if receipt {
        lines.push(Line::from("r rebet · b choose a new bet").fg(WHITE));
    } else {
        lines.push(Line::from("b bets · i chips · Space spins").fg(WHITE));
    }
    f.render_widget(Paragraph::new(lines), details);
}
/// Move the already public component from the wheel to its persistent held-book badge.
/// Geometry is derived each render; elapsed time controls the cue, never render count.
fn continuation_badge(f: &mut Frame, a: &App, stage: Rect, hub: Rect) {
    let x = hub.right().max(stage.x + stage.width / 2 + 3);
    let badge = Rect::new(x, stage.y + 1, stage.right().saturating_sub(x), 1);
    if badge.width < 12 {
        return;
    }
    let settled = a.table.active() == 0 && !a.table.results.is_empty();
    let final_number = matches!(a.public_sector(), Some(Sector::Number(_)));
    let multiplier = a.public_multiplier();
    let label = if settled {
        "BOOK CLOSED · RESET 1×".to_owned()
    } else if a.busy() && final_number {
        format!("FINAL {}× · RESET ODDS", multiplier)
    } else if a.busy() && multiplier > 1 {
        match a.public_sector() {
            Some(Sector::Multiplier(component)) if a.elapsed_ms() >= 2300 => format!(
                "HELD {} · {}×{}={}×",
                money(a.table.active()),
                multiplier / u64::from(component),
                component,
                multiplier
            ),
            _ => format!("HELD {} · {}×", money(a.table.active()), multiplier),
        }
    } else {
        return;
    };
    f.render_widget(text(label, GOLD).bold(), badge);
    let Some(Sector::Multiplier(component)) = a.public_sector() else {
        return;
    };
    let age = a.elapsed_ms().saturating_sub(2300);
    if !a.busy() || a.elapsed_ms() < 2300 || age >= 550 || a.reduced_motion {
        return;
    }
    // SineOut lifts only the revealed component beside the hub, above the held book.
    let progress = (age as f64 / 550.0 * std::f64::consts::FRAC_PI_2).sin();
    let start_y = hub.y + hub.height / 2;
    let x = (f64::from(hub.right()) + (f64::from(badge.x) - f64::from(hub.right())) * progress)
        .round() as u16;
    let y =
        (f64::from(start_y) + (f64::from(badge.y) - f64::from(start_y)) * progress).round() as u16;
    if y == badge.y {
        return;
    }
    let token = format!("↑ {component}X");
    f.render_widget(
        text(token, GOLD).bold(),
        Rect::new(x, y, 5.min(stage.right() - x), 1),
    );
}
fn table(f: &mut Frame, a: &mut App, area: Rect) {
    let rows = Layout::vertical([Constraint::Ratio(1, 2); 2]).split(area);
    for (i, bet) in Bet::ALL.into_iter().enumerate() {
        let cols = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(rows[i / 3]);
        let rect = cols[i % 3];
        let stake = a.table.stakes.get(&bet).copied().unwrap_or(0);
        // Completed receipts occupy their original spots until a new book is
        // placed. Never borrow a prior result to highlight a fresh spin.
        let receipt = a
            .table
            .stakes
            .is_empty()
            .then(|| a.table.results.iter().find(|r| r.bet == bet))
            .flatten();
        let landed =
            a.public_sector() == Some(Sector::Number(bet)) && (a.busy() || receipt.is_some());
        let selected = a.selected == bet;
        let title = format!("{} / PAYS {}:1", bet.label(), a.public_profit_odds(bet));
        let target_accent = match bet {
            Bet::One | Bet::Twenty => GOLD,
            Bet::Two => WHITE,
            Bet::Five => MUTED,
            Bet::Ten => GREEN,
            Bet::Forty => RED,
        };
        let b = panel(&title).border_style(Style::default().fg(if landed {
            GREEN
        } else if selected {
            GOLD
        } else {
            target_accent
        }));
        let inner = b.inner(rect);
        f.render_widget(
            b.style(Style::default().bg(if selected { FELT_LIGHT } else { FELT })),
            rect,
        );
        let lines = if let Some(receipt) = receipt {
            let won = receipt.gross > 0;
            vec![
                Line::from(format!(
                    "{} {} {}",
                    if won { "●" } else { "×" },
                    money(if won { receipt.gross } else { receipt.stake }),
                    if won { "PAID" } else { "LOST" }
                ))
                .fg(if won { GREEN } else { MUTED })
                .bold(),
                Line::from(format!(
                    "stake {} · net {}",
                    money(receipt.stake),
                    money(receipt.net)
                ))
                .fg(WHITE),
            ]
        } else {
            let mut chip = vec![
                Span::styled(
                    if stake > 0 { "● " } else { "○ " },
                    Style::default().fg(GOLD),
                ),
                Span::styled(
                    money(stake),
                    Style::default()
                        .fg(if stake > 0 { GOLD } else { MUTED })
                        .bold(),
                ),
            ];
            if stake > 0 && a.busy() {
                chip.push(Span::styled(" HELD", Style::default().fg(WHITE)));
            }
            vec![Line::from(chip)]
        };
        f.render_widget(Paragraph::new(lines), inner);
        a.hits.push((rect, bet));
    }
}
