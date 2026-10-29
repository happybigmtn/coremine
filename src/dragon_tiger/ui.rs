use super::{app::App, rules::CHIPS};
use crate::{
    navigation::render_popup,
    presentation::{money, panel, text, BG, GOLD, RED, WHITE},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::Line,
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
use std::time::Duration;

pub fn render(frame: &mut Frame, app: &mut App) {
    render_with_elapsed(frame, app, Duration::ZERO);
}
pub fn render_with_elapsed(frame: &mut Frame, app: &mut App, elapsed: Duration) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        frame.render_widget(
            text(
                "DRAGON TIGER · LOCAL / OFFLINE\nResize to at least64×22 · F1 games · q quit",
                GOLD,
            ),
            area,
        );
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(if area.height >= 30 { 9 } else { 7 }),
        Constraint::Min(6),
        Constraint::Length(2),
        Constraint::Length(3),
    ])
    .split(area);
    render_header(frame, app, rows[0]);
    let felt = Rect::new(
        area.x,
        rows[1].y,
        area.width,
        rows[1].height + rows[2].height,
    );
    frame.render_widget(
        Block::default().style(Style::default().bg(super::board::FELT)),
        felt,
    );
    super::cards::render(frame, app, rows[1]);
    render_book_and_receipts(frame, app, rows[2], elapsed);
    render_rack(frame, app, rows[3]);
    render_controls(frame, app, rows[4]);
    render_overlays(frame, app, area);
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let gross: i64 = app.table.settlements.iter().map(|s| s.gross).sum();
    let net: i64 = app.table.settlements.iter().map(|s| s.net).sum();
    let last = app.table.completed.map_or_else(
        || "No completed hand".into(),
        |m| format!("Last R{}", m.round),
    );
    let copy = if area.width < 110 {
        format!(
            "DRAGON TIGER · {} · {}\nBalance {} · Active {} · ties HALF RETURN\n{last} · Returned {} · Net {}",
            if app.replay_mode() {
                "REPLAY"
            } else {
                "LOCAL / OFFLINE"
            },
            app.phase(),
            money(app.table.balance),
            money(app.table.active()),
            money(gross),
            money(net)
        )
    } else {
        format!(
            "DRAGON TIGER · {} · {}\nBalance {} · Active {} · Returned {} · Net {}\n{last} · A1 < 2 … J11 Q12 K13 · main bets return HALF on either tie",
            if app.replay_mode() {
                "CAPTURE REPLAY / OFFLINE"
            } else {
                "LOCAL SYNTHETIC SHOE"
            },
            app.phase(),
            money(app.table.balance),
            money(app.table.active()),
            money(gross),
            money(net)
        )
    };
    frame.render_widget(text(copy, WHITE), area);
}

fn render_book_and_receipts(frame: &mut Frame, app: &mut App, area: Rect, elapsed: Duration) {
    let receipt = app.result_rows();
    let completed = app.table.completed;
    app.results
        .observe(0, completed, &receipt, app.reduced_motion);
    let anchors = super::board::render(frame, app, area);
    crate::presentation::process_wager_cues(
        &mut app.chip_cues,
        frame,
        elapsed,
        &anchors.chips,
        app.reduced_motion,
    );
    app.results.process(frame, elapsed, &anchors.receipts);
}

fn render_rack(frame: &mut Frame, app: &App, area: Rect) {
    let chips = CHIPS
        .iter()
        .enumerate()
        .map(|(i, stake)| {
            format!(
                "{}:{}{}",
                i + 1,
                crate::presentation::figure(*stake),
                if i == app.chip { " ◀" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join("  ");
    // Whole tokens wrap: a clipped 500.00 must never look like 50.
    frame.render_widget(text(chips, GOLD).wrap(Wrap { trim: true }), area);
}

fn control_message(app: &App, width: u16) -> String {
    if app.refusal.as_deref() == Some(app.message.as_str()) {
        return app.message.clone();
    }
    app.public_pending_returns().map_or_else(
        || app.message.clone(),
        |rows| {
            let outcome = app
                .public_outcome()
                .expect("Pending returns require public cards");
            let gross = money(rows.iter().map(|r| r.gross).sum());
            let net = money(rows.iter().map(|r| r.net).sum());
            crate::presentation::first_fitting(
                &[
                    format!("{outcome:?} · Return {gross} · Net {net} · credit pending"),
                    format!("{outcome:?} · Net {net} · credit pending"),
                ],
                width,
            )
        },
    )
}

fn render_controls(frame: &mut Frame, app: &App, area: Rect) {
    let message = control_message(app, area.width);
    let hints = if app.busy() {
        "Enter / Space SKIP · betting locked".into()
    } else {
        format!(
            concat!(
                "b bets · arrows move · Enter chip · Space {}\n",
                "v results · r repeat · u undo · x clear · ?"
            ),
            app.primary_action()
        )
    };
    let colour = if app.refusal.as_deref() == Some(message.as_str()) {
        RED
    } else {
        WHITE
    };
    let mut lines = vec![if !app.busy() && app.table.active() > 0 && colour != RED {
        crate::economy::quote_ui::book_line(&app.preview_book(), area.width)
    } else {
        Line::from(message).fg(colour)
    }];
    lines.extend(
        hints
            .lines()
            .map(|line| Line::from(line.to_owned()).fg(WHITE)),
    );
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_overlays(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(menu) = &app.menu {
        let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            frame,
            area,
            "BET · Enter adds selected chip · Esc closes",
            &projected,
            &app.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
    }
    if let Some(menu) = &app.chip_menu {
        render_popup(frame, area, "CHIPS · select amount without a debit", menu);
    }
    if app.help {
        let rect = Rect::new(
            area.x + 2,
            area.y + 2,
            area.width.saturating_sub(4),
            area.height.saturating_sub(4),
        );
        frame.render_widget(Clear, rect);
        frame.render_widget(text("DRAGON TIGER · KEYBOARD\n\nb → d → Enter: Dragon. Reopen b for each additional target.\nArrows / hjkl follow the table; Tab cycles; Enter adds a chip.\nt: Tiger · ti: Tie · st: Suited Tie · Enter confirms once.\ni opens captured chips;1–7 selects directly.\nSpace deals the complete book; Enter/Space skips once.\nu undo · r repeat book · d double · x clear/refund.\nBackspace removes selected chip; f free hand.\nRank A1 through K13; one card per hand, eight decks.\nMain wins1:1. Either tie returns HALF each main stake.\nTie pays11:1; Suited Tie pays50:1 on equal rank+suit.\nF1 switches games preserving the local session.\n\nOrdinary Dragon and rank-Tie settlements are captured.\nSuited-Tie win and Tie overlap are help-derived; ordinary open.\nFull roads, shuffle/cut, history/settings/recovery remain open.\nLocal shoe burn/cut and reveal timing are adaptations.\nThis local client supplies no production settlement authority.\nEsc or ? closes help.",WHITE).wrap(Wrap{trim:false}).block(panel("CONTROLS / CAPTURE LIMITS")),rect);
    }
}
