//! Original felt targets and score-offer composition from the b946f860 witness.
use super::{app::App, ceremony::HandBook};
use crate::{
    blackjack::rules::Phase,
    presentation::{money, text, FELT, GOLD, MUTED, WHITE},
    rendering::{compose, AnchorPath, Composition, Sprite},
};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Layout, Offset, Rect},
    style::{Color, Modifier, Style},
    Frame,
};

pub fn offers(frame: &mut Frame, app: &mut App, area: Rect) {
    let book = HandBook::public(app);
    let next = next_hand_text(app);
    render_offers(frame, app, area, &book, next);
}

fn next_hand_text(app: &App) -> String {
    if app.cards.table.phase == Phase::Settled {
        if app.lightning.eligible_limit > 0 {
            format!(
                "NEXT HAND {}x · up to {}",
                app.lightning.carried_multiplier,
                money(app.lightning.eligible_limit)
            )
        } else {
            "NEXT HAND · no boost earned".into()
        }
    } else if app.cards.table.phase == Phase::Betting && app.lightning.eligible_limit > 0 {
        format!(
            "PENDING {}x · up to {} · reserve {}{}",
            app.lightning.carried_multiplier,
            money(app.lightning.eligible_limit),
            money(app.lightning.reserved_exposure()),
            carry_life_text(app.carry_life)
        )
    } else {
        "NEXT HAND · earned only by a winning hand".into()
    }
}

fn carry_life_text(life: Option<u32>) -> String {
    match life {
        Some(1) => " · last epoch".to_owned(),
        Some(left) => format!(" · {left} epochs left"),
        None => String::new(),
    }
}

fn render_offers(frame: &mut Frame, app: &mut App, area: Rect, book: &HandBook, next: String) {
    frame.render_widget(
        text(
            format!(
                "{} HAND {}x · qualified {}",
                if book.historical { "LAST" } else { "THIS" },
                book.multiplier,
                money(book.qualified)
            ),
            WHITE,
        ),
        Rect::new(area.x, area.y, area.width, 1),
    );
    frame.render_widget(
        text(next, GOLD),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );
    app.protected_areas
        .push(Rect::new(area.x, area.y, area.width, 2));
    let slots = Layout::horizontal([Constraint::Ratio(1, 6); 6]).split(Rect::new(
        area.x,
        area.y + 2,
        area.width,
        area.height.saturating_sub(2),
    ));
    for (i, name) in ["≤17", "18", "19", "20", "21", "BJ"]
        .into_iter()
        .enumerate()
    {
        let lit = book.historical && app.award.as_ref().is_some_and(|a| a.category == i);
        let quote = if app.cards.table.round > 0 {
            format!("{}x", app.lightning.quotes[i])
        } else {
            "—".into()
        };
        let r = slots[i];
        let anchor = hanging_offer(frame, r, name, &quote, lit);
        app.offer_areas[i] = anchor;
        app.protected_areas.push(r);
    }
}

fn hanging_offer(frame: &mut Frame, slot: Rect, name: &str, quote: &str, lit: bool) -> Rect {
    let color = if lit { GOLD } else { MUTED };
    if slot.height < 7 || slot.width < 9 {
        frame.render_widget(
            text(format!("╭ {name} ╮\n╰ {quote} ╯"), color).centered(),
            slot,
        );
        return Rect::new(slot.x + slot.width / 2, slot.bottom() - 1, 1, 1);
    }
    // Original terminal plaque: a suspension, framed face and tapered foot.
    // Selection is supplied only by the existing public-settlement gate.
    let width = 13.min(slot.width);
    let face = Rect::new(slot.x + (slot.width - width) / 2, slot.y, width, 7);
    let middle = width - 2;
    let border = Style::default().fg(color);
    let background = if lit {
        Color::Rgb(53, 42, 19)
    } else {
        Color::Rgb(20, 29, 30)
    };
    let surface = Style::default().bg(background).fg(color);
    let buffer = frame.buffer_mut();
    buffer.set_string(face.x + width / 2, face.y, "║", border);
    for y in face.y + 1..face.bottom() - 1 {
        buffer.set_string(face.x, y, " ".repeat(width as usize), surface);
    }
    buffer.set_string(
        face.x,
        face.y + 1,
        format!("╭{}╮", "─".repeat(middle as usize)),
        border,
    );
    for y in face.y + 2..face.y + 5 {
        buffer.set_string(face.x, y, "│", border);
        buffer.set_string(face.right() - 1, y, "│", border);
    }
    buffer.set_string(face.x, face.y + 5, "╲", border);
    buffer.set_string(face.right() - 1, face.y + 5, "╱", border);
    buffer.set_string(
        face.x + 1,
        face.y + 6,
        format!("╲{}╱", "─".repeat((width - 4) as usize)),
        border,
    );
    let title_x = face.x + (width - name.chars().count() as u16) / 2;
    buffer.set_string(
        title_x,
        face.y + 2,
        name,
        surface.add_modifier(Modifier::BOLD),
    );
    let quote_x = face.x + (width - quote.chars().count() as u16) / 2;
    buffer.set_string(
        quote_x,
        face.y + 4,
        quote,
        surface
            .fg(if lit { WHITE } else { GOLD })
            .add_modifier(Modifier::BOLD),
    );
    Rect::new(face.x + width / 2, face.bottom() - 1, 1, 1)
}

pub fn allocations(frame: &mut Frame, app: &mut App, area: Rect) {
    let book = HandBook::public(app);
    let columns = Layout::horizontal([Constraint::Percentage(50); 2]).split(area);
    let prefix = if book.historical { "LAST " } else { "" };
    for (i, (name, amount, suffix)) in [
        (
            "Qualified",
            book.qualified,
            format!(" @{}x", book.multiplier),
        ),
        ("Ordinary", book.principal - book.qualified, String::new()),
    ]
    .into_iter()
    .enumerate()
    {
        let r = columns[i];
        let color = if amount == 0 {
            MUTED
        } else if i == 0 {
            GOLD
        } else {
            WHITE
        };
        let chip = if amount > 0 { "◖●◗" } else { "◖○◗" };
        frame.render_widget(
            text(chip, color).centered(),
            Rect::new(r.x, r.y, r.width, r.height.saturating_sub(1)),
        );
        let copy = Rect::new(r.x, r.bottom() - 1, r.width, 1);
        app.allocation_areas[i] = copy;
        app.protected_areas.push(copy);
        frame.render_widget(
            text(
                format!(
                    "{prefix}{name} {} {}{suffix}",
                    if amount > 0 { "●" } else { "○" },
                    money(amount)
                ),
                color,
            )
            .style(Style::default().bg(FELT).fg(color)),
            copy,
        );
    }
}

pub fn award(frame: &mut Frame, app: &App) {
    let Some(award) = &app.award else {
        return;
    };
    let destination = app.allocation_areas[0];
    if destination.is_empty() {
        return;
    }
    let target = Rect::new(
        destination.x + destination.width / 2,
        destination.y.saturating_sub(1),
        1,
        1,
    );
    if award.impact() {
        frame.render_widget(
            // These three single-cell glyphs clear the preceding ASCII carrier
            // consistently in both narrow- and wide-emoji terminal profiles.
            text("◖ϟ◗", WHITE).centered(),
            Rect::new(destination.x, target.y, destination.width, 1),
        );
    }
    let Some(progress) = award.progress() else {
        return;
    };
    let path = AnchorPath {
        from: app.offer_areas[award.category],
        to: target,
        bend: Offset { x: -6, y: 0 },
    };
    let Some((x, y)) = path.project(progress) else {
        return;
    };
    let label = format!("[{}x]", award.multiplier);
    let width = label.len() as u16;
    let origin = (
        (x - f64::from(width - 1) / 2.0).round() as i32,
        y.round() as i32,
    );
    let clip = app.travel_clip;
    if origin.0 < i32::from(clip.x)
        || origin.1 < i32::from(clip.y)
        || origin.0 + i32::from(width) > i32::from(clip.right())
        || origin.1 >= i32::from(clip.bottom())
    {
        return;
    }
    let footprint = Rect::new(origin.0 as u16, origin.1 as u16, width, 1);
    if app.protected_areas.iter().any(|r| r.intersects(footprint)) {
        return;
    }
    let mut raster = Buffer::empty(Rect::new(0, 0, width, 1));
    raster.set_string(0, 0, label, Style::default().fg(GOLD).bg(FELT));
    // One public object: the layer key is unique by construction.
    let _ = compose(
        frame.buffer_mut(),
        &mut [Sprite {
            public_buffer: &raster,
            origin,
            clip,
            layer: 1,
            id: award.round as u64,
        }],
        Composition {
            clip,
            protected: &app.protected_areas,
        },
    );
}
