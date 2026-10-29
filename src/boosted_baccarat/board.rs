//! Shared five-target felt and public chip geometry; configured apps retain money authority.
use crate::{
    baccarat::rules::Winner,
    boosted_baccarat::{app::App as SharedApp, rules::Bet, ui::BoardAnchors},
    presentation::{money, GOLD, GREEN, MUTED, RED, WHITE},
    rendering::{
        compose, rasterize_chip, AnchorPath, ChipSpec, ChipStyles, Composition, Motion, MotionState,
    },
};
use ratatui::{
    layout::{Offset, Rect},
    style::{Color, Style},
    widgets::{
        canvas::{Canvas, Line},
        Paragraph,
    },
    Frame,
};
use std::{collections::BTreeMap, time::Duration};
use tachyonfx::Interpolation;

const FELT: Color = Color::Rgb(65, 23, 29);
const SEAM: Color = Color::Rgb(122, 75, 54);
const ROOMY_HEIGHT: u16 = 12;
#[derive(Clone, Copy)]
enum FlightKind {
    Place,
    Collect,
    Pay,
}
struct Flight {
    bet: Bet,
    kind: FlightKind,
    started: Duration,
    motion: Motion,
}
impl Flight {
    fn new(bet: Bet, kind: FlightKind, clock: Duration, age: Duration) -> Self {
        let mut motion = Motion::new(duration(kind), Interpolation::CubicOut);
        motion.advance_to(age);
        Self {
            bet,
            kind,
            started: clock.saturating_sub(age),
            motion,
        }
    }
}
#[derive(Default)]
pub(crate) struct BoardState {
    clock: Duration,
    book: BTreeMap<Bet, i64>,
    completion: Option<u64>,
    area: Rect,
    flights: Vec<Flight>,
}
impl BoardState {
    pub fn tick(&mut self, elapsed: Duration) {
        self.clock = self.clock.saturating_add(elapsed);
        for flight in &mut self.flights {
            flight
                .motion
                .advance_to(self.clock.saturating_sub(flight.started));
        }
    }
    pub fn cancel(&mut self) {
        self.flights.clear();
    }
    pub fn consume(&mut self, app: &SharedApp) {
        self.book = app.table.book.clone();
        self.completion = app.table.completed.map(|m| m.sequence);
        self.cancel();
    }
    pub fn observe_events(&mut self, app: &SharedApp, event_age: Duration) {
        let completion = app.table.completed.map(|m| m.sequence);
        if self.completion != completion {
            self.completion = completion;
            self.cancel();
            for row in &app.table.settlements {
                self.flights.push(Flight::new(
                    row.bet,
                    if row.gross == 0 {
                        FlightKind::Collect
                    } else {
                        FlightKind::Pay
                    },
                    self.clock,
                    event_age,
                ));
            }
        } else if self.book != app.table.book {
            self.flights.retain(|f| {
                matches!(f.kind, FlightKind::Place)
                    && app.table.book.get(&f.bet) == self.book.get(&f.bet)
            });
            if !app.busy() {
                for (&bet, &amount) in &app.table.book {
                    if amount > self.book.get(&bet).copied().unwrap_or(0) {
                        self.flights.push(Flight::new(
                            bet,
                            FlightKind::Place,
                            self.clock,
                            event_age,
                        ));
                    }
                }
            }
        }
        self.book = app.table.book.clone();
        if app.reduced_motion {
            self.cancel();
        }
        self.flights
            .retain(|f| f.motion.state() == MotionState::Active);
    }
}
fn duration(kind: FlightKind) -> Duration {
    Duration::from_millis(match kind {
        FlightKind::Place => 260,
        FlightKind::Collect => 500,
        FlightKind::Pay => 650,
    })
}

#[derive(Clone, Copy)]
struct Target {
    bet: Bet,
    label: Rect,
    chip: Rect,
    result: Rect,
}
fn target(area: Rect, bet: Bet, center: u16, y: u16, width: u16, roomy: bool) -> Target {
    let width = width.min(area.width);
    let x = (area.x + center)
        .saturating_sub(width / 2)
        .clamp(area.x, area.right() - width);
    Target {
        bet,
        label: Rect::new(x, area.y + y, width, 1),
        chip: Rect::new(x, area.y + y + 1, width, 1),
        result: Rect::new(x, area.y + y + if roomy { 4 } else { 1 }, width, 1),
    }
}
fn targets(area: Rect) -> [Target; 5] {
    let roomy = area.height >= ROOMY_HEIGHT;
    let pair_y = if roomy { 1 } else { 0 };
    let main_y = if roomy { area.height / 2 } else { 2 };
    let pair_width = if roomy {
        area.width / 3
    } else {
        area.width / 2
    };
    let main_width = area.width / 3;
    [
        target(area, Bet::Player, area.width / 6, main_y, main_width, roomy),
        target(
            area,
            Bet::Banker,
            area.width * 5 / 6,
            main_y,
            main_width,
            roomy,
        ),
        target(area, Bet::Tie, area.width / 2, main_y, main_width, roomy),
        target(
            area,
            Bet::PlayerPair,
            area.width / 4,
            pair_y,
            pair_width,
            roomy,
        ),
        target(
            area,
            Bet::BankerPair,
            area.width * 3 / 4,
            pair_y,
            pair_width,
            roomy,
        ),
    ]
}
fn line(frame: &mut Frame, rect: Rect, value: String, color: Color) -> Rect {
    let width = ratatui::text::Line::from(value.as_str())
        .width()
        .min(usize::from(rect.width)) as u16;
    let footprint = Rect::new(rect.x + (rect.width - width) / 2, rect.y, width, 1);
    frame.render_widget(
        Paragraph::new(value)
            .centered()
            .style(Style::default().fg(color).bg(FELT)),
        rect,
    );
    footprint
}
fn chip_styles(color: Color) -> ChipStyles {
    ChipStyles {
        face: Style::default().fg(SEAM).bg(FELT),
        rim: Style::default().fg(color).bg(FELT),
        depth: Style::default().fg(color).bg(FELT),
        label: Style::default().fg(WHITE).bg(SEAM),
    }
}
fn placed_chip(frame: &mut Frame, slot: Rect, label: &str) -> Rect {
    let raster = rasterize_chip(ChipSpec {
        public_label: Some(label),
        space: (slot.width, 3),
        stack_edges: 0,
        styles: chip_styles(GOLD),
    });
    let shape = raster.footprint();
    let footprint = Rect::new(
        slot.x + (slot.width - shape.width) / 2,
        slot.y,
        shape.width,
        shape.height,
    );
    let clip = frame.area();
    let composition = Composition {
        clip,
        protected: &[],
    };
    if raster.label_area().is_some() {
        if let Some(sprite) = raster.sprite(
            (i32::from(footprint.x), i32::from(footprint.y)),
            frame.buffer_mut(),
            composition,
        ) {
            compose(
                frame.buffer_mut(),
                &mut [sprite],
                Composition {
                    clip,
                    protected: &[],
                },
            )
            .expect("one target chip has a unique layer key");
            return footprint;
        }
    }
    line(frame, slot, label.into(), WHITE)
}
/// The shared owner processes its existing chip/result cues at these semantic anchors.
pub(crate) fn render_board(
    frame: &mut Frame,
    app: &SharedApp,
    area: Rect,
    _elapsed: Duration,
    state: &mut BoardState,
) -> BoardAnchors {
    if state.area != area {
        if !state.area.is_empty() {
            state.cancel();
        }
        state.area = area;
    }
    state.observe_events(app, Duration::ZERO);
    let roomy = area.height >= ROOMY_HEIGHT;
    frame.render_widget(
        Canvas::default()
            .background_color(FELT)
            .x_bounds([0., f64::from(area.width)])
            .y_bounds([0., f64::from(area.height)])
            .paint(|ctx| {
                if !roomy {
                    return;
                }
                let width = f64::from(area.width);
                let height = f64::from(area.height);
                // The lower rail is a continuous shallow curve, not five boxed cells.
                for i in 1..area.width {
                    let x = f64::from(i);
                    let previous = x - 1.;
                    let rail = |x: f64| 0.5 + 3. * ((x - width / 2.) / (width / 2.)).powi(2);
                    ctx.draw(&Line {
                        x1: previous,
                        y1: rail(previous),
                        x2: x,
                        y2: rail(x),
                        color: GOLD,
                    });
                }
                // A subdued felt contour separates near-hand Pair targets from the rail.
                for i in 3..area.width.saturating_sub(2) {
                    let x = f64::from(i);
                    let contour =
                        |x: f64| height / 2. + 1. + 1.8 * ((x - width / 2.) / (width / 2.)).powi(2);
                    ctx.draw(&Line {
                        x1: x - 1.,
                        y1: contour(x - 1.),
                        x2: x,
                        y2: contour(x),
                        color: SEAM,
                    });
                }
                // Recessed central Tie bowl preserves the reference target relationship.
                for i in 1..=60 {
                    let angle = f64::from(i) * std::f64::consts::PI / 60.;
                    let previous = f64::from(i - 1) * std::f64::consts::PI / 60.;
                    let point = |a: f64| (width / 2. + width / 6. * a.cos(), 0.7 + 5.5 * a.sin());
                    let (x1, y1) = point(previous);
                    let (x2, y2) = point(angle);
                    ctx.draw(&Line {
                        x1,
                        y1,
                        x2,
                        y2,
                        color: SEAM,
                    });
                }
            }),
        area,
    );
    let positions = targets(area);
    let receipts = app.result_rows();
    let mut anchors = BoardAnchors {
        wagers: vec![],
        results: vec![],
    };
    let mut protected = Vec::with_capacity(15);
    for t in positions {
        let selected = app.selected == t.bet;
        let winner = matches!(
            (t.bet, app.public_result()),
            (Bet::Player, Some(Winner::Player))
                | (Bet::Banker, Some(Winner::Banker))
                | (Bet::Tie, Some(Winner::Tie))
        );
        let color = if selected || winner {
            GOLD
        } else if t.bet == Bet::Player {
            GREEN
        } else if t.bet == Bet::Banker {
            RED
        } else {
            WHITE
        };
        let label = format!(
            "{} {} {}",
            if selected { "▸" } else { " " },
            t.bet.mnemonic(),
            t.bet.name()
        );
        protected.push(line(frame, t.label, label, color));
        let stake = app.table.book.get(&t.bet).copied().unwrap_or(0);
        let last = receipts
            .iter()
            .enumerate()
            .find(|(_, r)| r.label == t.bet.name());
        let returned = if stake == 0 {
            last.filter(|(_, r)| r.gross > 0).map(|(_, r)| r.gross)
        } else {
            None
        };
        let chip_amount = if stake > 0 { Some(stake) } else { returned };
        let live = if let Some(amount) = chip_amount {
            // A chip on the felt carries the bare figure (CLIENT §2.2 "Money").
            format!("◉ {}", crate::presentation::figure(amount))
        } else if last.is_some() {
            "·".into()
        } else {
            "○".into()
        };
        if !roomy && matches!(t.bet, Bet::PlayerPair | Bet::BankerPair) {
            let value = last.map_or(live.clone(), |(_, r)| {
                felt_tag(
                    &format!("{live} · {} · RETURN ", r.kind.label()),
                    r.gross,
                    t.chip.width,
                )
            });
            protected.push(line(
                frame,
                t.chip,
                value,
                if chip_amount.is_some() { WHITE } else { MUTED },
            ));
        } else {
            protected.push(if roomy && chip_amount.is_some() {
                placed_chip(frame, t.chip, &live)
            } else {
                line(
                    frame,
                    t.chip,
                    live,
                    if chip_amount.is_some() { WHITE } else { MUTED },
                )
            });
            if let Some((index, row)) = last {
                let rect = if roomy {
                    t.result
                } else {
                    Rect::new(t.chip.x, t.chip.y + 1, t.chip.width, 1)
                };
                let result = felt_tag(
                    &format!("{} · RETURN ", row.kind.label()),
                    row.gross,
                    rect.width,
                );
                protected.push(line(
                    frame,
                    rect,
                    result,
                    if row.gross > 0 { GOLD } else { MUTED },
                ));
                anchors.results.push((index, rect));
            } else if roomy {
                let ratio = app.rules().ratio(t.bet);
                protected.push(line(frame, t.result, ratio.into(), MUTED));
            }
        }
        if let Some((index, _)) = last {
            if !roomy && matches!(t.bet, Bet::PlayerPair | Bet::BankerPair) {
                anchors.results.push((index, t.chip));
            }
        }
        if stake > 0 {
            anchors.wagers.push((t.bet, t.chip));
        }
    }
    // These are decorative carriers after acknowledgment/credit, never predicted money.
    let mut rasters = Vec::with_capacity(state.flights.len());
    let mut origins = Vec::with_capacity(state.flights.len());
    for (id, flight) in state.flights.iter().enumerate() {
        let t = positions.iter().find(|t| t.bet == flight.bet).unwrap();
        let anchor = (t.chip.x + t.chip.width / 2, t.chip.y + u16::from(roomy));
        let rail = (
            area.x + area.width / 2,
            area.bottom() - if roomy { 2 } else { 1 },
        );
        // Collect toward the dealer gap, clear of the Pair names and receipts.
        let house = (area.x + area.width / 2, area.y);
        let (from, to) = match flight.kind {
            FlightKind::Place => (rail, anchor),
            FlightKind::Collect => (anchor, house),
            FlightKind::Pay => (anchor, rail),
        };
        let path = AnchorPath {
            from: Rect::new(from.0, from.1, 1, 1),
            to: Rect::new(to.0, to.1, 1, 1),
            bend: Offset {
                x: if anchor.0 < rail.0 { -2 } else { 2 },
                y: if roomy { -2 } else { 0 },
            },
        };
        if let Some((x, y)) = path.project(flight.motion.progress()) {
            let color = if matches!(flight.kind, FlightKind::Collect) {
                MUTED
            } else {
                GOLD
            };
            let raster = rasterize_chip(ChipSpec {
                public_label: None,
                space: if roomy { (12, 3) } else { (1, 1) },
                stack_edges: 0,
                styles: chip_styles(color),
            });
            let half_width = i32::from(raster.footprint().width / 2);
            rasters.push(raster);
            origins.push((id as u64, (x.round() as i32 - half_width, y.round() as i32)));
        }
    }
    let mut sprites: Vec<_> = rasters
        .iter()
        .zip(origins)
        .filter_map(|(raster, (id, origin))| {
            let mut sprite = raster.sprite(
                origin,
                frame.buffer_mut(),
                Composition {
                    clip: area,
                    protected: &protected,
                },
            )?;
            sprite.id = id;
            Some(sprite)
        })
        .collect();
    // Unique enumeration keys cannot fail; composition is read-only with respect to authority.
    compose(
        frame.buffer_mut(),
        &mut sprites,
        Composition {
            clip: area,
            protected: &protected,
        },
    )
    .expect("Boosted-card flight layer keys are unique");
    anchors
}

/// A result tag on a target: the amount with the currency symbol when it fits, else the bare
/// figure, as on the felt's chips; the receipt keeps the exact amount with the symbol.
fn felt_tag(lead: &str, amount: i64, width: u16) -> String {
    crate::presentation::first_fitting(
        &[
            format!("{lead}{}", money(amount)),
            format!("{lead}{}", crate::presentation::figure(amount)),
        ],
        width,
    )
}
