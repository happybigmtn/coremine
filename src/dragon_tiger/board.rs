//! Stable target geometry consumes the current book and public receipts only.
use crate::{
    dragon_tiger::{
        app::{App, TIGER_FACE_MS},
        rules::{Bet, Settlement},
    },
    presentation::{figure, first_fitting, money, text, GOLD, MUTED, RED, WHITE},
    rendering::{
        compose, rasterize_chip, AnchorPath, AnnularSectors, ChipSpec, ChipStyles, Composition,
        CurveColors, CurveStroke, FilledEllipse, HalfCellSurface, Sprite,
    },
};
use ratatui::{
    layout::{Constraint, Layout, Offset, Rect},
    style::{Color, Style},
    widgets::Paragraph,
    Frame,
};

// Original charcoal felt, with source-mapped Dragon / central ties / Tiger ownership.
pub(super) const FELT: Color = Color::Rgb(35, 33, 32);
const SEAM: Color = Color::Rgb(106, 91, 63);
// Public-result presentation only; retained source does not establish this path/clock.
const COLLECTION_MS: u64 = 850;

#[derive(Default)]
pub(super) struct Anchors {
    pub chips: Vec<(Bet, Rect)>,
    pub receipts: Vec<(usize, Rect)>,
}

pub(super) fn render(frame: &mut Frame, app: &App, area: Rect) -> Anchors {
    let inner = Rect::new(area.x + 1, area.y + 1, area.width - 2, area.height - 1);
    let columns = Layout::horizontal([
        Constraint::Percentage(32),
        Constraint::Percentage(36),
        Constraint::Percentage(32),
    ])
    .split(inner);
    let ties = Layout::vertical([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(columns[1]);
    contour(frame, area, columns[1]);
    let pending = app.public_pending_returns();
    let mut anchors = Anchors::default();
    let mut protected = Vec::new();
    let mut losses = Vec::new();
    for (bet, region) in [
        (Bet::Dragon, columns[0]),
        (Bet::Tiger, columns[2]),
        (Bet::Tie, ties[0]),
        (Bet::SuitedTie, ties[1]),
    ] {
        let height = region.height.min(if area.height >= 12 { 6 } else { 3 });
        let target = Rect::new(
            region.x,
            region.y + (region.height - height) / 2,
            region.width,
            height,
        );
        let receipt = pending
            .as_ref()
            .and_then(|rows| rows.iter().find(|r| r.bet == bet))
            .or_else(|| {
                if app.busy() || !app.table.book.is_empty() {
                    None
                } else {
                    app.table.settlements.iter().find(|r| r.bet == bet)
                }
            });
        let (chip, label) = render_target(frame, app, bet, target, receipt);
        protected.push(Rect::new(target.x, target.y, target.width, 1));
        protected.push(label);
        if receipt.is_some_and(|r| r.gross > 0) {
            let lane = if receipt.is_some_and(|r| r.half_return) {
                5
            } else {
                0
            };
            protected.push(Rect::new(
                target.x + lane,
                target.y + 1,
                target.width - lane,
                target.height - 2,
            ));
        }
        if let Some(row) = receipt.filter(|r| r.gross < r.stake) {
            losses.push((bet, target, row.stake - row.gross));
        }
        let detail = receipt_detail(bet, receipt, pending.is_some(), target.width);
        frame.render_widget(
            Paragraph::new(detail).centered().style(Style::default().fg(
                if receipt.is_some_and(|r| r.gross == 0) {
                    MUTED
                } else {
                    WHITE
                },
            )),
            label,
        );
        if let Some(chip) = chip {
            anchors.chips.push((bet, chip));
        }
        if !app.busy() {
            if let Some(index) = app.table.settlements.iter().position(|r| r.bet == bet) {
                anchors.receipts.push((index, label));
            }
        }
    }
    if pending.is_some() || (app.table.book.is_empty() && !app.table.settlements.is_empty()) {
        let tray = Rect::new(area.x, area.y, area.width, 1);
        frame.render_widget(
            text("HOUSE TRAY · S stake / P profit", MUTED).centered(),
            tray,
        );
        protected.push(tray);
        collect_losses(frame, app, area, &protected, &losses);
    }
    anchors
}

fn contour(frame: &mut Frame, area: Rect, centre: Rect) {
    let mut surface = HalfCellSurface::new((centre.width, centre.height));
    let size = surface.footprint();
    let middle = (f64::from(size.width) / 2.0, f64::from(size.height));
    surface.annular_sectors(
        AnnularSectors {
            center: middle,
            radii: (middle.0 - 0.25, middle.1 - 0.25),
            inner_ratio: 0.92,
            rotation: 0.0,
        },
        &[SEAM, SEAM],
    );
    surface.stroke(CurveStroke {
        points: [
            (0.75, middle.1),
            middle,
            (f64::from(size.width) - 0.75, middle.1),
        ],
        radius: 0.75,
        colors: CurveColors {
            light: SEAM,
            body: SEAM,
            depth: SEAM,
        },
    });
    let origin = (i32::from(centre.x), i32::from(centre.y));
    let raster = surface.resolve(frame.buffer_mut(), origin);
    compose(
        frame.buffer_mut(),
        &mut [Sprite {
            public_buffer: &raster,
            origin,
            clip: area,
            layer: 0,
            id: 0,
        }],
        Composition {
            clip: area,
            protected: &[],
        },
    )
    .expect("One central oval has a unique layer key");
}

fn render_target(
    frame: &mut Frame,
    app: &App,
    bet: Bet,
    target: Rect,
    receipt: Option<&Settlement>,
) -> (Option<Rect>, Rect) {
    let selected = app.selected == bet;
    let title = format!(
        "{} {} {}",
        if selected { "▸" } else { " " },
        bet.mnemonic(),
        bet.name()
    );
    let color = if selected || receipt.is_some_and(|r| r.gross > r.stake) {
        GOLD
    } else if bet == Bet::Dragon {
        RED
    } else {
        WHITE
    };
    let name = Rect::new(target.x + 1, target.y, target.width - 2, 1);
    frame.render_widget(
        Paragraph::new(title)
            .centered()
            .style(Style::default().fg(color)),
        name,
    );
    let label = Rect::new(target.x, target.bottom() - 1, target.width, 1);
    if let Some(row) = receipt {
        returned_chips(frame, target, name, label, row);
        return (None, label);
    }
    let stake = app.table.book.get(&bet).copied().unwrap_or(0);
    let value = if stake > 0 {
        Some(format!("{} placed", figure(stake)))
    } else {
        None
    };
    let Some(value) = value else {
        return (None, label);
    };
    let chip = paint_chip(frame, target, name, label, &value);
    (if stake > 0 { chip } else { None }, label)
}

fn returned_chips(frame: &mut Frame, target: Rect, name: Rect, label: Rect, row: &Settlement) {
    let target = if row.half_return {
        let lane = target.width.min(5);
        Rect::new(
            target.x + lane,
            target.y,
            target.width - lane,
            target.height,
        )
    } else {
        target
    };
    let principal = row.stake.min(row.gross);
    let profit = row.gross - principal;
    let parts = [("S", principal), ("P", profit)];
    let count = parts.iter().filter(|(_, amount)| *amount > 0).count() as u16;
    if count == 0 {
        return;
    }
    // Chips on the felt carry bare figures; the receipt line beside them carries the symbol.
    let stake_copy = format!("S{}", figure(principal));
    let profit_copy = format!("P{}", figure(profit));
    let first_width = if count == 1 {
        target.width
    } else {
        (target.width / 2)
            .max(stake_copy.len() as u16)
            .min(target.width - profit_copy.len() as u16)
    };
    let mut x = target.x;
    for (kind, amount) in parts {
        if amount == 0 {
            continue;
        }
        let width = if x == target.x {
            first_width
        } else {
            target.right() - x
        };
        let part = Rect::new(x, target.y, width, target.height);
        let copy = format!("{kind}{}", figure(amount));
        paint_chip(frame, part, name, label, &copy);
        x += width;
    }
}

fn collect_losses(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    protected: &[Rect],
    losses: &[(Bet, Rect, i64)],
) {
    let age = app
        .elapsed()
        .as_millis()
        .saturating_sub(u128::from(TIGER_FACE_MS));
    if app.reduced_motion || age >= u128::from(COLLECTION_MS) {
        return;
    }
    let progress = age as f32 / COLLECTION_MS as f32;
    for (index, (bet, target, _amount)) in losses.iter().enumerate() {
        let raster = rasterize_chip(ChipSpec {
            public_label: Some(bet.mnemonic()),
            space: (4, 1),
            stack_edges: 0,
            styles: ChipStyles {
                face: Style::default().fg(MUTED).bg(FELT),
                rim: Style::default().fg(MUTED).bg(FELT),
                depth: Style::default().fg(MUTED).bg(FELT),
                label: Style::default().fg(MUTED).bg(FELT),
            },
        });
        let path = AnchorPath {
            from: Rect::new(target.x + 1, target.y + 1, 4, 1),
            to: Rect::new(area.x + area.width / 2, area.y, 1, 1),
            bend: Offset {
                x: if target.x < area.width / 2 { -8 } else { 8 },
                y: -2,
            },
        };
        let Some((x, y)) = path.project(progress) else {
            continue;
        };
        let origin = (
            x.round() as i32 - i32::from(raster.footprint().width / 2),
            y.round() as i32,
        );
        let composition = Composition {
            clip: area,
            protected,
        };
        if let Some(mut sprite) = raster.sprite(origin, frame.buffer_mut(), composition) {
            sprite.id = index as u64;
            compose(
                frame.buffer_mut(),
                &mut [sprite],
                Composition {
                    clip: area,
                    protected,
                },
            )
            .expect("One collection carrier has a unique layer key");
        }
    }
}

fn paint_chip(
    frame: &mut Frame,
    target: Rect,
    name: Rect,
    label: Rect,
    value: &str,
) -> Option<Rect> {
    if target.height >= 6 && usize::from(target.width) >= value.len().max(5) {
        return Some(paint_round_chip(frame, target, value));
    }
    let raster = rasterize_chip(ChipSpec {
        public_label: Some(value),
        space: (target.width, 1),
        stack_edges: 0,
        styles: ChipStyles {
            face: Style::default().fg(GOLD).bg(FELT),
            rim: Style::default().fg(GOLD).bg(FELT),
            depth: Style::default().fg(MUTED).bg(FELT),
            label: Style::default().fg(GOLD).bg(FELT),
        },
    });
    let origin = (
        i32::from(target.x + (target.width - raster.footprint().width) / 2),
        i32::from(target.y + 1),
    );
    let protected = [name, label];
    let composition = Composition {
        clip: target,
        protected: &protected,
    };
    if let Some(sprite) = raster.sprite(origin, frame.buffer_mut(), composition) {
        compose(
            frame.buffer_mut(),
            &mut [sprite],
            Composition {
                clip: target,
                protected: &protected,
            },
        )
        .expect("One target chip has a unique layer key");
    }
    raster.label_area().map(|r| {
        Rect::new(
            origin.0 as u16 + r.x,
            origin.1 as u16 + r.y,
            r.width,
            r.height,
        )
    })
}

fn paint_round_chip(frame: &mut Frame, target: Rect, value: &str) -> Rect {
    let width = ratatui::text::Line::from(value).width() as u16;
    let disc = Rect::new(target.x + (target.width - 5) / 2, target.y + 1, 5, 3);
    let mut surface = HalfCellSurface::new((disc.width, disc.height));
    surface.ellipse(FilledEllipse {
        center: (2.5, 3.0),
        radii: (2.5, 3.0),
        colors: CurveColors {
            light: Color::Rgb(131, 128, 112),
            body: Color::Rgb(67, 66, 59),
            depth: Color::Rgb(46, 45, 41),
        },
    });
    surface.annular_sectors(
        AnnularSectors {
            center: (2.5, 3.0),
            radii: (2.5, 3.0),
            inner_ratio: 0.62,
            rotation: 0.0,
        },
        &[WHITE, SEAM, WHITE, SEAM, WHITE, SEAM, WHITE, SEAM],
    );
    let origin = (i32::from(disc.x), i32::from(disc.y));
    let raster = surface.resolve(frame.buffer_mut(), origin);
    compose(
        frame.buffer_mut(),
        &mut [Sprite {
            public_buffer: &raster,
            origin,
            clip: target,
            layer: 1,
            id: 0,
        }],
        Composition {
            clip: target,
            protected: &[],
        },
    )
    .expect("One rounded chip has a unique layer key");
    let label = Rect::new(
        target.x + (target.width - width) / 2,
        target.y + 4,
        width,
        1,
    );
    frame.render_widget(
        text(value, GOLD).style(Style::default().fg(GOLD).bg(FELT)),
        label,
    );
    label
}

fn receipt_detail(
    bet: Bet,
    receipt: Option<&crate::dragon_tiger::rules::Settlement>,
    is_pending: bool,
    width: u16,
) -> String {
    receipt.map_or_else(
        || match bet {
            Bet::Dragon | Bet::Tiger => "1:1 · ties HALF".into(),
            Bet::Tie => "11:1".into(),
            Bet::SuitedTie => "50:1".into(),
        },
        |row| {
            let kind = if row.half_return {
                "HALF"
            } else if row.gross > 0 {
                "WIN"
            } else {
                "LOSS"
            };
            let lead = if row.gross == 0 { "RETURN " } else { "" };
            let state = if is_pending {
                " · pending"
            } else {
                " returned"
            };
            // A target-local tag on the felt prefers the symbol, then its state, then the
            // bare figure; the receipt line keeps the exact amount with the symbol.
            first_fitting(
                &[
                    format!("{kind} {lead}{}{state}", money(row.gross)),
                    format!("{kind} {lead}{}{state}", figure(row.gross)),
                    format!("{kind} {lead}{}", money(row.gross)),
                    format!("{kind} {lead}{}", figure(row.gross)),
                ],
                width,
            )
        },
    )
}
