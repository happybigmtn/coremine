use super::{app::App, rules::Bet};
use crate::{
    baccarat::rules::{score, Winner},
    navigation::render_popup,
    presentation::{card_tile, money, panel, text, BG, FELT, GOLD, GREEN, MUTED, RED, WHITE},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
use tachyonfx::{fx, Interpolation};
pub fn render(frame: &mut Frame, app: &mut App) {
    render_with_elapsed(frame, app, std::time::Duration::ZERO);
}
pub type SelectionPainter<'a> = dyn FnMut(&mut Frame, &mut App, Rect, std::time::Duration) + 'a;
pub struct SelectionPresenter<'a> {
    pub compact_height: u16,
    pub normal_height: u16,
    pub paint: &'a mut SelectionPainter<'a>,
}
/// Target anchors keep game-owned board geometry separate from shared effects.
#[derive(Default)]
pub struct BoardAnchors {
    pub wagers: Vec<(Bet, Rect)>,
    pub results: Vec<(usize, Rect)>,
}
pub type BoardPainter<'a> =
    dyn FnMut(&mut Frame, &App, Rect, std::time::Duration) -> BoardAnchors + 'a;
pub struct BoardPresenter<'a> {
    pub paint: &'a mut BoardPainter<'a>,
}
pub fn render_with_elapsed(frame: &mut Frame, app: &mut App, elapsed: std::time::Duration) {
    render_with_selection(frame, app, elapsed, None);
}
pub fn render_with_selection(
    frame: &mut Frame,
    app: &mut App,
    elapsed: std::time::Duration,
    selection: Option<SelectionPresenter<'_>>,
) {
    render_with_presenters(frame, app, elapsed, selection, None);
}
pub fn render_with_presenters(
    frame: &mut Frame,
    app: &mut App,
    elapsed: std::time::Duration,
    selection: Option<SelectionPresenter<'_>>,
    board: Option<BoardPresenter<'_>>,
) {
    let area = frame.area();
    let custom_selection = selection.is_some();
    let rules = app.rules();
    let title = rules.title;
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        frame.render_widget(
            text(
                format!(
                    "{title} · LOCAL / OFFLINE\nResize to at least 64 × 22 · F1 games · q quit"
                ),
                GOLD,
            ),
            area,
        );
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(if area.width < 90 { 3 } else { 4 }),
        Constraint::Length(selection.as_ref().map_or(
            if area.height < 32 { 3 } else { 4 },
            |presenter| {
                if area.height < 32 {
                    presenter.compact_height
                } else {
                    presenter.normal_height
                }
            },
        )),
        Constraint::Length(if area.height < 32 {
            if selection.is_some() {
                5
            } else {
                6
            }
        } else {
            8
        }),
        Constraint::Min(5),
        Constraint::Length(2),
        Constraint::Length(3),
    ])
    .split(area);
    let gross: i64 = app.table.settlements.iter().map(|s| s.gross).sum();
    let net: i64 = app.table.settlements.iter().map(|s| s.net).sum();
    let last_label = app
        .table
        .completed
        .map_or_else(|| app.phase().into(), |m| format!("Last R{}", m.round));
    if area.width < 90 {
        frame.render_widget(text(format!("{title} · {} · R{}\nBal {} · Stake {} · Fee {} · Active {}\n{last_label} · Returned {} · Net {}",if app.replay_mode(){"REPLAY / OFFLINE"}else{"LOCAL / OFFLINE"},app.table.rounds + u64::from(app.busy()),money(app.table.balance),money(app.table.principal()),money(app.table.fees()),money(app.table.active()),money(gross),money(net)),WHITE),rows[0]);
    } else {
        frame.render_widget(text(format!("{title} · {} · ROUND {} · {}\nBalance {}  Stake {} + Fee {} = Active {} · Returned {} · Net {}",if app.replay_mode(){"CAPTURE REPLAY"}else{"LOCAL SYNTHETIC SHOE"},app.table.rounds + u64::from(app.busy()),app.phase(),money(app.table.balance),money(app.table.principal()),money(app.table.fees()),money(app.table.active()),money(gross),money(net)),WHITE).block(panel("FIRST PERSON / OFFLINE AUTHORITY")),rows[0]);
    }
    app.stage_area = rows[2];
    if let Some(presenter) = selection {
        (presenter.paint)(frame, app, rows[1], elapsed);
    } else {
        render_selection(frame, app, rows[1]);
    }
    let lightning = app.public_lightning();
    let columns =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).split(rows[2]);
    let mut faces = 0;
    let mut new_faces = vec![];
    let public_winner = app.public_result();
    for (side, column) in columns.iter().enumerate() {
        let win = matches!(
            (side, public_winner),
            (0, Some(Winner::Player)) | (1, Some(Winner::Banker))
        );
        let color = if side == 0 { GREEN } else { RED };
        let title = format!(
            "{}{}",
            if side == 0 { "PLAYER" } else { "BANKER" },
            if win {
                " · WINS"
            } else if public_winner == Some(Winner::Tie) {
                " · TIE"
            } else {
                ""
            }
        );
        let title = if custom_selection && column.height == 5 {
            compact_hand_title(app, side, win)
        } else {
            title
        };
        let block = panel(&title).border_style(Style::default().fg(if win { GOLD } else { color }));
        let inner = block.inner(*column);
        frame.render_widget(block, *column);
        let card_height = if inner.height >= 6 { 5 } else { 3 };
        let mut public_cards = vec![];
        for i in 0..3 {
            let card = app.public_card(side, i);
            let label = card.map(|c| c.label());
            let x = inner.x + 1 + i as u16 * 9;
            let rect = Rect::new(x, inner.y, 7, card_height);
            if rect.right() > inner.right() {
                continue;
            }
            if app.dealt(side, i) {
                let emphasis = card.is_some_and(|c| lightning.iter().any(|l| l.card == c));
                card_tile(frame, rect, label.as_deref(), color, emphasis)
            } else {
                frame.render_widget(text("   ·", MUTED), rect)
            }
            if let Some(card) = card {
                faces += 1;
                public_cards.push(card);
                if app.presented_cards.insert((side, i)) {
                    new_faces.push((side, i, rect));
                }
            }
        }
        if inner.height > card_height {
            let total = if public_cards.is_empty() {
                "Visible total —".into()
            } else {
                format!(
                    "Visible {} · {}× potential",
                    score(&public_cards),
                    app.public_multiplier(if side == 0 { Bet::Player } else { Bet::Banker })
                        .unwrap_or(1)
                )
            };
            frame.render_widget(
                text(total, WHITE),
                Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
            );
        }
    }
    if !app.reduced_motion {
        const KEYS: [[&str; 3]; 2] = [
            ["player-1", "player-2", "player-3"],
            ["banker-1", "banker-2", "banker-3"],
        ];
        for (side, index, rect) in new_faces {
            app.effects.add_unique_effect(
                KEYS[side][index],
                fx::fade_from_fg(GOLD, (180, Interpolation::SineOut)).with_area(rect),
            );
        }
    }
    app.last_face_count = faces;
    let receipt = app.result_rows();
    let completed = app.table.completed;
    app.results
        .observe(0, completed, &receipt, app.reduced_motion);
    let anchors = if let Some(presenter) = board {
        (presenter.paint)(frame, app, rows[3], elapsed)
    } else {
        render_default_board(frame, app, rows[3], &receipt)
    };
    crate::presentation::process_wager_cues(
        &mut app.chip_cues,
        frame,
        elapsed,
        &anchors.wagers,
        app.reduced_motion,
    );
    app.results.process(frame, elapsed, &anchors.results);
    let chips = rules
        .chips
        .iter()
        .enumerate()
        .map(|(i, v)| {
            format!(
                "{}:{}{}",
                i + 1,
                crate::presentation::figure(*v),
                if app.chip == i { " ◀" } else { "" }
            )
        })
        .collect::<Vec<_>>()
        .join("  ");
    frame.render_widget(text(chips, GOLD).wrap(Wrap { trim: false }), rows[4]);
    render_controls(frame, app, rows[5]);
    if let Some(menu) = &app.menu {
        let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            frame,
            area,
            "BET · Enter adds chip +20% fee · Esc closes",
            &projected,
            &app.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
    }
    if let Some(menu) = &app.chip_menu {
        render_popup(frame, area, "CHIPS · amount excludes the 20% fee", menu)
    }
    if app.help {
        let rect = Rect::new(
            area.x + 2,
            area.y + 2,
            area.width.saturating_sub(4),
            area.height.saturating_sub(4),
        );
        frame.render_widget(Clear, rect);
        frame.render_widget(text(format!("{title} · KEYBOARD\n\nb → p → Enter places Player. Reopen b for each target.\nb → b → Enter Banker; pp Player Pair; bp Banker Pair; t Tie.\ni opens chips; 1–7 selects denomination directly.\nEvery chip debits its stake plus 20% fee.\nSpace commits the complete mixed book. Betting locks.\n{} cards reveal first; only public hand faces and totals appear.\nSpace or Enter skips animation and settles once.\nu undoes an edit; r repeats the whole book with fees.\nd doubles; x clears and refunds uncommitted stakes and fees.\nBackspace removes selected chip. f deals one free hand.\nTie returns Player/Banker principal; fees remain charged.\nBanker winnings return 95% of principal plus multiplied profit.\nF1 switches games preserving this local session.\n\nLocal random selection probabilities are an explicit adaptation.\nFull roads, interactive shuffle/cut and cap allocation remain open.\nEsc or ? closes help.", rules.selection_name),WHITE).wrap(Wrap{trim:false}).block(panel("CONTROLS / CAPTURE LIMITS")),rect);
    }
}

fn render_controls(frame: &mut Frame, app: &App, area: Rect) {
    let lines = if app.busy() {
        [
            app.message.as_str(),
            "Enter / Space SKIP · betting locked",
            "? help",
        ]
    } else {
        [
            app.message.as_str(),
            "v results · b bet · i chips · Space deal",
            "u undo · r repeat · d double · x clear · ? help",
        ]
    };
    for (offset, copy) in lines.into_iter().enumerate().take(area.height.into()) {
        frame.render_widget(
            control_line(app, offset == 0, copy, area.width),
            Rect::new(area.x, area.y + offset as u16, area.width, 1),
        );
    }
}

fn control_line(app: &App, first: bool, copy: &str, width: u16) -> Paragraph<'static> {
    let refused = app.refusal.as_deref() == Some(app.message.as_str());
    if first && !app.busy() && app.table.active() > 0 && !refused {
        return Paragraph::new(crate::economy::quote_ui::book_line(
            &app.preview_book(),
            width,
        ));
    }
    let color = if first && refused { RED } else { WHITE };
    text(copy, color)
}

fn render_selection(frame: &mut Frame, app: &App, area: Rect) {
    let rules = app.rules();
    let lightning = app.public_lightning();
    let selection = if lightning.is_empty() {
        format!("{} cards appear before dealing", rules.selection_name)
    } else {
        lightning
            .iter()
            .map(|c| format!("{} ×{}", c.card.label(), c.multiplier))
            .collect::<Vec<_>>()
            .join("   ")
    };
    let tie_potential = app.public_multiplier(Bet::Tie).map_or(String::new(), |m| {
        format!(" · Tie potential {}:1", m * rules.tie_profit)
    });
    frame.render_widget(
        text(
            format!("{selection}\n20% fee on every wager{tie_potential}"),
            GOLD,
        )
        .block(panel(&format!("{} ROUND", rules.selection_name))),
        area,
    );
}

fn compact_hand_title(app: &App, side: usize, winner: bool) -> String {
    let cards = (0..3)
        .filter_map(|i| app.public_card(side, i))
        .collect::<Vec<_>>();
    let total = if cards.is_empty() {
        "?".into()
    } else {
        score(&cards).to_string()
    };
    let bet = if side == 0 { Bet::Player } else { Bet::Banker };
    let potential = app.public_multiplier(bet).unwrap_or(1);
    format!(
        "{} {total} · POT {potential}×{}",
        if side == 0 { "PLAYER" } else { "BANKER" },
        if winner { " WIN" } else { "" }
    )
}

fn render_default_board(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    receipt: &[crate::results::ResultRow],
) -> BoardAnchors {
    let rules = app.rules();
    let completed = app.table.completed;
    let (board_area, result_area) = if completed.is_some() && area.width >= 110 && area.height >= 10
    {
        let split = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area);
        (split[0], Some(split[1]))
    } else {
        (area, None)
    };
    let board_title = completed.map_or_else(
        || "MIXED WAGERS · b menu".into(),
        |m| format!("NEXT BOOK · Last R{} · v results", m.round),
    );
    let board_panel = panel(&board_title);
    let board_inner = if board_area.height >= 7 {
        board_panel.inner(board_area)
    } else {
        board_area
    };
    let (board, chip_areas) = default_board_lines(app, board_inner, result_area.is_none(), receipt);
    let board = Paragraph::new(board).style(Style::default().bg(FELT));
    if board_area.height >= 7 {
        frame.render_widget(board.block(board_panel), board_area);
    } else {
        frame.render_widget(board, board_area);
    }
    let mut receipt_areas = vec![];
    if let (Some(meta), Some(rect)) = (completed, result_area) {
        receipt_areas = crate::results::render(frame, rect, meta, receipt, None, rules.title);
    } else if completed.is_some() {
        for (i, result) in receipt.iter().enumerate() {
            if let Some(index) = Bet::ALL.iter().position(|b| b.name() == result.label) {
                if index < board_inner.height as usize {
                    let stake = app.table.book.get(&Bet::ALL[index]).copied().unwrap_or(0);
                    let offset = 18 + money(stake).len() as u16 + 10;
                    let x = board_inner.x + offset.min(board_inner.width);
                    receipt_areas.push((
                        i,
                        Rect::new(x, board_inner.y + index as u16, board_inner.right() - x, 1),
                    ));
                }
            }
        }
    }
    BoardAnchors {
        wagers: chip_areas,
        results: receipt_areas,
    }
}

fn default_board_lines(
    app: &App,
    board_inner: Rect,
    inline_receipt: bool,
    receipt: &[crate::results::ResultRow],
) -> (Vec<Line<'static>>, Vec<(Bet, Rect)>) {
    let rules = app.rules();
    let mut chip_areas = Vec::new();
    let board = Bet::ALL
        .iter()
        .enumerate()
        .map(|(index, b)| {
            let stake = app.table.book.get(b).copied().unwrap_or(0);
            let selected = *b == app.selected;
            let prefix = format!(
                "{} {:<3} {:<12}",
                if selected { "▸" } else { " " },
                b.mnemonic(),
                b.name()
            );
            let offset = Line::from(prefix.as_str()).width() as u16;
            if stake > 0 && index < usize::from(board_inner.height) {
                let x = board_inner.x + offset.min(board_inner.width);
                let width = (money(stake).len() as u16).min(board_inner.right() - x);
                chip_areas.push((*b, Rect::new(x, board_inner.y + index as u16, width, 1)));
            }
            Line::from(vec![
                Span::styled(
                    prefix,
                    Style::default().fg(if selected { GOLD } else { WHITE }),
                ),
                Span::raw(format!(
                    "{} placed · {}",
                    money(stake),
                    if inline_receipt {
                        receipt.iter().find(|r| r.label == b.name()).map_or_else(
                            || rules.ratio(*b).into(),
                            |r| {
                                r.compact_for_width(
                                    board_inner
                                        .width
                                        .saturating_sub(offset + money(stake).len() as u16 + 10)
                                        as usize,
                                )
                            },
                        )
                    } else {
                        rules.ratio(*b).into()
                    }
                )),
            ])
        })
        .collect::<Vec<_>>();
    (board, chip_areas)
}
