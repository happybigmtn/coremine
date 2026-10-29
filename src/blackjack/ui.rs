use super::{
    app::{App, MenuTarget},
    rules::{score, Bet, Phase, CHIPS, SEATS},
};
use crate::{
    navigation::render_popup,
    presentation::{
        card_tile, money, panel, text, BG, FELT, GOLD, GREEN, MUTED, PANEL, RED, WHITE,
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
    app.card_areas.clear();
    app.natural_areas.clear();
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        frame.render_widget(
            text(
                "BLACKJACK · OFFLINE STUDY\nResize to at least 64 × 22\nF1 games · q quit",
                GOLD,
            ),
            area,
        );
        return;
    }
    let compact = area.width < 110 || area.height < 36;
    let rows = Layout::vertical([
        Constraint::Length(4),
        Constraint::Length(if compact { 5 } else { 7 }),
        Constraint::Min(if compact { 7 } else { 8 }),
        Constraint::Length(3),
        Constraint::Length(3),
    ])
    .split(area);
    let identity = format!(
        "BLACKJACK · {} · ROUND {}",
        if app.replay.is_some() {
            "CAPTURE REPLAY"
        } else {
            "LOCAL DEMO / PARITY OPEN"
        },
        app.table.round
    );
    let finances = format!(
        "Balance {} · Active {}{}Returned {} · Net {}",
        money(app.table.balance),
        money(app.table.active()),
        if compact { "\n" } else { " · " },
        money(app.table.last_gross),
        money(app.table.last_net)
    );
    let header = if compact {
        finances
    } else {
        format!("{identity}\n{finances}")
    };
    frame.render_widget(
        text(header, WHITE).block(panel(if compact {
            &identity
        } else {
            "FIRST PERSON / LOCAL AUTHORITY"
        })),
        rows[0],
    );
    let stage =
        Layout::horizontal([Constraint::Percentage(60), Constraint::Percentage(40)]).split(rows[1]);
    let block = panel("DEALER · stands on all 17");
    let inner = block.inner(stage[0]);
    frame.render_widget(block, stage[0]);
    app.dealer_area = inner;
    let height = if compact { 3 } else { 5 };
    for (i, card) in app
        .table
        .dealer
        .iter()
        .enumerate()
        .take(app.dealer_tiles().min((inner.width / 8) as usize))
    {
        let rect = Rect::new(inner.x + i as u16 * 8, inner.y, 7, height.min(inner.height));
        let label = card.label();
        card_tile(
            frame,
            rect,
            app.dealer_public(i).then_some(label.as_str()),
            if !app.dealer_public(i) {
                MUTED
            } else if card.red() {
                RED
            } else {
                WHITE
            },
            app.dealer_public(i),
        );
    }
    let dealer_cards: Vec<_> = app
        .table
        .dealer
        .iter()
        .enumerate()
        .filter_map(|(i, c)| app.dealer_public(i).then_some(*c))
        .collect();
    let phase = if app.busy() {
        "Space skip · locked".into()
    } else if let Some(offer) = app.table.cash_out_offer() {
        format!("c Cash Out {}", money(offer.gross_cents))
    } else if app.table.phase == Phase::Insurance {
        "y insure / n decline\nb opens decisions".into()
    } else if app.table.phase == Phase::Player {
        "h hit / s stand / d double / p split\nb opens context decisions".into()
    } else {
        "v receipt · Space deal\nb bets · i chips".into()
    };
    let total = if dealer_cards.is_empty() {
        "No public cards".into()
    } else {
        format!(
            "Public total {}{}",
            score(&dealer_cards).0,
            if score(&dealer_cards).1 { " soft" } else { "" }
        )
    };
    frame.render_widget(
        text(format!("{}\n{total}\n{phase}", app.status()), GOLD).block(panel(
            &app.table.turn.filter(|_| !app.busy()).map_or_else(
                || "JOURNEY / AVAILABLE ACTIONS".into(),
                |(s, h)| format!("ACTIONS · H{}.{}", s + 1, h + 1),
            ),
        )),
        stage[1],
    );
    let table = Layout::vertical([
        Constraint::Length(if area.height < 24 { 1 } else { 2 }),
        Constraint::Min(5),
    ])
    .split(rows[2]);
    render_overview(frame, app, table[0]);
    let cols = Layout::horizontal([Constraint::Percentage(75), Constraint::Percentage(25)])
        .split(table[1]);
    if compact {
        render_seat(frame, app, app.selected_seat, cols[0], compact);
    } else {
        let hands = Layout::horizontal([Constraint::Ratio(1, 5); 5]).split(cols[0]);
        for s in 0..SEATS {
            render_seat(frame, app, s, hands[s], compact);
        }
    }
    let mut book = vec![];
    for (s, seat) in app.table.seats.iter().enumerate() {
        for bet in Bet::ALL {
            let stake = if bet == Bet::Main
                && !seat.hands.is_empty()
                && app.table.phase != Phase::Settled
            {
                seat.hands
                    .iter()
                    .filter(|h| h.cash_out_gross.is_none())
                    .map(|h| h.stake)
                    .sum()
            } else {
                seat.stakes[bet.index()]
            };
            if stake > 0 {
                book.push(Line::from(format!(
                    "H{} {} {}",
                    s + 1,
                    bet.mnemonic(),
                    money(stake)
                )));
            }
        }
        for result in app.table.settlements.iter().filter(|r| r.seat == s) {
            book.push(
                Line::from(format!(
                    "H{} {} · stake {} · net {}",
                    s + 1,
                    result.label,
                    money(result.stake),
                    money(result.net)
                ))
                .fg(if result.net < 0 { RED } else { GREEN }),
            );
        }
    }
    if book.is_empty() {
        book.push(Line::from("No active wagers"));
    }
    frame.render_widget(
        Paragraph::new(book)
            .style(Style::default().fg(WHITE))
            .wrap(Wrap { trim: true })
            .block(panel("ACTIVE / CONSEQUENCES")),
        cols[1],
    );
    let chips = CHIPS
        .iter()
        .enumerate()
        .map(|(i, c)| {
            Span::styled(
                format!(" {}:{} ", i + 1, crate::presentation::figure(*c)),
                Style::default().fg(if i == app.chip { GOLD } else { MUTED }),
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(vec![
            primary_instruction(app, rows[3].width, Line::from(chips)),
            if app.refusal.as_deref() == Some(app.message.as_str()) {
                Line::from(app.message.clone()).fg(RED)
            } else {
                Line::from(app.message.clone())
            },
        ])
        .wrap(Wrap { trim: true }),
        rows[3],
    );
    crate::presentation::render_local_controls(
        frame,
        rows[4],
        &[
            "b menu · i chips · Enter place · Space deal/skip · ←→ seat",
            "h hit · s stand · d double · p split · y/n insurance",
            "u undo x clear r repeat · ? help",
        ],
    );
    if let Some(menu) = &app.menu {
        let chip = menu
            .entries()
            .first()
            .is_some_and(|e| matches!(e.value, MenuTarget::Chip(_)));
        let title = if chip {
            "CHIPS".into()
        } else if app.table.betting() {
            format!("BLACKJACK BETS · CHIP {}", money(CHIPS[app.chip]))
        } else {
            app.table.turn.map_or_else(
                || "BLACKJACK DECISIONS".into(),
                |(s, h)| format!("BLACKJACK DECISIONS · H{}.{}", s + 1, h + 1),
            )
        };
        render_bet_menu(frame, app, area, &title, menu);
    }
    if app.help {
        let rect = center(area, 90, 18);
        frame.render_widget(Clear, rect);
        frame.render_widget(text("b opens wagers while betting, contextual decisions mid-hand. Type m3 for hand 3 Main, p3 Perfect Pairs, t3 21+3; Enter places one selected chip. Arrows choose hand; h/j/k/l also navigate while betting. During decisions h is Hit. i opens six witnessed chip presets.\n\nSpace commits/deals; subsequent Space skips only cosmetic motion. h/s/d/p choose hit/stand/double/split, subject to legality. y/n choose insurance when offered. b→c→Enter accepts a supplied Cash Out quote, or c accepts directly. Dealer hole stays anonymous until the later dealer reveal, including after quote acceptance.\n\nCash Out credits its quoted return once and closes that hand's active stake. The captured1.63 quote is replayed; general offer pricing/eligibility is unknown and generated local hands receive no invented quote. Exact split limits, shoe/cut and other payout branches remain open. No live betting or EDGE economics. F1 preserves session; F3 chooses shared theme. Esc closes help.",WHITE).style(Style::default().bg(PANEL)).wrap(Wrap{trim:true}).block(panel("KEYBOARD & EVIDENCE")),rect);
    }
}
fn render_overview(frame: &mut Frame, app: &App, area: Rect) {
    let seats = Layout::horizontal([Constraint::Ratio(1, 5); SEATS]).split(area);
    for (seat, target) in seats.iter().enumerate() {
        let model = &app.table.seats[seat];
        let actor = !app.busy() && app.table.turn.is_some_and(|(at, _)| at == seat);
        let selected = app.selected_seat == seat;
        let totals = model
            .hands
            .iter()
            .enumerate()
            .map(|(hand, _)| {
                let public = app.public_player_cards(seat, hand);
                if public.is_empty() {
                    "?".into()
                } else {
                    score(&public).0.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        let stake = if app.table.phase == Phase::Settled && !model.hands.is_empty() {
            app.table
                .settlements
                .iter()
                .filter(|r| r.seat == seat)
                .map(|r| r.stake)
                .sum()
        } else if model.hands.is_empty() {
            model.stakes.iter().sum()
        } else {
            model.hands.iter().map(|h| h.stake).sum::<i64>()
                + model.stakes[1]
                + model.stakes[2]
                + model.insurance
        };
        let brief = if target.height == 1 && !model.hands.is_empty() {
            totals.clone()
        } else if money(stake).chars().count() + 4 <= usize::from(target.width) {
            money(stake)
        } else {
            // A narrow seat shows its chip stack as a badge: the number, without the symbol.
            crate::presentation::figure(stake)
        };
        let mut lines = vec![Line::from(format!(
            "H{}{}{}",
            seat + 1,
            if actor { "›" } else { " " },
            brief
        ))];
        if target.height > 1 {
            let state = overview_state(app, seat);
            lines.push(Line::from(if totals.is_empty() {
                state.into()
            } else {
                format!("{totals} {state}")
            }));
        }
        let style = Style::default()
            .fg(if actor || selected { GOLD } else { MUTED })
            .bg(FELT);
        frame.render_widget(
            Paragraph::new(lines).style(if selected { style.underlined() } else { style }),
            *target,
        );
    }
}
fn overview_state(app: &App, seat: usize) -> &'static str {
    let model = &app.table.seats[seat];
    if model.hands.is_empty() {
        return if model.stakes[0] > 0 { "BET" } else { "EMPTY" };
    }
    if model
        .hands
        .iter()
        .enumerate()
        .any(|(hand, model)| app.public_player_cards(seat, hand).len() < model.cards.len())
    {
        return "DEAL";
    }
    if app.table.phase == Phase::Settled {
        return "RESULT";
    }
    if app.table.turn.is_some_and(|(at, _)| at == seat) && !app.busy() {
        return "PLAY";
    }
    if app.natural_public(seat, 0) {
        return "BJ";
    }
    if model.hands.iter().all(|hand| hand.stood) {
        "DONE"
    } else {
        "WAIT"
    }
}
fn render_seat(frame: &mut Frame, app: &mut App, seat: usize, area: Rect, compact: bool) {
    let focus = if app.busy() {
        app.selected_seat == seat
    } else {
        app.table.turn.is_some_and(|(s, _)| s == seat)
            || app.selected_seat == seat && app.table.betting()
    };
    let title = format!("HAND {}{}", seat + 1, if focus { " · FOCUS" } else { "" });
    let block = panel(&title).border_style(Style::default().fg(if focus { GOLD } else { MUTED }));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Block::default().style(Style::default().bg(FELT)), inner);
    let model = &app.table.seats[seat];
    if model.hands.is_empty() {
        let bets = Bet::ALL
            .iter()
            .map(|bet| {
                Line::from(format!(
                    "{} {} · {}{}",
                    bet.name(),
                    money(model.stakes[bet.index()]),
                    bet.mnemonic(),
                    seat + 1
                ))
            })
            .collect::<Vec<_>>();
        frame.render_widget(
            Paragraph::new(bets)
                .style(Style::default().fg(if focus { GOLD } else { WHITE }))
                .wrap(Wrap { trim: true }),
            inner,
        );
        return;
    }
    let hands = model.hands.len();
    let rowheight = (inner.height / hands as u16).max(1);
    for h in 0..hands {
        let y = inner.y + h as u16 * rowheight;
        if y >= inner.y + inner.height {
            break;
        }
        render_hand(
            frame,
            app,
            seat,
            h,
            Rect::new(inner.x, y, inner.width, rowheight.min(inner.bottom() - y)),
            compact,
        );
    }
}
fn render_hand_label(frame: &mut Frame, app: &App, seat: usize, hand: usize, area: Rect) -> u16 {
    let model = &app.table.seats[seat].hands[hand];
    let total = score(&app.public_player_cards(seat, hand));
    let stake = if app.table.phase == Phase::Settled {
        app.table
            .settlements
            .iter()
            .find(|r| r.seat == seat && r.hand == Some(hand))
            .map_or(model.stake, |r| r.stake)
    } else {
        model.stake
    };
    let identity = if model.from_split {
        format!("H{}.{} ", seat + 1, hand + 1)
    } else {
        String::new()
    };
    let actor = app.table.turn == Some((seat, hand)) && (!model.from_split || !app.busy());
    let total_label = format!(
        "{}{}{}",
        total.0,
        if total.1 { " soft" } else { "" },
        if total.0 > 21 { " · BUST" } else { "" }
    );
    let owner_with =
        |amount: String| format!("{}{identity}{amount}", if actor { "› " } else { "" });
    let width = usize::from(area.width);
    let fits = |owner: &str| {
        Line::from(format!("{owner} · {total_label}")).width() <= width
            || (model.from_split && area.height > 2 && Line::from(owner).width() <= width)
    };
    // A narrow hand shows its stake as a chip does, the bare figure; the book keeps the symbol.
    let owner = Some(owner_with(money(stake)))
        .filter(|owner| fits(owner))
        .unwrap_or_else(|| owner_with(crate::presentation::figure(stake)));
    let label = format!("{owner} · {total_label}");
    let stacked = model.from_split
        && Line::from(label.clone()).width() > usize::from(area.width)
        && area.height > 2;
    frame.render_widget(
        text(
            if stacked {
                format!("{owner}\n{total_label}")
            } else {
                label
            },
            if total.0 > 21 { RED } else { GOLD },
        ),
        Rect::new(area.x, area.y, area.width, if stacked { 2 } else { 1 }),
    );
    if stacked {
        2
    } else {
        1
    }
}
fn render_hand(
    frame: &mut Frame,
    app: &mut App,
    seat: usize,
    hand: usize,
    area: Rect,
    compact: bool,
) {
    let labelheight = render_hand_label(frame, app, seat, hand, area);
    let model = &app.table.seats[seat].hands[hand];
    // Split creation discloses the two original faces, not the presence or
    // geometry of replacements already computed by the local replay model.
    let from_split = model.from_split;
    let cards = if from_split {
        app.public_player_cards(seat, hand)
    } else {
        model.cards.clone()
    };
    let labels = area.height < 6 || cards.len() * 8 > area.width as usize;
    let cardheight = if labels {
        1
    } else if compact {
        3
    } else {
        5
    };
    let cardarea = Rect::new(
        area.x,
        area.y + labelheight,
        area.width,
        area.height.saturating_sub(labelheight),
    );
    if labels {
        let regions = crate::presentation::card_labels(
            frame,
            cardarea,
            cards.iter().enumerate().map(|(i, card)| {
                (
                    app.card_public(seat, hand, i).then(|| card.label()),
                    if card.red() { RED } else { WHITE },
                )
            }),
        );
        for (i, region) in regions.into_iter().enumerate() {
            app.card_areas.push((seat, hand, i, region));
        }
    } else {
        for (i, card) in cards.iter().enumerate() {
            let x = cardarea.x + i as u16 * 8;
            if x + 7 > cardarea.right() || cardarea.height == 0 {
                break;
            }
            let rect = Rect::new(x, cardarea.y, 7, cardheight.min(cardarea.height));
            app.card_areas.push((seat, hand, i, rect));
            let face = card.label();
            let public = app.card_public(seat, hand, i);
            card_tile(
                frame,
                rect,
                public.then_some(face.as_str()),
                if !public {
                    MUTED
                } else if card.red() {
                    RED
                } else {
                    WHITE
                },
                app.table.turn == Some((seat, hand)) && (!from_split || !app.busy()),
            );
        }
    }
    if from_split && cards.len() == 1 && app.busy() {
        reserve_split_arrival(app, seat, hand, cardarea, labels, cardheight);
    }
    if app.natural_public(seat, hand) && area.height > cardheight + 1 {
        let badge = Rect::new(area.x, area.y + cardheight + 1, area.width.min(12), 1);
        frame.render_widget(text("BLACKJACK 21", GREEN), badge);
        app.natural_areas.push((seat, badge));
    }
}
fn reserve_split_arrival(
    app: &mut App,
    seat: usize,
    hand: usize,
    area: Rect,
    labels: bool,
    height: u16,
) {
    // Invisible anchor for the already accepted Split's replacement cue.
    // It paints nothing and never inspects a future card.
    let (offset, width) = if labels { (4, 3) } else { (8, 7) };
    if area.width >= offset + width && area.height > 0 {
        app.card_areas.push((
            seat,
            hand,
            1,
            Rect::new(area.x + offset, area.y, width, height.min(area.height)),
        ));
    }
}
fn center(area: Rect, width: u16, height: u16) -> Rect {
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
    if app.table.betting() && app.table.active() > 0 {
        crate::economy::quote_ui::book_line(&app.preview_book(), width)
    } else {
        fallback
    }
}
