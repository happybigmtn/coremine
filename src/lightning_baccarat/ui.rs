//! Public selected-card arrivals and hand-linked strikes, independent of money authority.
use crate::{
    baccarat::rules::{Card, Winner},
    boosted_baccarat::app::App as SharedApp,
    lightning_baccarat::app::App,
    presentation::{money, panel, text, BG, GOLD, MUTED, WHITE},
    rendering::{CardDetail, CardTurnGeometry},
};
use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use std::{collections::BTreeMap, time::Duration};

const ARRIVAL_MS: u64 = 320;
const STRIKE_MS: u64 = 420;

#[derive(Clone, Copy, PartialEq, Eq)]
struct PublicSelection {
    card: Card,
    multiplier: u16,
    sides: u8,
}

/// Observe public transitions on ticks; redraws never create or advance cues.
#[derive(Default)]
pub(super) struct Ceremony {
    round: Option<u64>,
    slots: BTreeMap<usize, PublicSelection>,
    arrivals: BTreeMap<usize, Duration>,
    strikes: BTreeMap<(usize, usize), Duration>,
    area: Rect,
}
impl Ceremony {
    pub fn cancel(&mut self) {
        self.arrivals.clear();
        self.strikes.clear();
    }

    pub fn advance(&mut self, app: &SharedApp, elapsed: Duration) {
        for age in self.arrivals.values_mut().chain(self.strikes.values_mut()) {
            *age += elapsed;
        }
        self.arrivals
            .retain(|_, age| age.as_millis() < u128::from(ARRIVAL_MS));
        self.strikes
            .retain(|_, age| age.as_millis() < u128::from(STRIKE_MS));
        self.observe(app, elapsed <= Duration::from_millis(STRIKE_MS));
    }

    pub fn observe(&mut self, app: &SharedApp, animate: bool) {
        let round = app.table.rounds + u64::from(app.busy());
        if self.round != Some(round) {
            self.round = Some(round);
            self.slots.clear();
            self.cancel();
        }
        let animate = animate && app.busy() && !app.reduced_motion;
        for (index, selected) in app.public_lightning().iter().enumerate() {
            let sides = public_matches(app, selected.card);
            let current = PublicSelection {
                card: selected.card,
                multiplier: selected.multiplier,
                sides,
            };
            let previous = self.slots.insert(index, current);
            if previous.is_none() && animate {
                self.arrivals.insert(index, Duration::ZERO);
            }
            let before = previous.map_or(0, |slot| slot.sides);
            for side in 0..2 {
                if sides & (1 << side) != 0 && before & (1 << side) == 0 && animate {
                    self.strikes.insert((index, side), Duration::ZERO);
                }
            }
        }
        if !app.busy() || app.reduced_motion {
            self.cancel();
        }
    }

    pub fn selection(&mut self, frame: &mut Frame, app: &SharedApp, area: Rect) {
        if self.area != area {
            self.area = area;
            self.cancel();
        }
        let title = selection_title(self.slots.len(), &principal_and_fee(app), area.width);
        let block =
            panel(&title).title_bottom(Line::from("Matches raise potential · only winners pay"));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let columns = Layout::horizontal([Constraint::Ratio(1, 5); 5]).split(inner);
        for (index, column) in columns.iter().enumerate() {
            let Some(slot) = self.slots.get(&index) else {
                let label = if app.busy() && app.elapsed().as_millis() < 2800 {
                    "SEALED"
                } else {
                    "—"
                };
                frame.render_widget(text(label, MUTED).alignment(Alignment::Center), *column);
                continue;
            };
            let age = self.arrivals.get(&index).map(|age| age.as_millis() as u64);
            selection_card(
                frame,
                *column,
                (slot.card, slot.multiplier),
                match_label(slot.sides, app.public_result()),
                age,
            );
        }
    }

    pub fn strikes(&self, frame: &mut Frame, stage: Rect) {
        if stage.width == 0 || self.area.width == 0 {
            return;
        }
        let clip = frame.area();
        for ((index, side), age) in &self.strikes {
            let from = self.area.x
                + 1
                + (self.area.width.saturating_sub(2) * (*index as u16 * 2 + 1)) / 10;
            let to = stage.x + stage.width * (*side as u16 * 2 + 1) / 4;
            let y = self.area.bottom().saturating_sub(1);
            if y >= clip.bottom() {
                continue;
            }
            let fraction = (age.as_secs_f64() / 0.16).min(1.0);
            let end =
                (f64::from(from) + f64::from(to as i32 - from as i32) * fraction).round() as u16;
            let color = if age.as_millis() < 220 { WHITE } else { GOLD };
            for x in from.min(end)..=from.max(end) {
                if x >= clip.x && x < clip.right() {
                    frame.render_widget(
                        text(
                            if x == end {
                                "ϟ"
                            } else if (x + *index as u16).is_multiple_of(2) {
                                "╱"
                            } else {
                                "╲"
                            },
                            color,
                        ),
                        Rect::new(x, y, 1, 1),
                    );
                }
            }
            if age.as_millis() >= 160 && to < clip.right() {
                frame.render_widget(text("▼", GOLD), Rect::new(to, y, 1, 1));
            }
        }
    }
}

/// The book on the felt (or locked in the coup) as principal plus its separate fee; with no
/// book, the next chip's. Display only: the table's book remains the money authority.
pub(super) fn principal_and_fee(app: &SharedApp) -> String {
    if app.table.book.is_empty() {
        let stake = app.rules().chips[app.chip];
        format!("{} +{} fee", money(stake), money(app.rules().fee(stake)))
    } else {
        format!(
            "book {} +{} fee",
            money(app.table.principal()),
            money(app.table.fees())
        )
    }
}

/// The widest title that fits between the panel's corners; the stake copy is never clipped,
/// so the reveal count gives way first on a compact table with a large book.
fn selection_title(revealed: usize, stake: &str, width: u16) -> String {
    // `panel` pads the title with a space each side, inside the two border corners.
    let room = usize::from(width.saturating_sub(4));
    [
        format!("LIGHTNING · {revealed} revealed · {stake}"),
        format!("LIGHTNING · {stake}"),
        stake.to_owned(),
    ]
    .into_iter()
    .find(|title| Line::from(title.as_str()).width() <= room)
    .unwrap_or_else(|| stake.to_owned())
}

fn public_matches(app: &SharedApp, card: Card) -> u8 {
    let mut sides = 0;
    for side in 0..2 {
        if (0..3).any(|index| app.public_card(side, index) == Some(card)) {
            sides |= 1 << side;
        }
    }
    sides
}

fn match_label(sides: u8, winner: Option<Winner>) -> &'static str {
    match (sides, winner) {
        (0, _) => "SELECTED",
        (1, None) => "P MATCH",
        (2, None) => "B MATCH",
        (1, Some(Winner::Player)) | (3, Some(Winner::Player)) => "P WIN",
        (2, Some(Winner::Banker)) | (3, Some(Winner::Banker)) => "B WIN",
        (1, Some(Winner::Banker)) => "P LOST",
        (2, Some(Winner::Player)) => "B LOST",
        (_, Some(Winner::Tie)) => "TIE MATCH",
        _ => "P+B MATCH",
    }
}

/// Original card object: public payload only, with a short edge-to-face arrival.
pub(super) fn selection_card(
    frame: &mut Frame,
    area: Rect,
    (card, multiplier): (Card, u16),
    label: &str,
    age: Option<u64>,
) {
    let value = format!("{} ×{}", card.label(), multiplier);
    let value_width = Line::from(value.as_str()).width() as u16;
    let label_width = Line::from(label).width() as u16;
    let Some(geometry) =
        CardTurnGeometry::fit(area, value_width.max(label_width).saturating_add(2))
    else {
        return;
    };
    let progress = age.map_or(1.0, |ms| (ms as f64 / ARRIVAL_MS as f64).min(1.0));
    if progress < 0.28 {
        if geometry.detail == CardDetail::Portrait {
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED));
            let inside = block.inner(geometry.full);
            let pattern = (0..inside.height)
                .map(|_| "▒".repeat(usize::from(inside.width)))
                .collect::<Vec<_>>()
                .join("\n");
            frame.render_widget(text(pattern, MUTED).block(block), geometry.full);
        } else {
            frame.render_widget(
                text("▧ ▧ ▧\nTURNING", MUTED).alignment(Alignment::Center),
                geometry.full,
            );
        }
        return;
    }
    let face = ((progress - 0.5) * 2.0).clamp(0.0, 1.0);
    let Some(rect) = geometry.aperture(face as f32, frame.area()) else {
        return;
    };
    if progress < 0.5 {
        for y in rect.y..rect.bottom() {
            frame.render_widget(text("┃", GOLD), Rect::new(rect.x, y, 1, 1));
        }
        return;
    }
    let color = if card.suit == 1 || card.suit == 2 {
        // Dark red preserves suit identity against both selected gold and matched white paper.
        Color::Rgb(118, 24, 36)
    } else {
        BG
    };
    let paper = if label != "SELECTED" { WHITE } else { GOLD };
    if geometry.detail == CardDetail::Compact {
        // Public copy stays complete outside the turning sliver. Color the cells
        // on the paper separately, keeping every digit readable throughout.
        frame.render_widget(Block::default().style(Style::default().bg(paper)), rect);
        frame.render_widget(
            Paragraph::new(format!("{value}\n{label}"))
                .centered()
                .style(Style::default().fg(WHITE)),
            geometry.full,
        );
        let buffer = frame.buffer_mut();
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                buffer[(x, y)].set_fg(color);
            }
        }
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BG));
    let inside = block.inner(rect);
    // Never display a clipped rank or multiplier as if it were the whole value.
    let copy = format!(
        "{}\n{}\n{}",
        if inside.width >= value_width {
            value.as_str()
        } else {
            ""
        },
        card.label().chars().last().unwrap_or(' '),
        if inside.width >= label_width {
            label
        } else {
            ""
        },
    );
    frame.render_widget(
        Paragraph::new(copy)
            .centered()
            .block(block)
            .style(Style::default().fg(color).bg(paper)),
        rect,
    );
}

pub fn render(frame: &mut Frame, app: &mut App) {
    app.render_frame(frame, Duration::ZERO);
}
