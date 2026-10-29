//! Source-ordered wheel geometry; elapsed motion and representative stops are terminal adaptations.
use crate::dream_catcher::rules::{Bet, Sector};
use crate::presentation::{text, BG, GOLD, WHITE};
use crate::rendering::{
    compose, AnnularSectors, Composition, CurveColors, FilledEllipse, HalfCellSurface, Sprite,
};
use ratatui::{layout::Rect, style::Color, style::Stylize, Frame};
use std::f64::consts::TAU;

/// Literal source-ID order from retained branding bytes 83384..84301 (IDs 1..54).
pub const SECTORS: [Sector; 54] = [
    Sector::Multiplier(2),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Five),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Ten),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Five),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Twenty),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Ten),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Five),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Five),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Multiplier(7),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Ten),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Twenty),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::Five),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Five),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::Ten),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Two),
    Sector::Number(Bet::Forty),
    Sector::Number(Bet::One),
    Sector::Number(Bet::Five),
    Sector::Number(Bet::One),
];
const STEP: f64 = TAU / 54.0;
const START: f64 = -STEP / 2.0;
const END: f64 = START + TAU * 2.0;

/// Returns the category beneath the fixed top pointer at a given rotation.
///
/// Args: `rotation` is a finite clockwise angle in radians.
/// Returns: The corresponding source-ordered category, without accessing game state.
pub fn pointer_sector(rotation: f64) -> Sector {
    let index = ((-rotation).rem_euclid(TAU) / STEP).floor() as usize;
    SECTORS[index.min(53)]
}

/// Derives a pose solely from elapsed time and an already disclosed current category.
///
/// Args: `elapsed` is the current spin clock, or None at rest; `public` must be None
/// before the current spin's 2300 ms gate. `immediate` suppresses the landing transition.
/// Returns: Clockwise radians; the 200 ms public-only representative landing ends before credit.
/// Source physical stop ID, initial orientation and this easing are not reproduced.
pub fn rotation(elapsed: Option<u128>, public: Option<Sector>, immediate: bool) -> f64 {
    let Some(elapsed) = elapsed else {
        return public.map_or(START, landing);
    };
    if elapsed < 2300 {
        let t = (elapsed.saturating_sub(600) as f64 / 1700.0).clamp(0.0, 1.0);
        return START + (END - START) * (1.0 - (1.0 - t).powi(3));
    }
    let Some(public) = public else { return END };
    let t = if immediate {
        1.0
    } else {
        (elapsed.saturating_sub(2300) as f64 / 200.0).clamp(0.0, 1.0)
    };
    END + (landing(public) - END) * (t * t * (3.0 - 2.0 * t))
}

fn landing(public: Sector) -> f64 {
    let mut nearest = END;
    let mut distance = f64::INFINITY;
    for (index, sector) in SECTORS.iter().enumerate() {
        if *sector != public {
            continue;
        }
        let target = -(index as f64 + 0.5) * STEP;
        let delta = (target - END + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
        if delta.abs() < distance {
            nearest = END + delta;
            distance = delta.abs();
        }
    }
    nearest
}

fn color(sector: Sector) -> Color {
    match sector {
        Sector::Number(bet) => number_color(bet),
        Sector::Multiplier(multiplier) => {
            if multiplier == 2 {
                Color::Rgb(110, 110, 110)
            } else {
                Color::Rgb(187, 128, 29)
            }
        }
    }
}

fn number_color(bet: Bet) -> Color {
    match bet {
        Bet::One => Color::Rgb(255, 209, 78),
        Bet::Two => Color::Rgb(0, 101, 255),
        Bet::Five => Color::Rgb(187, 83, 255),
        Bet::Ten => Color::Rgb(0, 170, 37),
        Bet::Twenty => Color::Rgb(255, 118, 0),
        Bet::Forty => Color::Rgb(255, 24, 56),
    }
}

/// Paints an annulus and sparse moving labels into a reserved stage, returning its small hub.
///
/// Args: `disc` clips all wheel paint; `angle` rotates the entire ordered palette;
/// `label` and `accent` are already public hub copy/material.
/// Returns: The protected hub footprint. No game state or clocks are mutated.
pub fn render(f: &mut Frame, disc: Rect, angle: f64, label: &str, accent: Color) -> Rect {
    let center = (f64::from(disc.width) / 2.0, f64::from(disc.height));
    let radii = (center.0 - 0.5, center.1 - 0.5);
    let mut surface = HalfCellSurface::new((disc.width, disc.height));
    surface.ellipse(FilledEllipse {
        center,
        radii,
        colors: CurveColors {
            light: Color::Rgb(255, 229, 156),
            body: GOLD,
            depth: Color::Rgb(107, 65, 22),
        },
    });
    surface.annular_sectors(
        AnnularSectors {
            center,
            radii: (radii.0 * 0.91, radii.1 * 0.91),
            inner_ratio: 0.30,
            rotation: angle,
        },
        &SECTORS.map(color),
    );
    surface.ellipse(FilledEllipse {
        center,
        radii: (radii.0 * 0.275, radii.1 * 0.275),
        colors: CurveColors {
            light: BG,
            body: BG,
            depth: BG,
        },
    });
    let origin = (i32::from(disc.x), i32::from(disc.y));
    let pixels = surface.resolve(f.buffer_mut(), origin);
    compose(
        f.buffer_mut(),
        &mut [Sprite {
            public_buffer: &pixels,
            origin,
            clip: disc,
            layer: 0,
            id: 0,
        }],
        Composition {
            clip: disc,
            protected: &[],
        },
    )
    .expect("one wheel layer is unique");
    let hub = Rect::new(disc.x + disc.width / 2 - 2, disc.y + disc.height / 2, 5, 1);
    labels(f, disc, angle, hub);
    f.render_widget(text(format!("{label:^5}"), accent).bold().bg(BG), hub);
    hub
}

fn labels(f: &mut Frame, disc: Rect, angle: f64, hub: Rect) {
    let mut occupied = vec![hub];
    // Rare sectors retain readable identity first; crowded numeric labels are decimated.
    for index in [0, 27, 50].into_iter().chain((0..54).step_by(2)) {
        let label = SECTORS[index].label();
        let theta = (index as f64 + 0.5) * STEP + angle;
        let x = f64::from(disc.x)
            + f64::from(disc.width) / 2.0
            + theta.sin() * f64::from(disc.width) * 0.36;
        let y = f64::from(disc.y) + f64::from(disc.height) / 2.0
            - theta.cos() * f64::from(disc.height) * 0.36;
        let width = label.len() as u16;
        let rect = Rect::new(
            (x.round() as u16).saturating_sub(width / 2),
            y.floor() as u16,
            width,
            1,
        );
        let padded = Rect::new(rect.x.saturating_sub(1), rect.y, width + 2, 1);
        if disc.intersection(padded) != padded
            || occupied
                .iter()
                .any(|other| other.intersection(padded).area() > 0)
        {
            continue;
        }
        occupied.push(padded);
        let ink = if SECTORS[index] == Sector::Number(Bet::Two) {
            WHITE
        } else {
            Color::Black
        };
        f.render_widget(text(label, ink).bold().bg(color(SECTORS[index])), rect);
    }
}
