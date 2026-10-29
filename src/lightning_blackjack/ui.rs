use super::{
    app::{App, Target},
    board,
    ceremony::HandBook,
    rules::CHIPS,
};
use crate::{
    blackjack::rules::{score, Decision, Phase},
    navigation::render_popup,
    presentation::{card_tile, money, panel, text, BG, FELT, GOLD, MUTED, PANEL, RED, WHITE},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
    Frame,
};
pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    app.cards.card_areas.clear();
    app.protected_areas.clear();
    app.allocation_areas = [Rect::default(); 2];
    app.offer_areas = [Rect::default(); 6];
    app.travel_clip = Rect::default();
    if area.width < 64 || area.height < 22 {
        frame.render_widget(
            text(
                "LIGHTNING BLACKJACK\nResize to64×22 · F1 games · q quit",
                GOLD,
            ),
            area,
        );
        return;
    }
    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(if area.width >= 110 && area.height >= 34 {
            9
        } else {
            4
        }),
        Constraint::Min(9),
        Constraint::Length(3),
        Constraint::Length(3),
    ])
    .split(area);
    header(frame, app, rows[0]);
    board::offers(frame, app, rows[1]);
    let cols = if area.width >= 100 {
        Layout::horizontal([Constraint::Percentage(76), Constraint::Percentage(24)]).split(rows[2])
    } else {
        Layout::horizontal([Constraint::Min(0), Constraint::Length(0)]).split(rows[2])
    };
    let left = if cols[0].height < 12 {
        Layout::vertical([Constraint::Length(3), Constraint::Min(6)]).split(cols[0])
    } else {
        Layout::vertical([Constraint::Percentage(36), Constraint::Percentage(64)]).split(cols[0])
    };
    dealer(frame, app, left[0]);
    player(frame, app, left[1]);
    if !cols[1].is_empty() {
        book(frame, app, cols[1]);
    }
    footer(frame, app, rows[3]);
    let controls = controls(app);
    crate::presentation::render_local_controls(
        frame,
        rows[4],
        &controls.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    app.travel_clip = Rect::new(
        cols[0].x,
        rows[1].y,
        cols[0].width,
        cols[0].bottom() - rows[1].y,
    );
    board::award(frame, app);
    overlays(frame, app, area);
}

fn controls(app: &App) -> [String; 3] {
    if app.help {
        return [
            "Esc / e close notes · ? guide".into(),
            String::new(),
            String::new(),
        ];
    }
    if app.menu.is_some() {
        return [
            "↑↓ choose · mnemonic · Enter select · Esc close".into(),
            String::new(),
            String::new(),
        ];
    }
    if app.cards.busy() {
        return [
            "Space / Enter / Esc skip · input locked".into(),
            "? help · e evidence notes".into(),
            String::new(),
        ];
    }
    if app.cards.table.betting() {
        let mut actions = Vec::new();
        if app.can_place(CHIPS[app.chip]).is_ok() {
            actions.push("Enter place");
        }
        if app.can_start_deal().is_ok() {
            actions.push("Space deal");
        }
        let edits = betting_edits(app);
        return [
            format!("b bets · i chips · {}", actions.join(" · ")),
            edits,
            "? help · e evidence notes".into(),
        ];
    }
    let decisions = [
        (Decision::Hit, "h hit"),
        (Decision::Stand, "s stand"),
        (Decision::Double, "d double"),
        (Decision::Split, "p split"),
        (Decision::Insure, "y insure"),
        (Decision::DeclineInsurance, "n decline"),
    ];
    let legal = decisions
        .into_iter()
        .filter_map(|(decision, label)| {
            (app.cards.table.can_decide(decision).is_ok()
                && (app.fixture.is_none() || decision == Decision::Stand))
                .then_some(label)
        })
        .collect::<Vec<_>>();
    [
        legal.join(" · "),
        "b decisions".into(),
        "? help · e evidence notes".into(),
    ]
}

fn betting_edits(app: &App) -> String {
    let mut edits = Vec::new();
    if app.can_undo() {
        edits.push("u undo");
    }
    if app.cards.table.active() > 0 {
        edits.push("x clear");
    }
    if app.can_repeat() {
        edits.push("r repeat");
    }
    edits.join(" · ")
}

fn header(frame: &mut Frame, app: &App, area: Rect) {
    let title = if app.fixture.is_some() {
        "ORDINARY CAPTURE REPLAY"
    } else {
        "LOCAL DEMO / PARITY OPEN"
    };
    let active = app.cards.table.active() + app.lightning.pending_fee;
    let round = app.cards.table.round;
    let balance = format!("Balance {}", money(app.cards.table.balance));
    let amounts = format!(
        "active {} · returned {} · net {}",
        money(active),
        money(app.cards.table.last_gross),
        money(app.cards.table.last_net)
    );
    let full = format!("{balance} · {amounts}");
    let fits = |line: &str| Line::from(line).width() <= usize::from(area.width);
    // A narrow header moves the balance onto the title row instead of clipping a figure.
    let copy = if fits(&full) {
        format!("LIGHTNING BLACKJACK · {title} · ROUND {round}\n{full}")
    } else {
        format!("LIGHTNING BLACKJACK · ROUND {round} · {balance}\n{amounts}")
    };
    frame.render_widget(text(copy, WHITE), area);
}

fn dealer(frame: &mut Frame, app: &mut App, area: Rect) {
    let dealer = panel("DEALER · stands on all17");
    let d = dealer.inner(area);
    frame.render_widget(dealer, area);
    app.protected_areas
        .push(Rect::new(area.x, area.y, area.width, 1));
    app.cards.dealer_area = d;
    let public_dealer = app
        .cards
        .table
        .dealer
        .iter()
        .enumerate()
        .filter_map(|(i, c)| app.cards.dealer_public(i).then_some(*c))
        .collect::<Vec<_>>();
    let dealer_total = if public_dealer.is_empty() {
        "No public dealer cards".into()
    } else {
        format!("Public dealer total {}", score(&public_dealer).0)
    };
    if d.height < 3 || app.cards.table.dealer.len() * 8 > d.width as usize {
        let labels = app
            .cards
            .table
            .dealer
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if app.cards.dealer_public(i) {
                    c.label()
                } else {
                    "▧".into()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        frame.render_widget(
            text(
                format!(
                    "{labels}{}{dealer_total}",
                    if d.height == 1 { " · " } else { "\n" }
                ),
                WHITE,
            )
            .wrap(Wrap { trim: true }),
            d,
        );
        app.protected_areas
            .push(Rect::new(d.x, d.y, d.width, 2.min(d.height)));
    } else {
        let tiles = app.cards.dealer_tiles();
        for (i, card) in app.cards.table.dealer.iter().enumerate().take(tiles) {
            let x = d.x + i as u16 * 8;
            if x + 7 > d.x + d.width {
                break;
            }
            let public = app.cards.dealer_public(i);
            let face = card.label();
            app.protected_areas
                .push(Rect::new(x, d.y, 7, 5.min(d.height)));
            card_tile(
                frame,
                Rect::new(x, d.y, 7, 5.min(d.height)),
                public.then_some(face.as_str()),
                if !public {
                    MUTED
                } else if card.red() {
                    RED
                } else {
                    WHITE
                },
                public,
            );
        }
        if d.height >= 6 {
            app.protected_areas
                .push(Rect::new(d.x, d.y + 5, d.width, 1));
            frame.render_widget(
                text(dealer_total, MUTED),
                Rect::new(d.x, d.y + 5, d.width, 1),
            );
        }
    }
}

fn player(frame: &mut Frame, app: &mut App, area: Rect) {
    let panel = panel("PLAYER · MAIN + 100% FEE");
    let p = panel.inner(area);
    frame.render_widget(panel, area);
    frame.render_widget(Block::default().style(Style::default().bg(FELT)), p);
    app.protected_areas
        .push(Rect::new(area.x, area.y, area.width, 1));
    let chips_height = if p.height >= 10 { 3 } else { 2 };
    let cards = Rect::new(p.x, p.y, p.width, p.height.saturating_sub(chips_height));
    let hands = app.cards.table.seats[0].hands.len();
    if hands == 0 {
        let book = HandBook::public(app);
        frame.render_widget(
            text(
                format!(
                    "Main {} · qualified {} · fee {}\nb → m → Enter places one selected chip",
                    money(book.principal),
                    money(book.qualified),
                    money(book.fee)
                ),
                GOLD,
            )
            .wrap(Wrap { trim: true }),
            cards,
        );
        app.protected_areas.push(cards);
    } else {
        let rh = (cards.height / hands as u16).max(1);
        for h in 0..hands {
            player_hand(frame, app, cards, h, rh);
        }
    }
    board::allocations(
        frame,
        app,
        Rect::new(p.x, p.bottom() - chips_height, p.width, chips_height),
    );
}

fn player_hand(frame: &mut Frame, app: &mut App, p: Rect, h: usize, rh: u16) {
    let hand = &app.cards.table.seats[0].hands[h];
    let y = p.y + h as u16 * rh;
    if y >= p.y + p.height {
        return;
    }
    let public = app.cards.public_player_cards(0, h);
    let total = score(&public);
    let stake = if app.cards.table.phase == Phase::Settled {
        app.cards
            .table
            .settlements
            .iter()
            .find(|r| r.hand == Some(h))
            .map_or(hand.stake, |r| r.stake)
    } else {
        hand.stake
    };
    app.protected_areas.push(Rect::new(p.x, y, p.width, 1));
    frame.render_widget(
        text(hand_title(app, h, stake, total), GOLD),
        Rect::new(p.x, y, p.width, 1),
    );
    if rh < 6 || hand.cards.len() * 8 > p.width as usize {
        let r = Rect::new(
            p.x,
            y + 1,
            p.width,
            rh.saturating_sub(1).min(p.y + p.height - y - 1),
        );
        let regions = crate::presentation::card_labels(
            frame,
            r,
            hand.cards.iter().enumerate().map(|(i, card)| {
                (
                    app.cards.card_public(0, h, i).then(|| card.label()),
                    if card.red() { RED } else { WHITE },
                )
            }),
        );
        for (i, region) in regions.into_iter().enumerate() {
            app.protected_areas.push(region);
            app.cards.card_areas.push((0, h, i, region));
        }
    } else {
        for (i, card) in hand.cards.iter().enumerate() {
            let r = Rect::new(p.x + i as u16 * 8, y + 1, 7, 5.min(rh.saturating_sub(1)));
            let public = app.cards.card_public(0, h, i);
            let face = card.label();
            card_tile(
                frame,
                r,
                public.then_some(face.as_str()),
                if !public {
                    MUTED
                } else if card.red() {
                    RED
                } else {
                    WHITE
                },
                app.cards.table.turn == Some((0, h)),
            );
            app.protected_areas.push(r);
            app.cards.card_areas.push((0, h, i, r));
        }
    }
}

fn hand_title(app: &App, h: usize, stake: i64, total: (u8, bool)) -> String {
    if app.cards.table.phase == Phase::Settled {
        if let Some(receipt) = app
            .cards
            .table
            .settlements
            .iter()
            .find(|r| r.hand == Some(h))
        {
            return format!(
                "{} · HAND{} {} · stake {} · Main net {}",
                receipt.label,
                h + 1,
                total.0,
                money(stake),
                money(receipt.net)
            );
        }
    }
    format!(
        "{}HAND{} · stake {} · public {}{}",
        if app.cards.table.turn == Some((0, h)) {
            "› "
        } else {
            ""
        },
        h + 1,
        money(stake),
        total.0,
        if total.1 { " soft" } else { "" }
    )
}

fn book(frame: &mut Frame, app: &App, area: Rect) {
    let hand = HandBook::public(app);
    let mut book = vec![
        Line::from(app.cards.status()),
        Line::from(format!("Main {}", money(hand.principal))),
        Line::from(format!("Lightning portion {}", money(hand.qualified))),
        Line::from(format!("Mandatory fee {}", money(hand.fee))),
    ];
    for r in &app.cards.table.settlements {
        book.push(Line::from(format!(
            "{} · stake {} · net {}",
            r.label,
            money(r.stake),
            money(r.net)
        )));
    }
    frame.render_widget(
        Paragraph::new(book)
            .style(Style::default().fg(WHITE))
            .wrap(Wrap { trim: true })
            .block(panel("BET BOOK / CONSEQUENCES")),
        area,
    );
}

fn footer(frame: &mut Frame, app: &App, area: Rect) {
    render_chip_selector(frame, app, area);
    render_fee_summary(frame, app, area);
    let status = match app.strategy_advice() {
        Some(advice) => format!("{} · HINT {}", app.cards.status(), advice.name()),
        None => app.cards.status().to_string(),
    };
    frame.render_widget(
        text(status, WHITE),
        Rect::new(area.x, area.y + 2, area.width, 1),
    );
    render_reserved_book_summary(frame, app, area);
}

fn render_chip_selector(frame: &mut Frame, app: &App, area: Rect) {
    let chips = CHIPS
        .iter()
        .enumerate()
        .map(|(i, c)| {
            Span::styled(
                format!(" {}:{} ", i + 1, c / 100),
                Style::default().fg(if i == app.chip { GOLD } else { MUTED }),
            )
        })
        .collect::<Vec<_>>();
    let chip_row = Rect::new(area.x, area.y, area.width, 1);
    if app.cards.table.betting() && !app.cards.busy() && app.menu.is_none() {
        frame.render_widget(Paragraph::new(Line::from(chips)), chip_row);
    } else {
        frame.render_widget(
            text(
                format!("Selected chip {} · betting locked", money(CHIPS[app.chip])),
                MUTED,
            ),
            chip_row,
        );
    }
}

fn render_fee_summary(frame: &mut Frame, app: &App, area: Rect) {
    let book = HandBook::public(app);
    let label = if book.historical { "Last fee" } else { "Fee" };
    let limit_reached = !book.historical
        && app.lightning.eligible_limit > 0
        && book.principal > app.lightning.eligible_limit;
    frame.render_widget(
        text(
            format!(
                "{label} {} · total {} · {}",
                money(book.fee),
                money(book.principal + book.fee),
                if limit_reached {
                    "Lightning limit reached"
                } else {
                    &app.message
                }
            ),
            if app.refused() && !limit_reached {
                RED
            } else {
                MUTED
            },
        ),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );
}

fn render_reserved_book_summary(frame: &mut Frame, app: &App, area: Rect) {
    if app.cards.table.betting()
        && !app.cards.busy()
        && app.cards.table.active() > 0
        && !app.refused()
    {
        frame.render_widget(
            crate::economy::quote_ui::book_line(&app.cards.preview_book(), area.width),
            Rect::new(area.x, area.y + 2, area.width, 1),
        );
    }
}

fn overlays(frame: &mut Frame, app: &App, area: Rect) {
    if let Some(menu) = &app.menu {
        let chip = menu
            .entries()
            .first()
            .is_some_and(|e| matches!(e.value, Target::Chip(_)));
        let title = if chip {
            "SELECT CHIP"
        } else if app.cards.table.betting() {
            "LIGHTNING BLACKJACK BETS · FEE ADDED"
        } else {
            "LIGHTNING BLACKJACK DECISIONS"
        };
        if menu
            .selected()
            .is_some_and(|entry| matches!(entry.value, super::app::Target::Main))
        {
            let projected = menu.clone().with_selected_refusal(app.candidate_refusal());
            crate::navigation::render_popup_with_rows(
                frame,
                area,
                title,
                &projected,
                &app.cards
                    .precommit_rows(0, crate::blackjack::rules::Bet::Main, CHIPS[app.chip])
                    .lines(area.width.saturating_sub(4).min(70)),
            );
        } else {
            render_popup(frame, area, title, menu);
        }
    }
    if app.help {
        let r = Rect::new(
            area.x + 1,
            area.y + 1,
            area.width.saturating_sub(2),
            area.height.saturating_sub(2),
        );
        frame.render_widget(Clear, r);
        let help = concat!(
            "b m Enter: Main + equal fee. i: chips. Space: deal/skip.\n",
            "h/s/d/p: decisions. y/n: insurance. u/x/r: edit book.\n",
            "? replays guide. Esc/e closes notes. Your hand is paused.\n\n",
            "CONFIG: b946f860 / source a626d250. Newer 2c10175d has startup evidence only, ",
            "no accepted wager.\n\n",
            "OBSERVED: equal fee, qualified 2× win, 5× loss, soft17 earn → partial-qualification ",
            "loss. The guide combines separate recorded examples.\n\n",
            "OPEN: reference mixed winning/natural/push allocation, rounding, split/double ",
            "qualification, carry cancellation/reload.\n\n",
            "LOCAL POLICY: AUTHORED lightning-blackjack-carry-v2-reshuffle. Fresh 8-deck shoe ",
            "each round. Boost kept for 7 epochs, redeemed by your next Main up to its limit. ",
            "The seventh daily close forfeits an unused boost. t: declared hint; 0.389% cost ",
            "per Main + fee when followed, 12.67% with carry-blind basic strategy. ",
            "Testnet only; no EDGE. No PaperRNG or onchain authority."
        );
        frame.render_widget(
            text(help, WHITE)
                .style(Style::default().bg(PANEL))
                .wrap(Wrap { trim: true })
                .block(panel("KEYBOARD & EVIDENCE")),
            r,
        );
    }
}
