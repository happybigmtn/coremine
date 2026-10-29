//! Shared presentation only. Display cents are supplied by each offline game;
//! wager limits, commissions, rounding and settlement stay with that game.
use ratatui::{
    layout::Rect,
    style::{Color, Style, Stylize},
    text::Line,
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
pub const BG: Color = Color::Rgb(12, 18, 20);
pub const FELT: Color = Color::Rgb(16, 55, 49);
pub const FELT_LIGHT: Color = Color::Rgb(24, 76, 65);
pub const GOLD: Color = Color::Rgb(218, 184, 113);
pub const WHITE: Color = Color::Rgb(235, 230, 214);
pub const MUTED: Color = Color::Rgb(125, 151, 143);
pub const RED: Color = Color::Rgb(220, 105, 92);
pub const GREEN: Color = Color::Rgb(116, 216, 168);
pub const LINE: Color = Color::Rgb(67, 101, 88);
pub const PANEL: Color = Color::Rgb(20, 29, 30);
pub const CHIP_CENTS: [i64; 7] = [50, 100, 200, 500, 2500, 10000, 50000];
pub const GLOBAL_CONTROLS: &str = "F1 games · F3 themes · q quit";
pub const GLOBAL_CONTROLS_WIDTH: u16 = 29;

/// Fit host hints into unused cells without overwriting a game's live controls.
/// Older game presenters do not all reserve the same footer rectangle yet.
pub fn render_global_controls(frame: &mut Frame) {
    let area = frame.area();
    if area.width < 32 || area.height == 0 {
        return;
    }
    let y = area.bottom() - 1;
    let spare = (area.x..area.right())
        .rev()
        .take_while(|&x| frame.buffer_mut()[(x, y)].symbol().trim().is_empty())
        .count() as u16;
    let choices = [GLOBAL_CONTROLS, "F1 games · F3", "F1 games", "F1"];
    let Some(copy) = choices.into_iter().find(|copy| {
        let width = copy.chars().count() as u16;
        width <= spare && (spare == area.width || width < spare)
    }) else {
        return;
    };
    let width = copy.chars().count() as u16;
    frame.render_widget(
        text(copy, MUTED).style(Style::default().bg(BG)),
        Rect::new(area.right() - width, y, width, 1),
    );
}

/// Resolve accepted wager cues against this frame's target geometry. Cues are
/// keyed by wager identity, so changing selection or layout cannot move them.
pub fn process_wager_cues<K: Ord>(
    cues: &mut std::collections::BTreeMap<K, tachyonfx::Effect>,
    frame: &mut Frame,
    elapsed: std::time::Duration,
    areas: &[(K, Rect)],
    reduced_motion: bool,
) {
    if reduced_motion {
        cues.clear();
    } else {
        cues.retain(|target, effect| {
            if let Some((_, rect)) = areas.iter().find(|(key, _)| key == target) {
                effect.process(elapsed.into(), frame.buffer_mut(), *rect);
                effect.running()
            } else {
                false
            }
        });
    }
}

/// The host owns the bottom-right controls. Game hints must leave that region
/// clear, even when their normal content has fewer rows than the footer.
pub fn render_local_controls(frame: &mut Frame, area: Rect, lines: &[&str]) {
    for (offset, line) in lines.iter().take(usize::from(area.height)).enumerate() {
        let y = area.y + offset as u16;
        let width = if y + 1 == frame.area().bottom() {
            area.width.saturating_sub(GLOBAL_CONTROLS_WIDTH)
        } else {
            area.width
        };
        frame.render_widget(text(*line, MUTED), Rect::new(area.x, y, width, 1));
    }
}

/// Compact cards keep a stable, separate effect area for each face. Anonymous
/// slots never use a concealed card's color, and ten-valued labels fit as well.
pub fn card_labels(
    frame: &mut Frame,
    area: Rect,
    cards: impl IntoIterator<Item = (Option<String>, Color)>,
) -> Vec<Rect> {
    let mut regions = Vec::new();
    let (mut x, mut y) = (area.x, area.y);
    for (face, color) in cards {
        if x.saturating_add(3) > area.right() {
            x = area.x;
            y = y.saturating_add(1);
        }
        if area.width < 3 || y >= area.bottom() {
            break;
        }
        let region = Rect::new(x, y, 3, 1);
        frame.render_widget(
            text(
                face.as_deref().unwrap_or("▧"),
                if face.is_some() { color } else { MUTED },
            ),
            region,
        );
        regions.push(region);
        x = x.saturating_add(4);
    }
    regions
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Casino,
    ModRetro,
    Midnight,
}
impl Theme {
    pub const ALL: [Self; 3] = [Self::Casino, Self::ModRetro, Self::Midnight];
    pub fn id(self) -> &'static str {
        match self {
            Self::Casino => "casino",
            Self::ModRetro => "retro",
            Self::Midnight => "midnight",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Casino => "Casino · green / gold",
            Self::ModRetro => "Mod Retro · violet / cyan",
            Self::Midnight => "Midnight · ink / electric blue",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "casino" => Some(Self::Casino),
            "retro" => Some(Self::ModRetro),
            "midnight" => Some(Self::Midnight),
            _ => None,
        }
    }
    /// Remap the shared semantic palette, including colors interpolated by FX.
    pub fn apply(self, frame: &mut Frame) {
        if self == Self::Casino {
            return;
        }
        let colors = match self {
            Self::ModRetro => [
                Color::Rgb(17, 12, 30),
                Color::Rgb(36, 23, 61),
                Color::Rgb(58, 34, 88),
                Color::Rgb(106, 236, 239),
                Color::Rgb(243, 235, 255),
                Color::Rgb(145, 131, 174),
                Color::Rgb(255, 127, 150),
                Color::Rgb(130, 235, 180),
                Color::Rgb(85, 61, 117),
                Color::Rgb(26, 18, 42),
            ],
            Self::Midnight => [
                Color::Rgb(9, 15, 28),
                Color::Rgb(17, 35, 59),
                Color::Rgb(28, 53, 83),
                Color::Rgb(116, 178, 255),
                Color::Rgb(229, 239, 255),
                Color::Rgb(125, 146, 176),
                Color::Rgb(255, 137, 147),
                Color::Rgb(115, 220, 186),
                Color::Rgb(50, 74, 107),
                Color::Rgb(14, 24, 42),
            ],
            Self::Casino => unreachable!(),
        };
        for cell in &mut frame.buffer_mut().content {
            cell.fg = remap(cell.fg, &colors);
            cell.bg = remap(cell.bg, &colors);
        }
    }
}
fn remap(color: Color, targets: &[Color; 10]) -> Color {
    let sources = [
        BG, FELT, FELT_LIGHT, GOLD, WHITE, MUTED, RED, GREEN, LINE, PANEL,
    ];
    if let Some(i) = sources.iter().position(|c| *c == color) {
        return targets[i];
    }
    // A fade travels along a palette pair. Reconstruct that interpolation so
    // its intermediate frames use the chosen theme too. Other art stays intact.
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    let value = [r as f32, g as f32, b as f32];
    let mut best = (f32::MAX, color);
    for (i, a) in sources.iter().enumerate() {
        let Color::Rgb(ar, ag, ab) = a else {
            continue;
        };
        let a = [*ar as f32, *ag as f32, *ab as f32];
        for j in i + 1..sources.len() {
            let Color::Rgb(br, bg, bb) = sources[j] else {
                continue;
            };
            let d = [br as f32 - a[0], bg as f32 - a[1], bb as f32 - a[2]];
            let scale = d.iter().map(|x| x * x).sum::<f32>();
            let t = ((0..3).map(|k| (value[k] - a[k]) * d[k]).sum::<f32>() / scale).clamp(0.0, 1.0);
            let error = (0..3)
                .map(|k| (value[k] - a[k] - d[k] * t).powi(2))
                .sum::<f32>();
            if error < best.0 {
                let (Color::Rgb(x, y, z), Color::Rgb(u, v, w)) = (targets[i], targets[j]) else {
                    continue;
                };
                let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
                best = (error, Color::Rgb(mix(x, u), mix(y, v), mix(z, w)));
            }
        }
    }
    if best.0 <= 6.0 {
        best.1
    } else {
        color
    }
}

pub fn text(value: impl Into<String>, color: Color) -> Paragraph<'static> {
    Paragraph::new(value.into()).style(Style::default().fg(color))
}
pub fn panel(title: &str) -> Block<'_> {
    Block::default()
        .title(Line::from(format!(" {title} ")).fg(GOLD))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(LINE))
        .style(Style::default().bg(PANEL))
}
/// An amount in hundredths of a COREMINE: sign first, the figure, then the local currency's
/// symbol (`-6.00 CMLOC`; CLIENT §2.2 "Money").
pub fn money(cents: i64) -> String {
    format!(
        "{} {}",
        figure(cents),
        crate::economy::units::LOCAL_CURRENCY_SYMBOL
    )
}

/// Restates a rules text that still writes amounts in the retired dollar form (`$0.10`,
/// `$0.50–500`, `$500k`, "whole-dollar") in COREMINE form (`0.10 CMLOC`). The rules sources
/// are fingerprinted by stored draw plans and continuations, so their bytes stay unchanged and
/// the client restates their texts where it shows them.
pub fn restate_amounts(text: &str) -> String {
    let symbol = crate::economy::units::LOCAL_CURRENCY_SYMBOL;
    let figure = |rest: &str| {
        rest.char_indices()
            .find(|(_, c)| !(c.is_ascii_digit() || *c == '.' || *c == ','))
            .map_or(rest.len(), |(at, _)| at)
    };
    let mut out = String::with_capacity(text.len() + 8);
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let mut end = figure(after);
        if end == 0 {
            out.push('$');
            rest = after;
            continue;
        }
        if after[end..].starts_with('k') {
            end += 1;
        }
        if let Some(upper) = after[end..].strip_prefix('–') {
            let more = figure(upper);
            if more > 0 {
                end += '–'.len_utf8() + more;
            }
        }
        out.push_str(&after[..end]);
        out.push(' ');
        out.push_str(symbol);
        rest = &after[end..];
    }
    out.push_str(rest);
    out.replace("whole-dollar", "whole-COREMINE")
}

/// The first choice that fits `width` cells, else the last (the shortest): a line that cannot
/// fit drops whole parts instead of clipping a figure or its symbol (CLIENT §2.2 "Money").
pub fn first_fitting(choices: &[String], width: u16) -> String {
    choices
        .iter()
        .find(|text| Line::from(text.as_str()).width() <= usize::from(width))
        .or(choices.last())
        .cloned()
        .unwrap_or_default()
}

/// The bare figure of an amount in hundredths (`-6.00`): felt chip denominations and on-board
/// chip badges are numbers without the currency symbol.
pub fn figure(cents: i64) -> String {
    let amount = cents.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if cents < 0 { "-" } else { "" },
        amount / 100,
        amount % 100
    )
}

/// Original terminal card art. The game supplies only already-public faces.
pub fn card_tile(frame: &mut Frame, area: Rect, face: Option<&str>, color: Color, emphasis: bool) {
    let edge = if emphasis { GOLD } else { color };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(edge))
        .style(Style::default().bg(if face.is_some() { PANEL } else { FELT_LIGHT }));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let body = match face {
        Some(label) if inner.height >= 3 => format!(
            "{label:<width$}\n{symbol:^width$}\n{label:>width$}",
            symbol = label.chars().last().unwrap_or(' '),
            width = inner.width as usize
        ),
        Some(label) => format!("{label:^width$}", width = inner.width as usize),
        None if inner.height >= 3 => "▧ ▧ ▧\n ▧ ▧ \n▧ ▧ ▧".into(),
        None => "▧ ▧ ▧".into(),
    };
    frame.render_widget(text(body, color), inner);
}
