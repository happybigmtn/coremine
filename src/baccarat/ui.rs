use super::{
    app::App,
    rules::{money, score, Bet, Winner, CHIPS},
};
use crate::{
    navigation::render_popup,
    presentation::{card_tile, panel, text, BG, FELT, GOLD, GREEN, MUTED, PANEL, RED, WHITE},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
use tachyonfx::{fx, Interpolation};
pub fn render(frame: &mut Frame, app: &mut App) {
    render_with_elapsed(frame, app, std::time::Duration::ZERO);
}
pub fn render_with_elapsed(frame: &mut Frame, app: &mut App, elapsed: std::time::Duration) {
    let area = frame.area();
    app.protected_board_areas.clear();
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        frame.render_widget(
            text(
                "BACCARAT · OFFLINE REFERENCE\nResize to at least 64 × 22.\nF1 games · F3 themes · q quit",
                GOLD,
            ),
            area,
        );
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(4),
        Constraint::Length(if area.height < 32 { 12 } else { 16 }),
        Constraint::Min(2),
        Constraint::Length(if area.height < 32 { 0 } else { 4 }),
        Constraint::Length(if area.height < 32 { 2 } else { 3 }),
        Constraint::Length(2),
    ])
    .split(area);
    let t = app.table();
    let gross: i64 = t.settlements.iter().map(|s| s.gross).sum();
    let net: i64 = t.settlements.iter().map(|s| s.net).sum();
    let mode = if app.replay.is_some() {
        "CAPTURE REPLAY / OFFLINE"
    } else {
        "OFFLINE REFERENCE"
    };
    let identity = format!(
        "BACCARAT · {} · TABLE {} · {}",
        mode,
        (b'A' + app.table_index as u8) as char,
        if t.no_commission {
            "No Commission"
        } else {
            "Commission"
        }
    );
    let last = t.completed.map_or_else(
        || "No completed hand".into(),
        |m| format!("Last R{}", m.round),
    );
    if area.width < 110 {
        frame.render_widget(
            text(
                format!(
                    "Balance {} · Active {}\n{last} · Returned {} · Net {}",
                    money(t.balance),
                    money(t.active()),
                    money(gross),
                    money(net)
                ),
                WHITE,
            )
            .block(panel(&identity)),
            rows[0],
        );
    } else {
        frame.render_widget(
            text(
                format!(
                    "{identity}\nBalance {}  Active {}  {last} · Returned {}  Net {}",
                    money(t.balance),
                    money(t.active()),
                    money(gross),
                    money(net)
                ),
                WHITE,
            )
            .block(panel("FIRST PERSON / LOCAL AUTHORITY")),
            rows[0],
        );
    }
    // Cards occupy the upper stage; the source-observed wager grid stays below.
    let stage = Layout::vertical([
        Constraint::Length(if area.height < 32 { 6 } else { 8 }),
        Constraint::Min(6),
    ])
    .split(rows[1]);
    let card_cols = Layout::horizontal([Constraint::Percentage(50); 2]).split(stage[0]);
    app.motion_area = stage[0];
    let n = app.revealed_cards();
    let hand = app.visible_hand().cloned();
    let public_result = hand
        .as_ref()
        .filter(|h| n >= h.player.len() + h.banker.len());
    let elapsed_ms = app
        .reveal
        .as_ref()
        .map_or(u128::MAX, |r| r.elapsed.as_millis());
    let old_faces = app.presented_faces;
    let collection_progress = app.card_collection_progress();
    let mut collecting_cards = Vec::new();
    for (i, column) in card_cols.iter().enumerate() {
        let color = if i == 0 { GREEN } else { RED };
        let winner = public_result
            .is_some_and(|h| matches!((i, h.winner), (0, Winner::Player) | (1, Winner::Banker)));
        let title = format!(
            "{}{}",
            if i == 0 { "PLAYER" } else { "BANKER" },
            if winner { " · WINS" } else { "" }
        );
        let block = panel(&title).border_style(if winner {
            Style::default().fg(GOLD).bold()
        } else {
            Style::default().fg(color)
        });
        let inner = block.inner(*column);
        frame.render_widget(block, *column);
        if let Some(h) = &hand {
            let cards = if i == 0 { &h.player } else { &h.banker };
            let mut revealed = vec![];
            let width = if inner.width >= 31 && inner.height >= 6 {
                9
            } else {
                7
            };
            let height = if width == 9 { 5 } else { 3 };
            let gap = if inner.width < 31 { 1 } else { 2 };
            // Reserve all three slots before dealing; spacing must not reveal
            // whether the unseen hand will receive a third card.
            let total_width = 3 * width + 2 * gap;
            let start_x = inner.x + inner.width.saturating_sub(total_width) / 2;
            for (j, c) in cards.iter().enumerate() {
                let deal_order = match (j, i) {
                    (0, 0) => 0,
                    (0, 1) => 1,
                    (1, 0) => 2,
                    (1, 1) => 3,
                    (2, 0) => 4,
                    _ => {
                        if h.player.len() == 3 {
                            5
                        } else {
                            4
                        }
                    }
                };
                let reveal_order = match (j, i) {
                    (0, 0) => 0,
                    (1, 0) => 1,
                    (0, 1) => 2,
                    (1, 1) => 3,
                    (2, 0) => 4,
                    _ => {
                        if h.player.len() == 3 {
                            5
                        } else {
                            4
                        }
                    }
                };
                let face = !app.busy() || reveal_order < n;
                if face {
                    revealed.push(*c);
                }
                if app.cards_collected() {
                    continue;
                }
                if !face && deal_order >= app.dealt_cards() {
                    continue;
                }
                let arrival_at = u128::from(super::timing::arrival_at(deal_order));
                let drift = if !app.reduced_motion && !face && elapsed_ms < arrival_at + 120 {
                    1
                } else {
                    0
                };
                // The captured table puts Player's third card to the left,
                // Banker's to the right. Reserve these slots before revealing
                // whether a third card will be dealt.
                let slot = if i == 0 { [1, 2, 0][j] } else { j };
                let mut rect = Rect::new(
                    (start_x + slot as u16 * (width + gap) + drift)
                        .min(inner.right().saturating_sub(width)),
                    inner.y,
                    width,
                    height,
                );
                let face_at = u128::from(super::timing::face_at(reveal_order));
                if !face
                    && !app.reduced_motion
                    && elapsed_ms >= face_at - 60
                    && elapsed_ms < face_at
                {
                    rect.x += (rect.width - 3) / 2;
                    rect.width = 3;
                }
                let label = face.then(|| c.label());
                if face && collection_progress.is_some() {
                    collecting_cards.push((*c, rect));
                    continue;
                }
                card_tile(
                    frame,
                    rect,
                    label.as_deref(),
                    if !face {
                        MUTED
                    } else if matches!(c.suit, 1 | 2) {
                        RED
                    } else {
                        WHITE
                    },
                    face && reveal_order + 1 == n && app.busy(),
                );
                if face && reveal_order >= old_faces && !app.reduced_motion && app.busy() {
                    const KEYS: [&str; 6] =
                        ["face-0", "face-1", "face-2", "face-3", "face-4", "face-5"];
                    app.effects.add_unique_effect(
                        KEYS[reveal_order],
                        fx::fade_from_fg(GOLD, (220, Interpolation::SineOut)).with_area(rect),
                    );
                }
            }
            let body = if app.cards_collected() {
                format!("COLLECTED · TOTAL {}", score(cards))
            } else if collection_progress.is_some() {
                format!("TO DISCARD · TOTAL {}", score(cards))
            } else if public_result.is_some() {
                format!(
                    "{}{}{}",
                    if h.natural && inner.width < 15 {
                        ""
                    } else {
                        "TOTAL "
                    },
                    score(cards),
                    if public_result.is_some() && h.natural {
                        " NATURAL"
                    } else {
                        ""
                    }
                )
            } else if !revealed.is_empty() {
                format!("TOTAL {} · REVEALING …", score(&revealed))
            } else {
                "DEALING …".into()
            };
            frame.render_widget(
                text(body, if winner { GOLD } else { color }),
                Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
            );
            if winner
                && old_faces < h.player.len() + h.banker.len()
                && !app.reduced_motion
                && app.busy()
            {
                app.effects.add_unique_effect(
                    "winner-header",
                    fx::fade_from_fg(WHITE, (500, Interpolation::SineOut)).with_area(Rect::new(
                        column.x + 1,
                        column.y,
                        column.width.saturating_sub(2),
                        1,
                    )),
                );
            }
        } else {
            frame.render_widget(
                text("\n  Place your bets\n  Space begins the deal", color),
                inner,
            );
        }
    }
    if let Some(progress) = collection_progress.filter(|_| !app.cards_collected()) {
        super::collection::render(frame, &collecting_cards, stage[0], progress);
    }
    let board_chip_areas =
        crate::baccarat::board::render(frame, app, stage[1], public_result.map(|h| h.winner));
    app.presented_faces = hand
        .as_ref()
        .map_or(0, |h| n.min(h.player.len() + h.banker.len()));
    let receipt = app.result_rows();
    let pending_returns = app.public_pending_returns();
    let completed = app.table().completed;
    app.results
        .observe(app.table_index, completed, &receipt, app.reduced_motion);
    let compact = area.width < 110 || rows[2].height < 10;
    let mid = Layout::horizontal(if compact {
        [Constraint::Percentage(100), Constraint::Percentage(0)]
    } else if completed.is_some() {
        [Constraint::Percentage(50), Constraint::Percentage(50)]
    } else {
        [Constraint::Percentage(67), Constraint::Percentage(33)]
    })
    .split(rows[2]);
    app.bet_area = mid[0];
    let mut bets = vec![];
    let mut chip_areas = vec![];
    let mut receipt_areas = vec![];
    let visible = Bet::ALL
        .into_iter()
        .filter(|b| *b != Bet::SuperSix || app.table().no_commission)
        .collect::<Vec<_>>();
    let book_inset = u16::from(mid[0].height >= 3);
    let capacity = if book_inset == 0 {
        1
    } else {
        mid[0].height.saturating_sub(2).max(1) as usize
    };
    let cursor = visible.iter().position(|b| *b == app.selected).unwrap_or(0);
    let start = cursor
        .saturating_sub(capacity / 2)
        .min(visible.len().saturating_sub(capacity));
    for (line_index, bet) in visible.into_iter().skip(start).take(capacity).enumerate() {
        let stake = app.table().stakes.get(&bet).copied().unwrap_or(0);
        let selected = bet == app.selected;
        let ratio = if bet == Bet::Banker && app.table().no_commission {
            "1:1 · six pays 1:2"
        } else {
            bet.ratio()
        };
        let pending_only = stake > 0
            && app
                .table()
                .policy
                .limits
                .get(&bet)
                .is_some_and(|limit| stake < limit.0);
        let body = if pending_only {
            format!("{:<12} {} preview", bet.name(), money(stake))
        } else if compact {
            format!("{:<12} {} placed", bet.name(), money(stake))
        } else if mid[0].width < 60 {
            format!("{:<12} {}", bet.name(), money(stake))
        } else {
            format!("{:<12} {:<20} {}", bet.name(), ratio, money(stake))
        };
        let stake_label = money(stake);
        let stake_offset = body
            .rfind(&stake_label)
            .expect("wager row contains its stake");
        let row_color = if selected { GOLD } else { WHITE };
        if stake > 0 {
            let x = mid[0].x + book_inset + 2 + body[..stake_offset].chars().count() as u16;
            chip_areas.push((
                (app.table_index, bet),
                Rect::new(
                    x,
                    mid[0].y + book_inset + line_index as u16,
                    stake_label.len() as u16,
                    1,
                ),
            ));
        }
        let last = if let Some(pending) = &pending_returns {
            pending
                .iter()
                .find(|row| row.label == bet.name())
                .map_or(String::new(), |row| {
                    format!(
                        " · {} {} pending",
                        if row.kind == crate::results::ResultKind::Return {
                            "RETURN"
                        } else if row.gross > 0 {
                            "WIN"
                        } else {
                            "LOSS"
                        },
                        money(row.gross)
                    )
                })
        } else if compact {
            receipt
                .iter()
                .position(|r| r.label == bet.name())
                .map_or(String::new(), |i| {
                    let x = mid[0].x + book_inset + 2 + body.len() as u16 + 3;
                    receipt_areas.push((
                        i,
                        Rect::new(
                            x.min(mid[0].right() - 1),
                            mid[0].y + book_inset + line_index as u16,
                            mid[0].right().saturating_sub(x + 1),
                            1,
                        ),
                    ));
                    format!(
                        " · {}",
                        receipt[i].compact_for_width(
                            mid[0].width.saturating_sub(2 + 2 + body.len() as u16 + 3) as usize
                        )
                    )
                })
        } else {
            String::new()
        };
        bets.push(Line::from(vec![
            Span::styled(
                if selected { "› " } else { "  " },
                Style::default().fg(GOLD),
            ),
            Span::styled(
                body[..stake_offset].to_string(),
                Style::default().fg(row_color),
            ),
            Span::styled(
                stake_label.clone(),
                Style::default().fg(if stake > 0 { GOLD } else { row_color }),
            ),
            Span::styled(
                body[stake_offset + stake_label.len()..].to_string(),
                Style::default().fg(row_color),
            ),
            Span::styled(last, Style::default().fg(WHITE)),
        ]));
    }
    if book_inset == 0 {
        bets.push(
            Line::from(
                app.submission_status()
                    .unwrap_or_else(|| "f free · t tables · v results · ? help".into()),
            )
            .fg(GOLD),
        );
    }
    let board_title = if app.credit_visible() {
        "RESETTING · wagers locked".into()
    } else {
        completed.map_or_else(
            || "BETTING · b menu / arrows / Enter".into(),
            |m| format!("NEXT BOOK · Last R{} · v results", m.round),
        )
    };
    let book = Paragraph::new(bets).style(Style::default().bg(FELT));
    frame.render_widget(
        if book_inset > 0 {
            book.block(panel(&board_title))
        } else {
            book
        },
        mid[0],
    );
    // Project one cue onto both the target chip and its accounting row.
    // Only the original target-bound effect advances; processing copies keeps
    // the two views in phase without advancing a cue twice per frame.
    if !app.reduced_motion {
        for (key, rect) in &chip_areas {
            if let Some(cue) = app.chip_cues.get(key) {
                let mut projection = cue.clone();
                projection.process(elapsed.into(), frame.buffer_mut(), *rect);
            }
        }
    }
    crate::presentation::process_wager_cues(
        &mut app.chip_cues,
        frame,
        elapsed,
        &board_chip_areas,
        app.reduced_motion,
    );
    // The table is stable while the card interiors animate. All values here
    // have already passed the same public face/result gates used above.
    app.protected_board_areas = vec![stage[1]];
    for column in card_cols.iter() {
        app.protected_board_areas.extend([
            Rect::new(column.x, column.y, column.width, 1),
            Rect::new(column.x, column.bottom() - 1, column.width, 1),
            Rect::new(column.x, column.y + 1, 1, column.height.saturating_sub(2)),
            Rect::new(
                column.right() - 1,
                column.y + 1,
                1,
                column.height.saturating_sub(2),
            ),
            Rect::new(
                column.x + 1,
                column.bottom() - 2,
                column.width.saturating_sub(2),
                1,
            ),
        ]);
    }
    let base = if app.table_index >= 6 { 6 } else { 0 };
    let tables = (base..base + 6)
        .map(|i| {
            let t = &app.tables[i];
            Line::from(format!(
                "{}{}  {}  #{}  {} cards",
                if i == app.table_index { "›" } else { " " },
                (b'A' + i as u8) as char,
                money(t.active()),
                t.round_number,
                t.shoe_remaining
            ))
        })
        .collect::<Vec<_>>();
    if let Some(meta) = completed.filter(|_| !compact) {
        let context = format!("TABLE {}", (b'A' + app.table_index as u8) as char);
        receipt_areas = crate::results::render(frame, mid[1], meta, &receipt, None, &context);
    } else if !compact {
        frame.render_widget(
            Paragraph::new(tables)
                .style(Style::default().fg(MUTED))
                .block(panel("TABLES · t select")),
            mid[1],
        );
    }
    app.results.process(frame, elapsed, &receipt_areas);
    let road = app
        .table()
        .history
        .iter()
        .rev()
        .take((rows[3].width / 3) as usize)
        .rev()
        .map(|h| {
            Span::styled(
                match h.winner {
                    Winner::Player => "P ",
                    Winner::Banker => "B ",
                    Winner::Tie => "T ",
                },
                Style::default().fg(match h.winner {
                    Winner::Player => GREEN,
                    Winner::Banker => RED,
                    Winner::Tie => GOLD,
                }),
            )
        })
        .collect::<Vec<_>>();
    let road = Paragraph::new(Line::from(road));
    frame.render_widget(
        if rows[3].height == 1 {
            road
        } else {
            road.block(panel(if app.big_road {
                "ROAD · compact outcome chronology"
            } else {
                "BEAD · compact outcome chronology"
            }))
        },
        rows[3],
    );
    let chips = CHIPS
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let amount = if area.width < 110 && c % 100 == 0 {
                (c / 100).to_string()
            } else {
                crate::presentation::figure(*c)
            };
            Span::styled(
                format!(" {}:{} ", i + 1, amount),
                Style::default().fg(if i == app.chip { GOLD } else { MUTED }),
            )
        })
        .collect::<Vec<_>>();
    let status = if app.busy() {
        if let Some(h) = public_result {
            let gross = pending_returns.as_ref().map_or_else(
                || receipt.iter().map(|r| r.gross).sum(),
                |rows| rows.iter().map(|r| r.gross).sum(),
            );
            let net = pending_returns.as_ref().map_or_else(
                || receipt.iter().map(|r| r.net).sum(),
                |rows| rows.iter().map(|r| r.net).sum(),
            );
            let credit = if app.credit_visible() {
                "credited · resetting"
            } else {
                "credit pending"
            };
            let wins = if h.winner == Winner::Tie { "" } else { " WINS" };
            let (gross, net) = (money(gross), money(net));
            crate::presentation::first_fitting(
                &[
                    format!(
                        "{:?}{wins} · Return {gross} · Net {net} · {credit}",
                        h.winner
                    ),
                    format!("{:?} · Return {gross} · Net {net} · {credit}", h.winner),
                    format!("{:?} · Net {net} · {credit}", h.winner),
                ],
                rows[4].width,
            )
        } else if n > 0 {
            format!("REVEAL · {} faces · betting locked · Space skip", n)
        } else if app.replay.as_ref().is_some_and(|f| f.fresh_shoe.is_some()) {
            "FRESH SHOE · cards preparing · betting locked · Space skip".into()
        } else {
            "THE DEAL · cards arriving · betting locked · Space skip".into()
        }
    } else {
        app.message.clone()
    };
    frame.render_widget(
        Paragraph::new(vec![
            primary_instruction(app, rows[4].width, Line::from(chips)),
            Line::from(status).fg(if app.busy() {
                GOLD
            } else if app.refusal.as_deref() == Some(app.message.as_str()) {
                RED
            } else {
                WHITE
            }),
            Line::from(app.submission_status().unwrap_or_else(|| {
                if app.public_result_age().is_some() {
                    "● stake · ◉ profit · CMLOC; exact amounts in book · Space skip".into()
                } else {
                    "f free · t tables · c mode · v results · o road · ? help".into()
                }
            }))
            .fg(GOLD),
        ]),
        rows[4],
    );
    frame.render_widget(
        text(
            "b bets i chips Enter + Space deal u undo x clear r rebet d 2×",
            MUTED,
        ),
        rows[5],
    );
    if let Some(menu) = &app.menu {
        let title = if menu
            .entries()
            .first()
            .is_some_and(|e| matches!(e.value, super::app::MenuTarget::Table(_)))
        {
            "BACCARAT · SELECT TABLE".into()
        } else {
            format!("BACCARAT · PLACE {}", app.placement_label())
        };
        render_bet_menu(frame, app, area, &title, menu);
    }
    if let Some(menu) = &app.chip_menu {
        render_popup(frame, area, "SELECT CHIP", menu);
    }
    if app.help {
        let rect = overlay(area, 72, 15);
        frame.render_widget(Clear, rect);
        frame.render_widget(text("b opens bets; p Player, b Banker, t Tie, pp Player Pair, bp Banker Pair. Enter places one chip. Reopen b to add more bets before dealing.\n\nExample: 2, b p Enter, b b Enter, 1, b p f Enter, Space places Player + Banker + Perfect Pair together. 1=0.50; 2=1.00 chips. Main bets require 1.00 CMLOC. Existing amounts appear in b.\n\ni opens chips; 1–7 choose presets directly. Backspace removes a chip; u undo. Stakes debit immediately. Space deals and locks wagering; Space again skips motion without paying twice.\n\nt selects a local table; c changes commission with no wagers. F1 games. This local reference has no payment authority. Browser table coordination, true roads and exact rounding remain open. Esc closes help.",WHITE).block(panel("KEYBOARD & EVIDENCE BOUNDARY")).style(Style::default().bg(PANEL)).wrap(Wrap{trim:true}),rect);
    }
}
fn overlay(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

fn render_bet_menu(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    menu: &crate::navigation::KeyboardMenu<super::app::MenuTarget>,
) {
    if menu
        .selected()
        .is_some_and(|entry| matches!(entry.value, super::app::MenuTarget::Bet(..)))
    {
        let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            frame,
            area,
            title,
            &projected,
            &app.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
    } else {
        render_popup(frame, area, title, menu);
    }
}

fn primary_instruction(app: &App, width: u16, fallback: Line<'static>) -> Line<'static> {
    if !app.busy() && !app.table().stakes.is_empty() {
        crate::economy::quote_ui::book_line(&app.preview_book(), width)
    } else {
        fallback
    }
}
