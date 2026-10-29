use crate::mega_ball::{app::App, board};
use crate::{
    navigation::render_popup,
    presentation::{money, panel, render_local_controls, text, BG, GOLD, MUTED, RED, WHITE},
    rendering::{
        compose, Composition, CurveColors, CurveStroke, FilledEllipse, HalfCellSurface, Sprite,
    },
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame,
};
const PAYTABLE_ROWS: [&str; 3] = [
    "1 ×1 · 2 ×5 · 3 ×50",
    "4 ×250 · 5 ×1,000",
    "6+ ×10,000 · max 500,000 CMLOC",
];

/// A refusal or an economy error is red while it is the message (CLIENT §5.8).
fn message_colour(a: &App) -> Color {
    if a.refusal.as_deref() == Some(a.message.as_str()) {
        RED
    } else {
        GOLD
    }
}
pub fn render(f: &mut Frame, a: &mut App) {
    let area = f.area();
    f.render_widget(
        Block::default().style(Style::default().bg(BG).fg(WHITE)),
        area,
    );
    if area.width < 64 || area.height < 22 {
        f.render_widget(
            text("MEGA BALL\nResize to64×22 · F1 games · q quit", GOLD),
            area,
        );
        return;
    }
    let compact = area.height < 32;
    let borders = if compact { Borders::TOP } else { Borders::ALL };
    let rows = Layout::vertical([
        Constraint::Length(if compact { 3 } else { 4 }),
        Constraint::Length(if compact {
            4
        } else if area.height >= 40 {
            18
        } else if area.height >= 36 {
            14
        } else {
            10
        }),
        Constraint::Min(7),
        Constraint::Length(if compact { 2 } else { 0 }),
        Constraint::Length(3),
        Constraint::Length(3),
    ])
    .split(area);
    header(f, a, rows[0], borders);
    machine(f, a, rows[1], borders);
    let cols =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).split(rows[2]);
    board::render_card(f, a, cols[0]);
    portfolio(f, a, cols[1], compact);
    if compact {
        f.render_widget(
            Paragraph::new(vec![
                Line::from(format!("Paytable · {}", PAYTABLE_ROWS[..2].join(" · "))),
                Line::from(format!(
                    "{} · Mega ×5–×100 · highest applies",
                    PAYTABLE_ROWS[2]
                )),
            ])
            .style(Style::default().fg(MUTED)),
            rows[3],
        );
    }
    let journey = journey(a, rows[4].width.saturating_sub(2));
    f.render_widget(
        journey.wrap(Wrap { trim: true }).block(panel("JOURNEY")),
        rows[4],
    );
    let footer = panel("KEYBOARD").borders(Borders::TOP);
    let inner = footer.inner(rows[5]);
    f.render_widget(footer, rows[5]);
    render_local_controls(
        f,
        inner,
        &[
            "b buy · i stake · Space play/skip · ←/→ card · n line · m",
            "u/x/r undo/clear/repeat · Home/End",
        ],
    );
    if let Some(menu) = &a.bet_menu {
        let projected = menu.clone().with_selected_refusal(a.candidate_refusal());
        crate::navigation::render_popup_with_rows(
            f,
            area,
            "BET · BUY CARDS",
            &projected,
            &a.quote_rows().lines(area.width.saturating_sub(4).min(70)),
        );
    }
    if let Some(menu) = &a.chips {
        render_popup(f, area, "SELECT CHIP · PER CARD", menu);
    }
}

fn header(f: &mut Frame, a: &App, area: Rect, borders: Borders) {
    let (mode, short) = if a.fixture.is_some() {
        ("ORDINARY CAPTURE REPLAY", "REPLAY")
    } else {
        ("LOCAL DEMO · PARITY OPEN", "DEMO")
    };
    let width = usize::from(area.width.saturating_sub(2));
    let fits = |line: &str| Line::from(line).width() <= width;
    let copy = if a.balance_unavailable() {
        format!(
            "MEGA BALL · {mode} · round {}\n{}",
            a.rounds,
            a.balance_label()
        )
    } else {
        let (balance, bet, ret, net) = (
            a.balance_label(),
            money(a.cost()),
            money(a.gross),
            money(a.net),
        );
        let amounts = format!("Bet {bet} · Ret {ret} · Net {net}");
        let full = format!("{balance} · {amounts}");
        let title = format!("MEGA BALL · {short} · R{} · {balance}", a.rounds);
        if fits(&full) {
            format!("MEGA BALL · {mode} · round {}\n{full}", a.rounds)
        } else if fits(&title) && fits(&amounts) {
            // A narrow header moves the balance onto the title row instead of clipping a figure.
            format!("{title}\n{amounts}")
        } else {
            format!(
                "MEGA BALL · {short} · R{}\n{}",
                a.rounds,
                crate::presentation::first_fitting(
                    &[full, format!("{balance} · Net {net}"), balance],
                    area.width.saturating_sub(2),
                )
            )
        }
    };
    f.render_widget(
        text(copy, WHITE).block(panel("CARD PURCHASES · 400 MAX · FREE CENTER").borders(borders)),
        area,
    );
}

fn machine(f: &mut Frame, a: &App, area: Rect, borders: Borders) {
    let block = panel("MACHINE · PUBLIC REVEAL ORDER").borders(borders);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let numbered = a
        .public_balls()
        .iter()
        .take(20)
        .map(|number| format!("{number:02}"))
        .collect::<Vec<_>>()
        .join(" ");
    let active_round = a
        .round
        .as_ref()
        .filter(|_| a.drawing || a.pending_settlement || a.cards.is_empty());
    let mega = active_round.map_or_else(
        || "awaiting draw".into(),
        |round| {
            (0..round.megas.len())
                .map(|i| match a.public_mega(i) {
                    (Some(number), Some(multiplier)) => format!("{number} ×{multiplier}"),
                    (None, Some(multiplier)) => format!("?? ×{multiplier} · OFFER"),
                    _ => "?? ×??".into(),
                })
                .collect::<Vec<_>>()
                .join(" · ")
        },
    );
    let status = if a.pending_settlement {
        "SETTLEMENT PENDING"
    } else if !a.drawing {
        "READY"
    } else if a.visible > 20 {
        "MEGA NUMBER · CHECK LINES"
    } else if a.public_mega(0).1.is_some() {
        "MEGA OFFER · NUMBER CONCEALED"
    } else if a.visible == 20 {
        "MEGA ANTICIPATION"
    } else {
        "NUMBERED DRAW"
    };
    let count = if !a.drawing && !a.pending_settlement && !a.cards.is_empty() {
        0
    } else {
        a.visible.min(20)
    };
    f.render_widget(
        text(format!("{status} · {count}/20"), GOLD),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );
    let public = a.public_mega(0);
    if inner.height < 6 {
        let face = public.0.map_or("??".into(), |n| format!("{n:02}"));
        f.render_widget(
            text(format!("╭─({face})─╮ Mega: {mega} ╰──╮"), GOLD),
            Rect::new(inner.x, inner.y + 1, inner.width, 1),
        );
    } else {
        f.render_widget(
            text(format!("Mega: {mega}"), GOLD),
            Rect::new(inner.x, inner.y + 1, inner.width, 1),
        );
        machine_object(
            f,
            a,
            Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 3),
        );
    }
    f.render_widget(
        text(numbered, MUTED),
        Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
    );
}

/// Original half-cell cylinder and curved return track; every face is already public.
fn machine_object(f: &mut Frame, a: &App, area: Rect) {
    let mut surface = HalfCellSurface::new((area.width, area.height));
    let geometry = MachineGeometry::new(surface.footprint());
    machine_shell(&mut surface, geometry);
    let balls = a.public_balls();
    let capacity = ((geometry.width - 12.0) / 7.0).floor().max(1.0) as usize;
    let first = balls.len().saturating_sub(capacity);
    let displayed = balls.len() - first;
    let destination = (geometry.slot(displayed.saturating_sub(1)), geometry.track_y);
    let flight = public_flight(a, geometry, destination);
    let moving = flight.is_some();
    let retained = displayed.saturating_sub(usize::from(moving));
    let mut objects = Vec::new();
    for (index, number) in balls.iter().skip(first).take(retained).enumerate() {
        objects.push(BallObject {
            center: (geometry.slot(index), geometry.track_y),
            radii: (2.8, 2.2 * geometry.scale),
            number: Some(*number),
        });
    }
    if let Some(ball) = flight {
        objects.push(ball);
    } else if a.drawing && a.visible <= 20 {
        let age = a.stage_elapsed().as_secs_f64();
        let progress = if a.visible == 20 {
            ((age - 0.6) / 0.65).clamp(0.0, 1.0)
        } else {
            (age / 0.5).clamp(0.0, 1.0)
        };
        objects.push(BallObject {
            center: (geometry.center, (5.2 - 1.4 * progress) * geometry.scale),
            radii: (4.2, 3.0 * geometry.scale),
            number: None,
        });
    }
    for ball in &objects {
        ball_shape(&mut surface, *ball);
    }
    let origin = (i32::from(area.x), i32::from(area.y));
    let raster = surface.resolve(f.buffer_mut(), origin);
    let mut sprites = [Sprite {
        public_buffer: &raster,
        origin,
        clip: area,
        layer: 0,
        id: 1,
    }];
    compose(
        f.buffer_mut(),
        &mut sprites,
        Composition {
            clip: area,
            protected: &[],
        },
    )
    .expect("one machine raster has one unique layer key");
    for ball in objects {
        ball_label(f, ball, area);
    }
    let offer = a.public_mega(0).1.map_or("×??".into(), |m| format!("×{m}"));
    f.render_widget(
        text(offer, GOLD)
            .centered()
            .style(Style::default().fg(GOLD).bg(Color::Rgb(24, 65, 123))),
        Rect::new(
            area.x + geometry.center as u16 - 3,
            area.y + (9.5 * geometry.scale / 2.0) as u16,
            6,
            1,
        ),
    );
}

#[derive(Clone, Copy)]
struct MachineGeometry {
    width: f64,
    center: f64,
    scale: f64,
    track_y: f64,
}

impl MachineGeometry {
    fn new(area: Rect) -> Self {
        let scale = f64::from(area.height) / 9.0;
        Self {
            width: f64::from(area.width),
            center: f64::from(area.width) * 0.49,
            scale,
            track_y: 15.0 * scale,
        }
    }

    fn slot(self, index: usize) -> f64 {
        5.0 + index as f64 * 7.0
    }

    fn path(self, end: (f64, f64), progress: f64) -> (f64, f64) {
        let right = self.width - 5.0;
        let start = (self.center, 3.8 * self.scale);
        let bend = right - 8.0;
        let points = if progress < 0.35 {
            [start, ((start.0 + bend) / 2.0, start.1), (bend, start.1)]
        } else if progress < 0.55 {
            [(bend, start.1), (right, start.1), (right, 9.4 * self.scale)]
        } else if progress < 0.75 {
            [(right, 9.4 * self.scale), (right, end.1), (bend, end.1)]
        } else {
            [(bend, end.1), ((bend + end.0) / 2.0, end.1), end]
        };
        let (begin, duration) = if progress < 0.35 {
            (0.0, 0.35)
        } else if progress < 0.55 {
            (0.35, 0.2)
        } else if progress < 0.75 {
            (0.55, 0.2)
        } else {
            (0.75, 0.25)
        };
        let t = ((progress - begin) / duration).clamp(0.0, 1.0);
        let u = 1.0 - t;
        (
            u * u * points[0].0 + 2.0 * u * t * points[1].0 + t * t * points[2].0,
            u * u * points[0].1 + 2.0 * u * t * points[1].1 + t * t * points[2].1,
        )
    }
}

fn material(light: (u8, u8, u8), body: (u8, u8, u8), depth: (u8, u8, u8)) -> CurveColors {
    CurveColors {
        light: Color::Rgb(light.0, light.1, light.2),
        body: Color::Rgb(body.0, body.1, body.2),
        depth: Color::Rgb(depth.0, depth.1, depth.2),
    }
}

fn machine_shell(surface: &mut HalfCellSurface, g: MachineGeometry) {
    let gold = material((252, 219, 116), (191, 143, 44), (112, 78, 20));
    let teal = material((141, 207, 189), (49, 128, 124), (19, 74, 78));
    let blue = material((53, 121, 184), (24, 65, 123), (12, 36, 84));
    let point = |x, y| (x, y * g.scale);
    for x in [g.center - 7.0, g.center + 7.0] {
        surface.stroke(CurveStroke {
            points: [point(x, 12.0), point(x, 14.0), point(x, 16.0)],
            radius: 0.8,
            colors: gold,
        });
    }
    let right = g.width - 5.0;
    let bend = right - 8.0;
    let paths = [
        [
            point(g.center, 3.8),
            point((g.center + bend) / 2.0, 3.8),
            point(bend, 3.8),
        ],
        [point(bend, 3.8), point(right, 3.8), point(right, 9.4)],
        [point(right, 9.4), point(right, 15.0), point(bend, 15.0)],
        [
            point(bend, 15.0),
            point((bend + 5.0) / 2.0, 15.0),
            point(5.0, 15.0),
        ],
    ];
    for (radius, colors) in [(2.7 * g.scale, gold), (2.0 * g.scale, teal)] {
        for points in paths {
            surface.stroke(CurveStroke {
                points,
                radius,
                colors,
            });
        }
    }
    let body = [
        point(g.center - 8.0, 9.5),
        point(g.center, 9.5),
        point(g.center + 8.0, 9.5),
    ];
    surface.stroke(CurveStroke {
        points: body,
        radius: 3.2 * g.scale,
        colors: gold,
    });
    surface.stroke(CurveStroke {
        points: body,
        radius: 2.5 * g.scale,
        colors: blue,
    });
    surface.ellipse(FilledEllipse {
        center: point(g.center, 6.6),
        radii: (11.2, 1.4 * g.scale),
        colors: gold,
    });
    surface.ellipse(FilledEllipse {
        center: point(g.center, 3.8),
        radii: (5.5, 3.8 * g.scale),
        colors: gold,
    });
    surface.ellipse(FilledEllipse {
        center: point(g.center, 4.7),
        radii: (4.4, 2.8 * g.scale),
        colors: material((42, 70, 65), (10, 31, 32), (4, 15, 19)),
    });
}

#[derive(Clone, Copy)]
struct BallObject {
    center: (f64, f64),
    radii: (f64, f64),
    number: Option<u8>,
}

fn public_flight(a: &App, g: MachineGeometry, destination: (f64, f64)) -> Option<BallObject> {
    if !a.drawing || a.reduced_motion || a.visible == 0 {
        return None;
    }
    let age = a.stage_elapsed().as_secs_f64();
    let progress = if a.visible <= 20 {
        if age >= 0.4 {
            return None;
        }
        age / 0.4
    } else {
        if age >= 0.55 {
            return None;
        }
        ((age - 0.15) / 0.4).clamp(0.0, 1.0)
    };
    let arrival = ((progress - 0.75) / 0.25).clamp(0.0, 1.0);
    Some(BallObject {
        center: g.path(destination, progress),
        radii: (4.2 - 1.4 * arrival, (3.0 - 0.8 * arrival) * g.scale),
        number: a.public_balls().last().copied(),
    })
}

fn ball_shape(surface: &mut HalfCellSurface, ball: BallObject) {
    surface.ellipse(FilledEllipse {
        center: ball.center,
        radii: ball.radii,
        colors: material((244, 221, 121), (189, 179, 81), (88, 135, 102)),
    });
    surface.ellipse(FilledEllipse {
        center: ball.center,
        radii: (ball.radii.0 * 0.65, ball.radii.1 * 0.78),
        colors: material((255, 255, 244), (239, 243, 226), (178, 198, 184)),
    });
}

fn ball_label(f: &mut Frame, ball: BallObject, area: Rect) {
    let x = ball.center.0.round() as u16;
    let y = (ball.center.1 / 2.0).floor() as u16;
    if x < 1 || x + 1 >= area.width || y >= area.height {
        return;
    }
    let face = ball.number.map_or("??".into(), |n| format!("{n:02}"));
    f.render_widget(
        text(face, Color::Rgb(9, 25, 29)).style(
            Style::default()
                .fg(Color::Rgb(9, 25, 29))
                .bg(Color::Rgb(239, 243, 226)),
        ),
        Rect::new(area.x + x - 1, area.y + y, 2, 1),
    );
}

fn portfolio(f: &mut Frame, a: &App, area: Rect, compact: bool) {
    let cards = a.display_cards();
    let selected = a.selected.min(cards.len().saturating_sub(1));
    let balls = a.public_balls();
    let settled = !a.drawing && !a.pending_settlement && a.cards.is_empty();
    let returns = if settled {
        a.round.as_ref().and_then(|r| r.returns().ok())
    } else {
        None
    };
    let mut lines = vec![];
    if let Some(returned) = returns.as_ref().and_then(|r| r.get(selected)) {
        lines.push(Line::from(crate::presentation::first_fitting(
            &[
                format!("Card returned {}", money(*returned)),
                format!("Returned {}", money(*returned)),
            ],
            area.width.saturating_sub(2),
        )));
    }
    if let Some(card) = cards.get(selected) {
        let completed = card.lines(&balls);
        let names = completed
            .iter()
            .map(|line| board::line_name(*line))
            .collect::<Vec<_>>();
        lines.push(Line::from(format!(
            "Lines {}",
            if names.is_empty() {
                "—".into()
            } else {
                names.join(" ")
            }
        )));
        let mega = board::qualification(a, selected);
        lines.push(Line::from(format!(
            "Mega {}",
            if mega.is_empty() {
                "none".into()
            } else {
                mega.iter()
                    .map(|(n, m)| format!("{n}×{m}"))
                    .collect::<Vec<_>>()
                    .join(" ")
                    + if mega.len() > 1 {
                        " · highest applies"
                    } else {
                        ""
                    }
            }
        )));
        lines.push(Line::from(format!("{} completed lines", completed.len())));
    }
    if compact {
        if let Some(returns) = &returns {
            lines.push(Line::from(format!(
                "{} winning cards · n line",
                returns.iter().filter(|r| **r > 0).count()
            )));
        } else {
            lines.push(Line::from(format!(
                "{} bought · n next line",
                a.cards.len()
            )));
        }
    } else {
        // The cap keeps its own row, so a narrow column never wraps its figure from the symbol.
        lines.extend(
            PAYTABLE_ROWS
                .iter()
                .flat_map(|row| row.split(" · max ").enumerate())
                .map(|(part, copy)| {
                    Line::from(if part == 0 {
                        copy.to_owned()
                    } else {
                        format!("max {copy}")
                    })
                }),
        );
        lines.push(Line::from(
            "Mega ×5–×100 boosts the whole card · two Megas: highest applies",
        ));
        let used: usize = lines
            .iter()
            .map(|line| {
                line.width()
                    .div_ceil(usize::from(area.width.saturating_sub(2).max(1)))
            })
            .sum();
        let available = usize::from(area.height.saturating_sub(2)).saturating_sub(used);
        if available > 1 {
            append_portfolio(a, &mut lines, returns.as_deref(), available - 1);
        }
    }
    f.render_widget(
        Paragraph::new(lines)
            .style(Style::default().fg(MUTED))
            .wrap(Wrap { trim: true })
            .block(panel("CARD RESULTS / PORTFOLIO")),
        area,
    );
}

fn append_portfolio(
    a: &App,
    lines: &mut Vec<Line<'static>>,
    returns: Option<&[i64]>,
    capacity: usize,
) {
    let cards = a.display_cards();
    let balls = a.public_balls();
    let completed_count = cards
        .iter()
        .filter(|card| !card.lines(&balls).is_empty())
        .count();
    lines.push(Line::from(format!(
        "{completed_count} cards with lines · n next"
    )));
    let capacity = capacity.clamp(1, 10);
    let first = a
        .selected
        .saturating_sub(capacity / 2)
        .min(cards.len().saturating_sub(capacity));
    for (index, card) in cards.iter().enumerate().skip(first).take(capacity) {
        let names = card
            .lines(&balls)
            .into_iter()
            .map(board::line_name)
            .collect::<Vec<_>>()
            .join(" ");
        let result = returns
            .and_then(|r| r.get(index))
            .map_or_else(String::new, |r| format!(" · {}", money(*r)));
        let qualified = if board::qualification(a, index).is_empty() {
            ""
        } else {
            " · MEGA"
        };
        lines.push(Line::styled(
            format!(
                "{} {:03} · {}{qualified}{result}",
                if index == a.selected { "›" } else { " " },
                index + 1,
                if names.is_empty() { "—" } else { &names }
            ),
            Style::default().fg(if index == a.selected { GOLD } else { MUTED }),
        ));
    }
}

fn journey(a: &App, width: u16) -> Paragraph<'static> {
    if a.message.starts_with("Run stopped") {
        return text(&a.message, message_colour(a));
    }
    if !a.drawing && !a.cards.is_empty() && a.refusal.as_deref() != Some(a.message.as_str()) {
        Paragraph::new(crate::economy::quote_ui::book_line(
            &a.preview_book(),
            width,
        ))
    } else {
        text(&a.message, message_colour(a))
    }
}
