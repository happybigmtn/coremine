//! Golden Wealth's public selection ceremony; rules and hand authority stay shared.
use crate::{
    baccarat::rules::{Card, Winner},
    boosted_baccarat::app::App as SharedApp,
    golden_wealth_baccarat::app::App,
    presentation::{money, panel, BG, FELT_LIGHT, GOLD, MUTED, PANEL, WHITE},
    rendering::CardTurnGeometry,
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph},
    Frame,
};
use std::{collections::BTreeMap, time::Duration};
use tachyonfx::{fx, Effect, Interpolation};

// Public red suits stay legible on both selected gold and matched white paper.
const RED_INK: Color = Color::Rgb(118, 24, 36);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PublicSlot {
    card: Card,
    multiplier: u16,
    matched_sides: u8,
}

/// Consume only public changes, retaining consumption when cosmetics are cancelled.
#[derive(Default)]
pub(super) struct RackState {
    round: Option<u64>,
    area: Rect,
    presented: BTreeMap<usize, PublicSlot>,
    cues: BTreeMap<usize, Effect>,
}
impl RackState {
    pub fn cancel_effects(&mut self) {
        self.cues.clear();
    }
    fn observe(&mut self, app: &SharedApp, area: Rect) {
        let round = app.table.rounds + u64::from(app.busy());
        if self.round != Some(round) {
            self.round = Some(round);
            self.presented.clear();
            self.cues.clear();
        }
        if self.area != area {
            self.area = area;
            self.cues.clear();
        }
        for (index, selected) in app.public_lightning().iter().enumerate() {
            let slot = PublicSlot {
                card: selected.card,
                multiplier: selected.multiplier,
                matched_sides: matched_sides(app, selected.card),
            };
            if self.presented.get(&index) != Some(&slot) {
                self.presented.insert(index, slot);
                if !app.reduced_motion {
                    self.cues.insert(
                        index,
                        fx::fade_from(
                            if slot.card.suit == 1 || slot.card.suit == 2 {
                                RED_INK
                            } else {
                                BG
                            },
                            if slot.matched_sides == 0 { WHITE } else { GOLD },
                            (350, Interpolation::SineOut),
                        ),
                    );
                }
            }
        }
        if app.reduced_motion {
            self.cues.clear();
        }
    }
}

fn matched_sides(app: &SharedApp, card: Card) -> u8 {
    let mut sides = 0;
    for side in 0..2 {
        if (0..3).any(|index| app.public_card(side, index) == Some(card)) {
            sides |= 1 << side;
        }
    }
    sides
}

fn match_label(sides: u8, result: Option<Winner>) -> &'static str {
    match (sides, result) {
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

/// The selected chip's denomination (a number, like the felt's chips) and its fee amount.
fn fee_hint(app: &SharedApp) -> String {
    let chip = app.rules().chips[app.chip];
    let denomination = crate::presentation::figure(chip);
    let denomination = denomination.strip_suffix(".00").unwrap_or(&denomination);
    format!("chip {denomination} +{} fee", money(app.rules().fee(chip)))
}

fn slot_geometry(area: Rect) -> Option<(CardTurnGeometry, Option<Rect>)> {
    if area.is_empty() {
        return None;
    }
    if area.height >= 5 && area.width >= 18 {
        // Five discrete portrait objects; transparent metadata never joins their paper.
        let x = area.x + (area.width - 17) / 2;
        let card = CardTurnGeometry::fit(Rect::new(x, area.y, 7, 5), 7)?;
        return Some((card, Some(Rect::new(x + 8, area.y, 9, 5))));
    }
    // Short/narrow scenes keep complete public copy, separated by felt gutters.
    let width = area.width.saturating_sub(2).clamp(1, 9);
    let height = area.height.min(2);
    let slot = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    Some((CardTurnGeometry::fit(slot, 9)?, None))
}

fn portrait(frame: &mut Frame, area: Rect, slot: Option<PublicSlot>, ink: Color, paper: Color) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ink));
    let body = slot.map_or_else(
        || "▧ ▧ ▧\n ▧ ▧ \n▧ ▧ ▧".into(),
        |s| {
            let face = s.card.label();
            let suit = face.chars().last().unwrap_or(' ');
            format!("{face:<5}\n{suit:^5}\n{face:>5}")
        },
    );
    frame.render_widget(
        Paragraph::new(body).block(block).style(
            Style::default()
                .fg(ink)
                .bg(paper)
                .add_modifier(Modifier::BOLD),
        ),
        area,
    );
}

fn paint_slot(
    frame: &mut Frame,
    area: Rect,
    slot: Option<PublicSlot>,
    result: Option<Winner>,
) -> Option<Rect> {
    let (geometry, metadata) = slot_geometry(area)?;
    let ink = slot.map_or(MUTED, |s| {
        if matches!(s.card.suit, 1 | 2) {
            RED_INK
        } else {
            BG
        }
    });
    let paper = slot.map_or(
        FELT_LIGHT,
        |s| {
            if s.matched_sides == 0 {
                GOLD
            } else {
                WHITE
            }
        },
    );
    let label = slot.map_or("SEALED", |s| match_label(s.matched_sides, result));
    if let Some(metadata) = metadata {
        portrait(frame, geometry.full, slot, ink, paper);
        let multiplier = slot.map_or_else(|| "×—".into(), |s| format!("×{}", s.multiplier));
        for (offset, copy) in [(1, multiplier), (3, label.into())] {
            frame.render_widget(
                Paragraph::new(copy).style(Style::default().fg(if slot.is_some() {
                    GOLD
                } else {
                    MUTED
                })),
                Rect::new(metadata.x, metadata.y + offset, metadata.width, 1),
            );
        }
    } else {
        let value = slot.map_or_else(
            || "—".into(),
            |s| format!("{} ×{}", s.card.label(), s.multiplier),
        );
        frame.render_widget(
            Paragraph::new(format!("{value}\n{label}"))
                .centered()
                .style(
                    Style::default()
                        .fg(ink)
                        .bg(paper)
                        .add_modifier(Modifier::BOLD),
                ),
            geometry.full,
        );
    }
    Some(geometry.full)
}

/// Paint five stable slots from public identities and public hand cards only.
pub(super) fn render_selection(
    frame: &mut Frame,
    app: &mut SharedApp,
    area: Rect,
    elapsed: Duration,
    state: &mut RackState,
) {
    state.observe(app, area);
    let selection = app.public_lightning();
    let progress = if app.busy() {
        format!(" · {}/5", selection.len())
    } else {
        String::new()
    };
    let footer = app
        .public_multiplier(crate::boosted_baccarat::rules::Bet::Tie)
        .map_or_else(
            || "Matched cards boost winners only".into(),
            |multiple| format!("Matched cards boost winners only · Tie {}:1", multiple * 5),
        );
    let title = format!("GOLDEN CARDS{progress} · {}", fee_hint(app));
    let block = panel(&title)
        .border_style(Style::default().fg(GOLD))
        .title_bottom(Line::from(footer));
    let inner = block.inner(area);
    frame.render_widget(block.style(Style::default().bg(PANEL)), area);
    let columns = Layout::horizontal([Constraint::Ratio(1, 5); 5]).split(inner);
    let mut cue_areas = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        if let Some(object) = paint_slot(
            frame,
            *column,
            state.presented.get(&index).copied(),
            app.public_result(),
        ) {
            cue_areas.push((index, object));
        }
    }
    crate::presentation::process_wager_cues(
        &mut state.cues,
        frame,
        elapsed,
        &cue_areas,
        app.reduced_motion,
    );
}

pub fn render(frame: &mut Frame, app: &mut App) {
    app.render_frame(frame, Duration::ZERO);
}
