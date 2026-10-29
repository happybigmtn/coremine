//! Terminal-native visual translation: one felt table, a dice stage, number rail,
//! contextual bet details, and an explicit roll/settlement journey.
pub use crate::presentation::{BG, FELT, FELT_LIGHT, GOLD, GREEN, MUTED, RED, WHITE};
use crate::{
    craps::app::{App, ChipFlight, Hit, Overlay, Target},
    craps::demo::{money, odds_ratio, Bet, Money, CHIPS, POINTS},
    craps::view::{ResultKind, TableView},
    presentation::{panel, text as p, LINE, PANEL},
    rendering::{compose, rasterize_chip, AnchorPath, ChipSpec, ChipStyles, Composition, Sprite},
};
use ratatui::{
    layout::{Alignment, Constraint, Layout, Offset, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap},
    Frame,
};
use tachyonfx::{fx, Interpolation};
fn hit(app: &mut App, rect: Rect, target: Target) {
    if rect.width > 0 && rect.height > 0 {
        app.hits.push(Hit { rect, target });
    }
}
fn centered_start(area: Rect, text: &str) -> u16 {
    area.x + (area.width / 2).saturating_sub(Line::from(text).width() as u16 / 2)
}
fn odds_label(wager: &crate::craps::view::BetView) -> String {
    if wager.odds > 0 {
        format!("O●{}", compact_money(wager.odds))
    } else {
        let (profit, stake) = odds_ratio(wager.point.unwrap(), wager.bet.dark());
        format!("O+{profit}:{stake}")
    }
}

pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let previous_chips = std::mem::take(&mut app.chip_locations);
    app.hits.clear();
    app.chip_cue_areas.clear();
    app.return_area = Rect::default();
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        frame.render_widget(p("CRAPS / OFFLINE DEMO\n\nResize to at least 64 × 22.\n120 × 40 gives the full table.\n\nq / Ctrl-C to exit",GOLD).wrap(Wrap{trim:true}),area);
        return;
    }
    let view = app.view();
    if area.width < 110 || area.height < 36 {
        compact(frame, app, &view, area);
    } else {
        wide(frame, app, &view, area);
    }
    settlement_chips(frame, app);
    if !app.reduced_motion && app.busy() {
        for w in &view.bets {
            if let (Some((from, old_point, _)), Some((to, point, prefix_width))) =
                (previous_chips.get(&w.id), app.chip_locations.get(&w.id))
            {
                if old_point.is_none()
                    && point.is_some()
                    && matches!(w.bet, Bet::Come | Bet::DontCome)
                {
                    app.chip_flights.push(ChipFlight {
                        from: *from,
                        to: *to,
                        stake: w.stake,
                        prefix_width: *prefix_width,
                        elapsed: std::time::Duration::ZERO,
                    });
                }
            }
        }
        for flight in &app.chip_flights {
            // The moving chip occupies one place at a time. The side book
            // already reports its new contract point while this visual travels.
            let progress = (flight.elapsed.as_secs_f32() / 0.320).min(1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            let label = format!("●{}", compact_money(flight.stake));
            let glyph_width = label.chars().count() as u16;
            let from_x = centered_start(flight.from, &label);
            let to_x = flight.to.x
                + (flight.to.width / 2).saturating_sub((glyph_width + flight.prefix_width) / 2)
                + flight.prefix_width;
            // Keep the parent's name and own point readable while its amount moves.
            let destination = Rect::new(to_x, flight.to.y, glyph_width, 1);
            frame.render_widget(Clear, destination);
            frame.render_widget(p("→", MUTED).style(Style::default().bg(FELT)), destination);
            let x = (from_x as f32 + (to_x as f32 - from_x as f32) * eased).round() as u16;
            let y = (flight.from.y as f32 + (flight.to.y as f32 - flight.from.y as f32) * eased)
                .round() as u16;
            let width = glyph_width.min(area.right().saturating_sub(x));
            frame.render_widget(
                p(label, GOLD).style(Style::default().bg(PANEL)),
                Rect::new(x, y.min(area.bottom() - 1), width, 1),
            );
        }
    }
    if app.overlay != Overlay::None {
        app.chip_cue_areas.clear();
        overlay(frame, app, &view, area);
    }
    if let Some(menu) = &app.bet_menu {
        app.chip_cue_areas.clear();
        let title = format!("CRAPS · PLACE {}", money(app.chip_amount()));
        let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            frame,
            area,
            &title,
            &projected,
            &app.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
        app.hits.clear();
    }
    if let Some(menu) = &app.chip_menu {
        app.chip_cue_areas.clear();
        crate::navigation::render_popup(frame, area, "SELECT CHIP", menu);
        app.hits.clear();
    }
    if let Some(menu) = &app.odds_menu {
        app.chip_cue_areas.clear();
        let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            frame,
            area,
            &format!(
                "CRAPS · ADD ODDS {} · 1x parent cap",
                money(app.chip_amount())
            ),
            &projected,
            &app.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
        app.hits.clear();
    }
}
fn settlement_label(kind: ResultKind, amount: Money, elapsed: u128) -> Option<(String, Color)> {
    match kind {
        ResultKind::Win | ResultKind::Push => Some((format!("+●{}", compact_money(amount)), GREEN)),
        ResultKind::Loss if elapsed < 240 => Some((format!("−●{}", compact_money(amount)), RED)),
        ResultKind::Loss | ResultKind::Off | ResultKind::Travel | ResultKind::Unresolved => None,
    }
}
fn fade_loss(payload: &mut ratatui::buffer::Buffer, elapsed: std::time::Duration) {
    // Only the disclosed carrier fades, never the persistent scene underneath.
    let mut effect = fx::fade_to_fg(FELT, (240, Interpolation::SineIn)).with_area(payload.area);
    effect.process(elapsed.into(), payload, payload.area);
}
fn settlement_chips(frame: &mut Frame, app: &App) {
    let Some(motion) = &app.settlement_motion else {
        return;
    };
    if app.reduced_motion || app.return_area.is_empty() {
        return;
    }
    let elapsed = motion.elapsed.as_millis();
    let progress = (elapsed.saturating_sub(240) as f32 / 460.0).min(1.0);
    let eased = progress * progress * (3.0 - 2.0 * progress);
    let mut protected: Vec<_> = app.chip_cue_areas.iter().map(|(_, rect)| *rect).collect();
    for (id, chip) in motion.chips.iter().enumerate() {
        let Some((label, color)) = settlement_label(chip.kind, chip.amount, elapsed) else {
            continue;
        };
        let from_x = centered_start(chip.from, &label);
        let to_x = centered_start(app.return_area, &label);
        let path = AnchorPath {
            from: Rect::new(from_x, chip.from.y, 1, 1),
            to: Rect::new(to_x, app.return_area.y, 1, 1),
            bend: Offset::default(),
        };
        let position = path.project(if chip.kind == ResultKind::Loss {
            0.0
        } else {
            eased
        });
        let Some((x, y)) = position else { continue };
        let x = x.round() as u16;
        let mut y = y.round() as u16;
        let width = Line::from(label.as_str()).width() as u16;
        if protected
            .iter()
            .any(|r| r.intersects(Rect::new(x, y, width, 1)))
        {
            y = y.saturating_add(1);
        }
        let footprint = Rect::new(x, y, width, 1);
        if footprint.intersection(frame.area()) != footprint
            || protected.iter().any(|r| r.intersects(footprint))
        {
            continue;
        }
        let style = Style::default().fg(color).bg(PANEL);
        let raster = rasterize_chip(ChipSpec {
            public_label: Some(&label),
            space: (width, 1),
            stack_edges: 0,
            styles: ChipStyles {
                face: style,
                rim: style,
                depth: style,
                label: style,
            },
        });
        let composition = Composition {
            clip: frame.area(),
            protected: &protected,
        };
        if raster.label_area().is_none()
            || raster
                .sprite(
                    (i32::from(x), i32::from(y)),
                    frame.buffer_mut(),
                    composition,
                )
                .is_none()
        {
            continue;
        }
        let mut payload = raster.buffer().clone();
        if chip.kind == ResultKind::Loss {
            fade_loss(&mut payload, motion.elapsed);
        }
        let clip = frame.area();
        let sprite = Sprite {
            public_buffer: &payload,
            origin: (i32::from(x), i32::from(y)),
            clip,
            layer: 1,
            id: id as u64,
        };
        compose(
            frame.buffer_mut(),
            &mut [sprite],
            Composition {
                clip,
                protected: &protected,
            },
        )
        .expect("one disclosed Craps carrier has a unique layer key");
        protected.push(footprint);
    }
}
fn return_tray(frame: &mut Frame, view: &TableView, area: Rect) -> Rect {
    frame.render_widget(Clear, area);
    let losses = view
        .settlements
        .iter()
        .filter(|s| s.kind == ResultKind::Loss)
        .count();
    let title = format!("RETURNED {}", money(view.last_return));
    if area.height == 1 {
        let label = format!("{title} · {losses} LOSSES");
        let label = if area.width >= Line::from(label.as_str()).width() as u16 + 12 {
            label
        } else {
            title
        };
        let width = area.width.min(48);
        let row = Rect::new(area.x + (area.width - width) / 2, area.y, width, 1);
        let columns = Layout::horizontal([
            Constraint::Length(Line::from(label.as_str()).width() as u16 + 1),
            Constraint::Min(1),
        ])
        .split(row);
        frame.render_widget(p(label, GOLD), columns[0]);
        return columns[1];
    }
    let block = panel(&title).title_alignment(Alignment::Center);
    let inside = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        p(format!("{losses} LOSSES"), MUTED).alignment(Alignment::Center),
        inside,
    );
    inside
}
fn collecting(app: &App, view: &TableView) -> bool {
    app.busy()
        && app.status() == "ROLL SETTLED"
        && view.settlements.iter().any(|s| match s.kind {
            ResultKind::Win | ResultKind::Loss | ResultKind::Push => true,
            ResultKind::Off | ResultKind::Travel | ResultKind::Unresolved => false,
        })
}
fn wide(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(if area.height >= 38 { 8 } else { 6 }),
        Constraint::Min(18),
        Constraint::Length(3),
        Constraint::Length(4),
        Constraint::Length(1),
    ])
    .split(area);
    header(frame, app, v, rows[0]);
    history(frame, v, rows[1]);
    stage(frame, app, v, rows[2]);
    let columns = Layout::horizontal([Constraint::Min(80), Constraint::Length(27)]).split(rows[3]);
    board(frame, app, v, columns[0]);
    if collecting(app, v) {
        let tray = Rect::new(
            columns[0].x + 1,
            columns[0].bottom() - 1,
            columns[0].width.saturating_sub(2),
            1,
        );
        app.return_area = return_tray(frame, v, tray);
    }
    rail(frame, app, v, columns[1]);
    detail(frame, app, rows[4]);
    controls(frame, app, v, rows[5]);
    footer(frame, rows[6]);
}
fn header(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    let block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(LINE));
    frame.render_widget(block, area);
    let cols = Layout::horizontal([
        Constraint::Min(25),
        Constraint::Length(22),
        Constraint::Length(23),
        Constraint::Length(25),
    ])
    .split(Rect::new(
        area.x + 1,
        area.y,
        area.width.saturating_sub(2),
        2,
    ));
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(vec![
                Span::styled("C R A P S", Style::default().fg(GOLD).bold()),
                Span::styled("   FIRST PERSON", Style::default().fg(MUTED)),
            ]),
            Line::from(if app.replay.is_some() {
                "CAPTURE REPLAY / OFFLINE"
            } else if app.easy {
                "EASY MODE  /  OFFLINE DEMO"
            } else {
                "FULL MODE  /  OFFLINE DEMO"
            })
            .fg(MUTED),
        ]),
        cols[0],
    );
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("DEMO BALANCE").fg(MUTED),
            Line::from(money(v.balance)).fg(WHITE).bold(),
        ]),
        cols[1],
    );
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("ON THE TABLE").fg(MUTED),
            Line::from(money(v.active_stake)).fg(GOLD).bold(),
        ]),
        cols[2],
    );
    frame.render_widget(
        p("[m] Mode  [L] Learn\n[s] Settings  [?] Help", MUTED),
        cols[3],
    );
}
fn history(frame: &mut Frame, v: &TableView, area: Rect) {
    let mut spans = vec![Span::styled(" ROLL HISTORY  ", Style::default().fg(MUTED))];
    if v.history.is_empty() {
        spans.push(Span::styled("No rolls yet", Style::default().fg(MUTED)));
    }
    for dice in v
        .history
        .iter()
        .rev()
        .take(((area.width.saturating_sub(20)) / 5) as usize)
    {
        let n = dice[0] + dice[1];
        spans.push(Span::styled(
            format!(" {n:>2} "),
            Style::default().fg(if n == 7 { RED } else { WHITE }),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
fn stage(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    let winner = winner_title(app, v);
    let block = if let Some(title) = winner.as_deref() {
        panel(title)
            .title_alignment(Alignment::Center)
            .border_style(Style::default().fg(GOLD))
    } else {
        panel("DICE")
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let c = Layout::horizontal([
        Constraint::Percentage(32),
        Constraint::Percentage(36),
        Constraint::Percentage(32),
    ])
    .split(inner);
    app.motion_area = if inner.height > 3 {
        Rect::new(c[1].x, inner.bottom() - 1, c[1].width, 1)
    } else {
        Rect::default()
    };
    let point = match v.point {
        Some(n) => format!("● ON  {n}"),
        None => "○ OFF".into(),
    };
    let dice = app.displayed_dice();
    let rolling = app.throw_progress().is_some_and(|n| n < 1.0);
    let label = if rolling {
        "Rolling…".into()
    } else {
        dice.map(|d| format!("{} + {} = {}", d[0], d[1], d[0] + d[1]))
            .unwrap_or_else(|| "Your next roll".into())
    };
    let round =
        v.roll_number + usize::from(matches!(app.status(), "DICE IN MOTION" | "DICE REVEALED"));
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(app.status()).fg(GOLD).bold(),
            Line::from(point).fg(WHITE),
            Line::from(if inner.height <= 3 && !rolling && dice.is_some() {
                format!("R{round:03} · {label}")
            } else {
                format!("Roll {round:03}")
            })
            .fg(MUTED),
        ])
        .alignment(Alignment::Center),
        c[0],
    );
    dice_pair(frame, app, c[1]);
    if inner.height > 3 {
        frame.render_widget(
            p(label, GOLD).alignment(Alignment::Center),
            Rect::new(c[1].x, inner.bottom() - 1, c[1].width, 1),
        );
    }
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("LAST ROLL NET").fg(MUTED),
            Line::from(money(v.last_net))
                .fg(if v.last_net < 0 { RED } else { GREEN })
                .bold(),
            Line::from(format!("Returned {}", money(v.last_return))).fg(MUTED),
        ])
        .alignment(Alignment::Center),
        c[2],
    );
    if inner.height < 6 {
        if let Some(elapsed) = impact_elapsed(app) {
            impact_outline(frame, area, elapsed);
        }
    }
}
fn impact_elapsed(app: &App) -> Option<std::time::Duration> {
    if app.reduced_motion {
        return None;
    }
    let elapsed = app.throw_elapsed()?;
    if !(1000..1220).contains(&elapsed.as_millis()) {
        return None;
    }
    Some(elapsed - std::time::Duration::from_millis(1000))
}
fn impact_outline(frame: &mut Frame, area: Rect, elapsed: std::time::Duration) {
    for edge in [
        Rect::new(area.x, area.y, area.width, 1),
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
        Rect::new(area.x, area.y + 1, 1, area.height.saturating_sub(2)),
        Rect::new(
            area.right() - 1,
            area.y + 1,
            1,
            area.height.saturating_sub(2),
        ),
    ] {
        let mut pulse = fx::fade_from_fg(GOLD, (220, Interpolation::SineOut));
        pulse.process(elapsed.into(), frame.buffer_mut(), edge);
    }
}
fn inline_chip_locations(app: &mut App, view: &TableView, bet: Bet, area: Rect) {
    for wager in &view.bets {
        if wager.bet != bet {
            continue;
        }
        let pending = match wager.bet {
            Bet::Come | Bet::DontCome => wager.point.is_none(),
            Bet::Pass
            | Bet::DontPass
            | Bet::Win(_)
            | Bet::Lose(_)
            | Bet::Hard(_)
            | Bet::Field
            | Bet::Seven
            | Bet::Craps
            | Bet::Two
            | Bet::Three
            | Bet::Eleven
            | Bet::Twelve
            | Bet::Ce => true,
        };
        if pending {
            app.chip_locations.insert(wager.id, (area, wager.point, 0));
        }
    }
}
fn dice_pair(frame: &mut Frame, app: &App, area: Rect) {
    let available = area.height.saturating_sub(u16::from(area.height > 3));
    let height = if available >= 5 { 5 } else { 3 };
    let padding = area.width.saturating_sub(21) / 2;
    let left = area.x + padding;
    let margin = padding.min(8);
    let distance = app.throw_progress().map_or(0, |progress| {
        (f32::from(margin) * (1.0 - progress).powi(3)).round() as u16
    });
    let dice = app.displayed_dice();
    for (index, x) in [left - distance, left + 12 + distance]
        .into_iter()
        .enumerate()
    {
        let rect = Rect::new(x, area.y, 9, height);
        draw_die(frame, rect, dice.map(|values| values[index]));
        if height == 5 {
            if let Some(elapsed) = impact_elapsed(app) {
                impact_outline(frame, rect, elapsed);
            }
        }
    }
}
fn winner_title(app: &App, view: &TableView) -> Option<String> {
    if app.busy() && app.status() != "ROLL SETTLED" {
        return None;
    }
    if !view.settlements.iter().any(|s| s.kind == ResultKind::Win) {
        return None;
    }
    Some(format!("YOU WIN {} · RETURNED", money(view.last_return)))
}
fn draw_die(frame: &mut Frame, area: Rect, value: Option<u8>) {
    let lines = match value {
        Some(1) => ["       ", "   ●   ", "       "],
        Some(2) => [" ●     ", "       ", "     ● "],
        Some(3) => [" ●     ", "   ●   ", "     ● "],
        Some(4) => [" ●   ● ", "       ", " ●   ● "],
        Some(5) => [" ●   ● ", "   ●   ", " ●   ● "],
        Some(6) => [" ●   ● ", " ●   ● ", " ●   ● "],
        Some(0 | 7..=u8::MAX) | None => ["       ", "   ?   ", "       "],
    };
    let block = Block::default()
        .borders(if area.height >= 5 {
            Borders::ALL
        } else {
            Borders::NONE
        })
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(RED));
    frame.render_widget(
        Paragraph::new(lines.join("\n"))
            .block(block)
            .alignment(Alignment::Center)
            .style(Style::default().fg(WHITE).bg(Color::Rgb(139, 45, 39))),
        area,
    );
}
fn board(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    let block = panel(if app.easy { "EASY TABLE" } else { "FULL TABLE" });
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Block::default().style(Style::default().bg(FELT)), inner);
    let cols = Layout::horizontal([Constraint::Min(45), Constraint::Length(26)]).split(inner);
    let rows = Layout::vertical([
        Constraint::Length(5),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(if inner.height < 20 { 2 } else { 3 }),
        Constraint::Length(if inner.height < 20 { 1 } else { 2 }),
        Constraint::Length(if inner.height < 18 { 1 } else { 2 }),
        Constraint::Length(if inner.height < 18 { 1 } else { 2 }),
    ])
    .split(cols[0]);
    let num = Layout::horizontal(POINTS.map(|_| Constraint::Ratio(1, 6))).split(rows[0]);
    for (i, n) in POINTS.into_iter().enumerate() {
        let contracts = v
            .bets
            .iter()
            .filter(|w| w.point == Some(n) && matches!(w.bet, Bet::Come | Bet::DontCome))
            .collect::<Vec<_>>();
        frame.render_widget(
            p(
                format!(
                    "{} {n}{}",
                    if v.point == Some(n) { "●" } else { " " },
                    if contracts.len() > 2 {
                        format!(" +{}", contracts.len() - 2)
                    } else {
                        String::new()
                    }
                ),
                if v.point == Some(n) { GOLD } else { WHITE },
            )
            .alignment(Alignment::Center),
            Rect::new(num[i].x, num[i].y, num[i].width, 1),
        );
        for (j, w) in contracts.iter().take(2).enumerate() {
            let base = Rect::new(num[i].x, num[i].y + 1 + j as u16 * 2, num[i].width, 1);
            if base.y >= num[i].bottom() {
                break;
            }
            frame.render_widget(
                p(
                    format!(
                        "{}●{}",
                        if w.bet == Bet::Come { "C" } else { "DC" },
                        compact_money(w.stake)
                    ),
                    if w.bet == Bet::Come { GREEN } else { RED },
                )
                .alignment(Alignment::Center),
                base,
            );
            app.chip_locations.insert(
                w.id,
                (base, w.point, if w.bet == Bet::Come { 1 } else { 2 }),
            );
            if base.y + 1 < num[i].bottom() {
                let odds = Rect::new(base.x, base.y + 1, base.width, 1);
                frame.render_widget(p(odds_label(w), GOLD).alignment(Alignment::Center), odds);
                hit(app, odds, Target::Odds(w.id));
                if w.odds > 0 {
                    let width = odds_label(w).chars().count() as u16;
                    app.chip_cue_areas.push((
                        Target::Odds(w.id),
                        Rect::new(
                            odds.x + odds.width.saturating_sub(width) / 2,
                            odds.y,
                            width,
                            1,
                        ),
                    ));
                }
            }
        }
    }
    let lose = Layout::horizontal(POINTS.map(|_| Constraint::Ratio(1, 6))).split(rows[1]);
    let win = Layout::horizontal(POINTS.map(|_| Constraint::Ratio(1, 6))).split(rows[2]);
    for (i, n) in POINTS.into_iter().enumerate() {
        if app.easy {
            frame.render_widget(p(" ", MUTED), lose[i]);
        } else {
            spot(frame, app, v, Bet::Lose(n), lose[i], Some("LOSE"));
        }
        spot(frame, app, v, Bet::Win(n), win[i], Some("WIN"));
    }
    let come =
        Layout::horizontal([Constraint::Percentage(30), Constraint::Percentage(70)]).split(rows[3]);
    if app.easy {
        frame.render_widget(
            p("ROLL A NUMBER BEFORE 7", GOLD).alignment(Alignment::Center),
            rows[3],
        );
    } else {
        spot(frame, app, v, Bet::DontCome, come[0], None);
        spot(frame, app, v, Bet::Come, come[1], None);
    }
    let field = Layout::horizontal([Constraint::Length(26), Constraint::Min(1)]).split(rows[4]);
    spot(frame, app, v, Bet::Field, field[0], Some("FIELD"));
    if field[0].height >= 2 {
        frame.render_widget(
            p("2 3 4 9 10 11 12", MUTED).alignment(Alignment::Center),
            Rect::new(
                field[0].x + 1,
                field[0].y + 1,
                field[0].width.saturating_sub(2),
                1,
            ),
        );
    }
    frame.render_widget(
        p(
            format!(
                "{} wagers · {}\no inspect contracts / odds",
                v.bets.len(),
                money(v.active_stake)
            ),
            MUTED,
        ),
        field[1],
    );
    if !app.easy {
        spot(frame, app, v, Bet::DontPass, rows[5], None);
        spot(frame, app, v, Bet::Pass, rows[6], None);
    }
    let props = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(if inner.height < 18 { 1 } else { 3 }),
    ])
    .split(cols[1]);
    let hard1 = Layout::horizontal([Constraint::Ratio(1, 2); 2]).split(props[0]);
    let hard2 = Layout::horizontal([Constraint::Ratio(1, 2); 2]).split(props[1]);
    if !app.easy {
        spot(frame, app, v, Bet::Hard(4), hard1[0], None);
        spot(frame, app, v, Bet::Hard(6), hard1[1], None);
        spot(frame, app, v, Bet::Hard(8), hard2[0], None);
        spot(frame, app, v, Bet::Hard(10), hard2[1], None);
    }
    let a = Layout::horizontal([Constraint::Ratio(1, 2); 2]).split(props[2]);
    spot(frame, app, v, Bet::Seven, a[0], None);
    if !app.easy {
        spot(frame, app, v, Bet::Craps, a[1], None);
    }
    let b = Layout::horizontal([Constraint::Ratio(1, 2); 2]).split(props[3]);
    spot(frame, app, v, Bet::Two, b[0], None);
    spot(frame, app, v, Bet::Three, b[1], None);
    let c = Layout::horizontal([Constraint::Ratio(1, 2); 2]).split(props[4]);
    spot(frame, app, v, Bet::Eleven, c[0], None);
    spot(frame, app, v, Bet::Twelve, c[1], None);
    if !app.easy {
        spot(frame, app, v, Bet::Ce, props[5], None);
    }
}
fn spot(
    frame: &mut Frame,
    app: &mut App,
    v: &TableView,
    bet: Bet,
    area: Rect,
    label: Option<&str>,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let selected = app.selected == bet;
    let disabled = app.table.availability(bet).is_err();
    let held: Money = v
        .bets
        .iter()
        .filter(|w| {
            w.bet == bet && (!matches!(bet, Bet::Come | Bet::DontCome) || w.point.is_none())
        })
        .map(|w| w.stake)
        .sum();
    let parent = v
        .bets
        .iter()
        .find(|w| w.bet == bet && matches!(bet, Bet::Pass | Bet::DontPass) && w.point.is_some());
    let settled = v.settlements.iter().find(|s| s.bet == bet).map(|s| s.kind);
    let base_color = if matches!(bet, Bet::DontPass | Bet::DontCome | Bet::Lose(_)) {
        RED
    } else {
        WHITE
    };
    let color = if selected {
        GOLD
    } else if disabled && held == 0 {
        MUTED
    } else {
        base_color
    };
    let border = if selected {
        GOLD
    } else if held > 0 {
        GREEN
    } else {
        LINE
    };
    let mut title = label.map(str::to_owned).unwrap_or_else(|| bet.short());
    if selected {
        title = format!("› {title}");
    }
    let off = (app.table.off_next || (app.table.off_come_out && v.point.is_none()))
        && matches!(bet, Bet::Win(_) | Bet::Lose(_) | Bet::Hard(_));
    if held > 0 && off {
        title.push_str(" OFF");
    }
    let block = Block::default()
        .title(if area.height > 2 {
            title.clone()
        } else {
            String::new()
        })
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border))
        .style(Style::default().bg(if selected { FELT_LIGHT } else { FELT }));
    let inside = block.inner(area);
    frame.render_widget(block, area);
    let amount = if held > 0 {
        if let Some(w) = parent {
            format!("●{} {}", compact_money(held), odds_label(w))
        } else {
            format!("●{}", compact_money(held))
        }
    } else if settled == Some(ResultKind::Win) {
        "WIN".into()
    } else if settled == Some(ResultKind::Loss) {
        "LOSS".into()
    } else {
        bet.ratio_label()
    };
    frame.render_widget(
        p(amount.clone(), if held > 0 { GOLD } else { color }).alignment(Alignment::Center),
        inside,
    );
    if held > 0 && inside.height > 0 {
        let chip_width = format!("●{}", compact_money(held)).chars().count() as u16;
        let chip_area = Rect::new(
            centered_start(inside, &amount),
            inside.y,
            chip_width.min(inside.width),
            1,
        );
        frame.render_widget(
            p(format!("●{}", compact_money(held)), GOLD).style(Style::default().bg(PANEL)),
            chip_area,
        );
        app.chip_cue_areas.push((Target::Bet(bet), chip_area));
    }
    for w in v.bets.iter().filter(|w| {
        w.bet == bet && (!matches!(bet, Bet::Come | Bet::DontCome) || w.point.is_none())
    }) {
        let anchor = Rect::new(
            area.x + 1,
            if inside.height > 0 { inside.y } else { area.y },
            area.width.saturating_sub(2),
            1,
        );
        app.chip_locations.insert(w.id, (anchor, w.point, 0));
    }
    let mut inline_odds = None;
    // Short spots keep names and chips inline when their bordered inner height is zero.
    if area.height <= 2 {
        let label = format!(
            " {}{}  {} ",
            if selected { "› " } else { "" },
            bet.short(),
            if held > 0 || matches!(settled, Some(ResultKind::Win | ResultKind::Loss)) {
                amount.clone()
            } else if area.width < 32 {
                "—".into()
            } else {
                bet.ratio_label()
            }
        );
        let row = Rect::new(area.x + 1, area.y, area.width.saturating_sub(2), 1);
        frame.render_widget(p(&label, color).alignment(Alignment::Center), row);
        if held > 0 {
            let chip = format!("●{}", compact_money(held));
            let prefix = Line::from(label.split('●').next().unwrap()).width() as u16;
            let left = centered_start(row, &label) + prefix;
            let chip_area = Rect::new(left, row.y, chip.chars().count() as u16, 1);
            frame.render_widget(p(chip, GOLD).style(Style::default().bg(PANEL)), chip_area);
            app.chip_cue_areas.push((Target::Bet(bet), chip_area));
            inline_chip_locations(app, v, bet, chip_area);
        }
        if let Some(w) = parent {
            let odds = odds_label(w);
            if let Some(offset) = label.find(&odds) {
                let left = centered_start(row, &label);
                inline_odds = Some(Rect::new(
                    left + Line::from(&label[..offset]).width() as u16,
                    row.y,
                    odds.chars().count() as u16,
                    1,
                ));
            }
        }
    }
    hit(app, area, Target::Bet(bet));
    if let Some(w) = parent {
        if let Some(badge) = inline_odds {
            frame.render_widget(p(odds_label(w), GOLD), badge);
            hit(app, badge, Target::Odds(w.id));
            if w.odds > 0 {
                let width = odds_label(w).chars().count() as u16;
                app.chip_cue_areas.push((
                    Target::Odds(w.id),
                    Rect::new(badge.right().saturating_sub(width), badge.y, width, 1),
                ));
            }
        } else if inside.height > 0 {
            let label_width = odds_label(w).chars().count() as u16;
            let text_width = amount.chars().count() as u16;
            let left = centered_start(inside, &amount);
            let badge = Rect::new(left + text_width - label_width, inside.y, label_width, 1);
            hit(app, badge, Target::Odds(w.id));
            if w.odds > 0 {
                app.chip_cue_areas.push((Target::Odds(w.id), badge));
            }
        }
    }
}
fn rail(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    if app.show_wager_book {
        let block = panel("YOUR BETS · n numbers");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let mut lines = vec![Line::from(format!(
            "{} active · {}",
            money(v.active_stake),
            v.bets.len()
        ))
        .fg(GOLD)];
        let capacity = inner.height.saturating_sub(2) as usize / 2;
        for w in v.bets.iter().take(capacity) {
            lines.push(
                Line::from(format!(
                    "#{} {}{}",
                    w.id,
                    w.bet.short(),
                    w.point.map_or(String::new(), |p| format!(" @{p}"))
                ))
                .fg(if w.bet.dark() { RED } else { WHITE }),
            );
            lines.push(
                Line::from(format!(
                    " ●{}  O●{}",
                    compact_money(w.stake),
                    compact_money(w.odds)
                ))
                .fg(GOLD),
            );
        }
        if v.bets.len() > capacity {
            lines.push(
                Line::from(format!("+{} more · o inspect all", v.bets.len() - capacity)).fg(MUTED),
            );
        } else {
            lines.push(Line::from("o odds/details · n numbers").fg(MUTED));
        }
        frame.render_widget(Paragraph::new(lines), inner);
        return;
    }
    let block = panel("MY NUMBERS");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    for (i, n) in (2..=12).enumerate() {
        if i as u16 >= inner.height {
            return;
        }
        let net = app.table.net_for(n);
        let row = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!(" {n:>2} "),
                    Style::default().fg(if v.point == Some(n) { GOLD } else { WHITE }),
                ),
                Span::styled(
                    format!("{:>12}", money(net)),
                    Style::default().fg(if net < 0 {
                        RED
                    } else if net > 0 {
                        GREEN
                    } else {
                        MUTED
                    }),
                ),
            ])),
            row,
        );
        hit(app, row, Target::Number(n));
    }
    if inner.height > 12 {
        frame.render_widget(
            p(
                "Net if rolled, easy dice.\nHardways depend on pairs.\nClick a number to bet.",
                MUTED,
            )
            .wrap(Wrap { trim: false }),
            Rect::new(inner.x + 1, inner.y + 12, inner.width.saturating_sub(2), 3),
        );
    }
    if inner.height > 16 {
        frame.render_widget(
            p(
                format!(
                    "[o] CONTRACTS  {}\n[K] Keep winners  {}\n[t] Sit out next  {}",
                    v.bets.len(),
                    if app.table.keep_winners { "ON" } else { "off" },
                    if app.table.off_next { "ON" } else { "off" }
                ),
                MUTED,
            ),
            Rect::new(inner.x + 1, inner.y + 16, inner.width.saturating_sub(2), 3),
        );
    }
}
fn detail(frame: &mut Frame, app: &App, area: Rect) {
    let label = format!(
        "{}  ·  {} profit  ·  limit {}",
        app.selected.label(),
        app.selected.ratio_label(),
        money(app.selected.limit())
    );
    let availability = app
        .table
        .availability(app.selected)
        .err()
        .unwrap_or_else(|| app.selected.explanation());
    let instruction = if app.busy() {
        Line::from(label).fg(GOLD)
    } else {
        match app.preview_book() {
            Ok(quotes) if !quotes.is_empty() => {
                crate::economy::quote_ui::books_line(&Ok(quotes), area.width.saturating_sub(2))
            }
            Ok(_) | Err(_) => Line::from(label).fg(GOLD),
        }
    };
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(Rect::new(
        area.x + 1,
        area.y,
        area.width.saturating_sub(2),
        area.height,
    ));
    frame.render_widget(Paragraph::new(instruction), rows[0]);
    frame.render_widget(
        Paragraph::new(Line::from(availability).fg(MUTED)).wrap(Wrap { trim: true }),
        rows[1],
    );
    let status_color = if app.refusal.as_deref() == Some(app.message.as_str()) {
        RED
    } else {
        WHITE
    };
    frame.render_widget(p(app.message.clone(), status_color), rows[2]);
}
fn controls(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    let rows = Layout::vertical([Constraint::Length(3), Constraint::Length(1)]).split(area);
    let cols = Layout::horizontal([
        Constraint::Length(8),
        Constraint::Length(8),
        Constraint::Min(45),
        Constraint::Length(8),
        Constraint::Length(8),
        Constraint::Length(14),
    ])
    .split(rows[0]);
    button(frame, app, "UNDO u", Target::Undo, cols[0], false);
    button(frame, app, "2× d", Target::Double, cols[1], false);
    if collecting(app, v) {
        return_tray(frame, v, cols[2]);
    } else {
        let chips = Layout::horizontal(CHIPS.map(|_| Constraint::Ratio(1, 7))).split(cols[2]);
        for (i, value) in CHIPS.into_iter().enumerate() {
            button(
                frame,
                app,
                &compact_money(value),
                Target::Chip(i),
                chips[i],
                i == app.chip,
            );
        }
    }
    button(frame, app, "REBET r", Target::Repeat, cols[3], false);
    button(frame, app, "CLEAR c", Target::Clear, cols[4], false);
    button(
        frame,
        app,
        if app.busy() {
            "SKIP space"
        } else {
            "ROLL space"
        },
        Target::Roll,
        cols[5],
        true,
    );
    frame.render_widget(p(" b bets → shortcut → Enter · i chips · O ADD ODDS · space roll · o contracts · F1 games · F3 themes · q exit",MUTED),rows[1]);
}
fn button(frame: &mut Frame, app: &mut App, label: &str, target: Target, area: Rect, active: bool) {
    frame.render_widget(
        p(label, if active { BG } else { GOLD })
            .alignment(Alignment::Center)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(if active { GOLD } else { LINE }))
                    .style(Style::default().bg(if active { GOLD } else { PANEL })),
            ),
        area,
    );
    hit(app, area, target);
}
fn footer(frame: &mut Frame, area: Rect) {
    crate::presentation::render_local_controls(frame, area, &[" LOCAL PLAY MONEY · OFFLINE DEMO"]);
}
fn compact(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(5),
        Constraint::Min(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .split(area);
    frame.render_widget(
        p(
            format!(
                "CRAPS  /  {}  /  OFFLINE DEMO\nBalance {}   Table {}   Point {}\n{} wagers · o positions / odds · F3 themes",
                if app.easy { "EASY" } else { "FULL" },
                money(v.balance),
                money(v.active_stake),
                v.point.map_or("OFF".into(), |n| n.to_string()),
                v.bets.len()
            ),
            GOLD,
        ),
        rows[0],
    );
    history(frame, v, rows[1]);
    stage(frame, app, v, rows[2]);
    let bets = app.visible_bets();
    let selected = bets.iter().position(|b| *b == app.selected).unwrap_or(0);
    let capacity = (rows[3].height / 3).max(1) as usize * 4;
    let start = selected / capacity * capacity;
    let grid_rows =
        Layout::vertical((0..(rows[3].height / 3).max(1)).map(|_| Constraint::Length(3)))
            .split(rows[3]);
    for (row, rect) in grid_rows.iter().enumerate() {
        let cols = Layout::horizontal([Constraint::Ratio(1, 4); 4]).split(*rect);
        for (i, col) in cols.iter().enumerate() {
            if let Some(bet) = bets.get(start + row * 4 + i) {
                spot(frame, app, v, *bet, *col, None);
            }
        }
    }
    let contracts = v
        .bets
        .iter()
        .filter(|w| matches!(w.bet, Bet::Come | Bet::DontCome) && w.point.is_some())
        .collect::<Vec<_>>();
    frame.render_widget(
        p(
            if contracts.len() > 2 {
                format!("OWN POINTS · +{} via o", contracts.len() - 2)
            } else {
                "OWN POINTS · o inspect".into()
            },
            GOLD,
        ),
        Rect::new(rows[4].x, rows[4].y, rows[4].width, 1),
    );
    for (i, w) in contracts.iter().take(2).enumerate() {
        let row = Rect::new(rows[4].x, rows[4].y + 1 + i as u16, rows[4].width, 1);
        let cols = Layout::horizontal([Constraint::Ratio(1, 4); 4]).split(row);
        let name = format!(
            "{} @{}",
            if w.bet == Bet::Come {
                "COME"
            } else {
                "DON'T COME"
            },
            w.point.unwrap()
        );
        frame.render_widget(p(name, GOLD), cols[0]);
        frame.render_widget(p(odds_label(w), GOLD), cols[1]);
        hit(app, cols[1], Target::Odds(w.id));
        if w.odds > 0 {
            app.chip_cue_areas.push((
                Target::Odds(w.id),
                Rect::new(
                    cols[1].x,
                    cols[1].y,
                    odds_label(w).chars().count() as u16,
                    1,
                ),
            ));
        }
        // Each family descends in its original betting column. Fixed names
        // and odds stay in the two left columns, outside both flight paths.
        let lane = cols[if w.bet == Bet::Come { 2 } else { 3 }];
        let anchor = Rect::new(lane.x + 1, lane.y, lane.width.saturating_sub(2), 1);
        frame.render_widget(
            p(format!("●{}", compact_money(w.stake)), GOLD).alignment(Alignment::Center),
            anchor,
        );
        app.chip_locations.insert(w.id, (anchor, w.point, 0));
    }
    detail(frame, app, rows[5]);
    frame.render_widget(p(format!("Chip {}  b bets  i chips  Enter place  space roll\nu undo  d double  r rebet  c clear  O ADD ODDS\nm mode  L learn  s settings  ? help  F1 games  F3 themes  q quit",money(app.chip_amount())),MUTED),rows[6]);
    footer(frame, rows[7]);
    if collecting(app, v) {
        let header = Rect::new(rows[4].x, rows[4].y, rows[4].width, 1);
        let columns =
            Layout::horizontal([Constraint::Length(27), Constraint::Min(1)]).split(header);
        app.return_area = return_tray(frame, v, columns[1]);
    }
}
fn overlay(frame: &mut Frame, app: &mut App, v: &TableView, area: Rect) {
    let width = area.width.saturating_sub(6).min(88);
    let height = area.height.saturating_sub(4).min(26);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    app.hits.clear();
    let (title, lines) = match app.overlay {
        Overlay::Help => (
            "CONTROLS",
            vec![
                "Arrows: move across table   Tab / Shift-Tab: visit every bet".into(),
                "Enter / +: place selected chip   1–7 or [ / ]: select chip".into(),
                "b: bet menu; type p/dp/c/dc/w4/l6/h8/f/7/x/2/3/11/12/e, Enter places".into(),
                "i: shared chip selector; 1–7 highlights, Enter confirms".into(),
                "Mouse: click spot to place; right-click to remove; wheel chips".into(),
                "space: roll / skip animation   u: undo betting edit".into(),
                "d: double editable bets   r: repeat available previous bets".into(),
                "c: clear removable bets   x: remove selected wager".into(),
                "o: contracts; b opens odds menu; p/dp/c5/dc5 then Enter adds chip".into(),
                "O: direct odds menu · i selects chip before opening odds".into(),
                "v: last roll results by contract, with stake / return / net".into(),
                "m: full/easy mode   L: Learn Craps   s: table settings".into(),
                "K: keep winning bets   t: skip next optional multi-roll bets".into(),
                "s then b: off during come-out; F1: switch games, preserving this session".into(),
                "".into(),
                "This is an offline study with local play money.".into(),
                "PaperRNG engine, authenticated entropy and money flows are stage two.".into(),
                "Profit rounding and some server settings remain unverified.".into(),
                "Esc closes · q exits · Ctrl-C exits".into(),
            ],
        ),
        Overlay::Settings => (
            "TABLE SETTINGS",
            vec![
                format!(
                    "[k] Keep Winning Bets         {}",
                    onoff(app.table.keep_winners)
                ),
                "    Eligible winning spots are re-staked after settlement.".into(),
                format!(
                    "[t] Off for the next roll     {}",
                    onoff(app.table.off_next)
                ),
                "    Applies to Place to Win / Lose and Hardways here.".into(),
                format!(
                    "[b] Off during come-out       {}",
                    onoff(app.table.off_come_out)
                ),
                format!(
                    "[a] Reduced motion            {}",
                    onoff(app.reduced_motion)
                ),
                "    Reveal and settle immediately; same dice and economics.".into(),
                "".into(),
                "Roll animation: throw → reveal → settle → betting.".into(),
                "No autoplay; every roll needs an explicit input.".into(),
                "".into(),
                "Esc returns to table.".into(),
            ],
        ),
        Overlay::Learn => {
            let mut lines = vec![
                format!(
                    "{}   Profit {}",
                    app.selected.label(),
                    app.selected.ratio_label()
                ),
                "".into(),
                app.selected.explanation(),
                "".into(),
                format!(
                    "Choose total: {}     Doubles: {}",
                    app.tutorial_total,
                    onoff(app.tutorial_hard)
                ),
                format!(
                    "Contract point: {}",
                    app.tutorial_point
                        .map_or("opening roll".into(), |p| p.to_string())
                ),
                "↑ / ↓ total    d doubles    Enter rolls    r resets contract".into(),
                "← / → or Tab changes bet; L / Esc returns to the table.".into(),
                "".into(),
            ];
            if let Some(result) = &app.tutorial_result {
                lines.push(result.clone());
            }
            lines.push("".into());
            lines.push("Learning does not change your balance or existing contracts.".into());
            ("LEARN CRAPS", lines)
        }
        Overlay::Contracts => {
            let mut lines = vec![
                "[b] ADD ODDS MENU · p/dp/c5/dc5 then Enter · O opens directly".into(),
                "↑ / ↓ select   Enter / o add odds   d remove odds   x remove bet".into(),
                "Odds maximum: base stake × 1. Established contracts remain WORKING here.".into(),
                format!(
                    "Selected chip ●{} · Esc then i changes chip",
                    money(app.chip_amount())
                ),
                "".into(),
            ];
            let capacity = height.saturating_sub(11).max(1) as usize;
            let start = app.contract_cursor.saturating_sub(capacity - 1);
            for (i, w) in v.bets.iter().enumerate().skip(start).take(capacity) {
                lines.push(format!(
                    "{} {:<20} ●{}   point {:>3}   odds O●{}",
                    if i == app.contract_cursor { "›" } else { " " },
                    w.bet.label(),
                    money(w.stake),
                    w.point.map_or("—".into(), |n| n.to_string()),
                    money(w.odds)
                ));
            }
            if v.bets.is_empty() {
                lines.push("No active wagers. Place a bet on the table.".into());
            }
            lines.push("".into());
            lines.push(app.message.clone());
            ("ACTIVE CONTRACTS", lines)
        }
        Overlay::Results => {
            let mut lines = vec![
                format!(
                    "Returned {}   Net {}",
                    money(v.last_return),
                    money(v.last_net)
                ),
                "↑ / ↓ scroll · Esc returns".into(),
                "".into(),
            ];
            let capacity = height.saturating_sub(9).max(1) as usize;
            let start = app.result_cursor.saturating_sub(capacity - 1);
            for (i, s) in v.settlements.iter().enumerate().skip(start).take(capacity) {
                lines.push(format!(
                    "{} #{} {} {:?} · stake {} + odds {} · return {} · net {}",
                    if i == app.result_cursor { "›" } else { " " },
                    s.id,
                    s.bet.label(),
                    s.kind,
                    money(s.stake),
                    money(s.odds),
                    money(s.gross_return),
                    money(s.net)
                ));
            }
            if v.settlements.is_empty() {
                lines.push("No settled roll yet.".into());
            }
            ("ROLL RESULTS", lines)
        }
        Overlay::None => unreachable!(),
    };
    let block = panel(title);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    frame.render_widget(
        Paragraph::new(lines.into_iter().map(Line::from).collect::<Vec<_>>())
            .style(Style::default().fg(WHITE))
            .wrap(Wrap { trim: false }),
        Rect::new(
            inner.x + 1,
            inner.y + 1,
            inner.width.saturating_sub(2),
            inner.height.saturating_sub(2),
        ),
    );
    hit(
        app,
        Rect::new(rect.right().saturating_sub(6), rect.y, 5, 1),
        Target::Close,
    );
    frame.render_widget(
        p("[Esc]", GOLD),
        Rect::new(rect.right().saturating_sub(6), rect.y, 5, 1),
    );
}
/// A chip's denomination or badge on the felt: a number without the currency symbol.
pub(crate) fn compact_money(value: Money) -> String {
    if value % 100 == 0 {
        (value / 100).to_string()
    } else {
        crate::presentation::figure(value)
    }
}
fn onoff(value: bool) -> &'static str {
    if value {
        "ON"
    } else {
        "off"
    }
}
