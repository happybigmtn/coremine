//! Spatial composition of already-public lightning; no round or money authority.
use super::{app::App, rules::Bet, ui};
use crate::{
    presentation::{text, FELT, FELT_LIGHT, GOLD, RED, WHITE},
    rendering::{compose, AnchorPath, Composition, Sprite},
};
use ratatui::{
    buffer::Buffer,
    layout::{Offset, Rect},
    style::{Color, Style, Stylize},
    text::Line,
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame,
};

pub(super) fn target_background(app: &App, number: u8, selected: bool) -> Color {
    if app.busy() && app.visible_lightning().iter().any(|l| l.number == number) {
        if app.public_chains().iter().any(|(_, to)| *to == number)
            || app.public_doubles().iter().any(|(n, _, _)| *n == number)
        {
            return Color::Rgb(78, 24, 34);
        }
        return Color::Rgb(65, 52, 21);
    }
    if selected {
        FELT_LIGHT
    } else {
        FELT
    }
}

pub(super) fn detail(app: &App) -> Option<Line<'static>> {
    if !app.busy() {
        return None;
    }
    match app.status() {
        "DOUBLE STRIKE" if !app.public_doubles().is_empty() => {
            let (n, first, second) = *app.public_doubles().last()?;
            Some(
                Line::from(format!(
                    "DOUBLE {n}: {first} + {second} = {}×",
                    first + second
                ))
                .fg(RED),
            )
        }
        "CHAIN LIGHTNING" if !app.public_chains().is_empty() => {
            let chains = app
                .public_chains()
                .iter()
                .map(|(from, to)| format!("{from} → {to}"))
                .collect::<Vec<_>>()
                .join("  ");
            Some(Line::from(format!("CHAIN {chains}")).fg(RED))
        }
        "YELLOW LIGHTNING" | "CHAIN LIGHTNING" | "DOUBLE STRIKE" => {
            let lights = app
                .visible_lightning()
                .iter()
                .map(|l| format!("{}:{}×", l.number, l.multiplier))
                .collect::<Vec<_>>()
                .join("  ");
            Some(Line::from(format!("STRIKES {lights}")).fg(GOLD))
        }
        _ => None,
    }
}

pub(super) fn rack(frame: &mut Frame, app: &App, area: Rect) {
    let lights = app.visible_lightning();
    if lights.is_empty() {
        frame.render_widget(text("Lightning not revealed", GOLD), area);
        return;
    }
    let width = (area.width / lights.len() as u16).min(18);
    let minimum = lights
        .iter()
        .map(|l| format!("{}:{}×", l.number, l.multiplier).chars().count() as u16 + 2)
        .max()
        .unwrap_or(0);
    if width < minimum {
        let quotes = lights
            .iter()
            .map(|l| format!("{}:{}×", l.number, l.multiplier))
            .collect::<Vec<_>>()
            .join("  ");
        frame.render_widget(text(quotes, GOLD).wrap(Wrap { trim: true }), area);
        return;
    }
    let start = area.x + (area.width - width * lights.len() as u16) / 2;
    for (index, light) in lights.iter().enumerate() {
        let chain = app
            .public_chains()
            .iter()
            .any(|(_, to)| *to == light.number);
        let double = app
            .public_doubles()
            .iter()
            .any(|(n, _, _)| *n == light.number);
        let color = if chain || double { RED } else { GOLD };
        let title = if app.busy() { "STRIKE" } else { "LAST" };
        let mut block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(color))
            .title(title);
        if let Some((_, first, second)) = app
            .public_doubles()
            .iter()
            .find(|(number, _, _)| *number == light.number)
        {
            block = block.title_bottom(format!("{first}+{second}"));
        }
        frame.render_widget(
            Paragraph::new(format!("{}:{}×", light.number, light.multiplier))
                .alignment(ratatui::layout::Alignment::Center)
                .style(Style::default().fg(WHITE).bold())
                .block(block),
            Rect::new(start + index as u16 * width, area.y, width, area.height),
        );
    }
}

/// Persistent links occupy decorative felt/seams, beneath protected public copy.
/// Paths are reprojected on every fresh draw; no completion or credit follows them.
pub(super) fn links(frame: &mut Frame, app: &App, area: Rect) {
    if app.reduced_motion
        || !app.busy()
        || !matches!(app.status(), "CHAIN LIGHTNING" | "DOUBLE STRIKE")
    {
        return;
    }
    let clip = Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    );
    let mut raster = Buffer::empty(clip);
    for (from, to) in app.public_chains() {
        let Some(from) = number_anchor(app, from) else {
            continue;
        };
        let Some(to) = number_anchor(app, to) else {
            continue;
        };
        let path = AnchorPath {
            from,
            to,
            bend: Offset::default(),
        };
        let steps = from.x.abs_diff(to.x).max(from.y.abs_diff(to.y)).max(1) * 2;
        for step in 0..=steps {
            if let Some((x, y)) = path.project(f32::from(step) / f32::from(steps)) {
                let point = (x.round() as u16, y.round() as u16);
                if clip.contains(point.into()) {
                    raster[point]
                        .set_symbol(if from.y == to.y { "─" } else { "·" })
                        .set_fg(RED)
                        .set_bg(frame.buffer_mut()[point].bg);
                }
            }
        }
    }
    let protected = protected_copy(app);
    let mut sprites = [Sprite {
        public_buffer: &raster,
        origin: (i32::from(clip.x), i32::from(clip.y)),
        clip,
        layer: 0,
        id: 0,
    }];
    // One key is unique by construction; compositor errors cannot affect state.
    let _ = compose(
        frame.buffer_mut(),
        &mut sprites,
        Composition {
            clip,
            protected: &protected,
        },
    );
}

fn number_anchor(app: &App, number: u8) -> Option<Rect> {
    let (rect, _) = app
        .hits
        .iter()
        .find(|(_, bet)| *bet == Bet::Straight(number))?;
    let y = rect.y
        + if number == 0 {
            if roomy_board(app) {
                4
            } else {
                2
            }
        } else {
            0
        };
    Some(Rect::new(rect.x + rect.width / 2, y, 1, 1))
}

fn protected_copy(app: &App) -> Vec<Rect> {
    let mut protected = Vec::new();
    let roomy = roomy_board(app);
    for (rect, bet) in &app.hits {
        let Bet::Straight(number) = *bet else {
            if rect.width > 1 || ui::target_badge(app, *bet).is_some() || app.selected == *bet {
                protected.push(*rect);
            }
            continue;
        };
        let y = rect.y
            + if number == 0 {
                if roomy {
                    4
                } else {
                    2
                }
            } else {
                0
            };
        let badge = ui::target_badge(app, *bet);
        let label_width = 2 + u16::from(!roomy && badge.is_some());
        protect_center(&mut protected, *rect, y, label_width);
        if roomy {
            if let Some((marker, amount, _)) = badge {
                let copy = format!("{marker}{}", ui::compact_stake(amount));
                let width = copy.chars().count() as u16;
                protect_center(
                    &mut protected,
                    *rect,
                    y + 1,
                    if width <= rect.width { width } else { 1 },
                );
            }
            if let Some(light) = app.visible_lightning().iter().find(|l| l.number == number) {
                protect_center(
                    &mut protected,
                    *rect,
                    y + 2,
                    format!("{}×", light.multiplier).chars().count() as u16,
                );
            }
        }
    }
    protected
}

fn roomy_board(app: &App) -> bool {
    app.hits
        .iter()
        .any(|(rect, bet)| *bet == Bet::Straight(1) && rect.height > 1)
}

fn protect_center(regions: &mut Vec<Rect>, rect: Rect, y: u16, width: u16) {
    let width = width.min(rect.width);
    regions.push(Rect::new(rect.x + (rect.width - width) / 2, y, width, 1));
}
