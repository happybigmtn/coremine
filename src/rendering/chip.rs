use crate::rendering::{Composition, Sprite};
use ratatui::{buffer::Buffer, layout::Rect, style::Style, text::Line};

/// Caller-selected colors: face fill, contrasting rim, stacked edge and exact public copy.
#[derive(Clone, Copy, Debug)]
pub struct ChipStyles {
    pub face: Style,
    pub rim: Style,
    pub depth: Style,
    pub label: Style,
}

/// Public text and available cells only. Stack edges are a silhouette choice, not a value.
pub struct ChipSpec<'a> {
    pub public_label: Option<&'a str>,
    pub space: (u16, u16),
    /// Zero to two extra edge rows; capped by the available height.
    pub stack_edges: u8,
    pub styles: ChipStyles,
}

/// Bounded original chip raster; absent label footprint means no partial label was painted.
#[derive(Clone, Debug)]
pub struct ChipRaster {
    buffer: Buffer,
    label_area: Option<Rect>,
}

impl ChipRaster {
    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn footprint(&self) -> Rect {
        self.buffer.area
    }

    pub fn label_area(&self) -> Option<Rect> {
        self.label_area
    }

    /// Creates a current-compose sprite only if its complete footprint is unobstructed.
    ///
    /// Args: `origin` is signed scene position, `target` is the fresh scene, and
    /// `composition` protects target names, receipts, amounts and public objects.
    /// Returns: None for clipping/occlusion/empty geometry; no partial amount is submitted.
    /// Caller assigns the returned sprite's stable id and layer before batching it.
    pub fn sprite(
        &self,
        origin: (i32, i32),
        target: &Buffer,
        composition: Composition<'_>,
    ) -> Option<Sprite<'_>> {
        let area = self.footprint();
        let clip = target.area.intersection(composition.clip);
        if area.is_empty()
            || origin.0 < i32::from(clip.x)
            || origin.1 < i32::from(clip.y)
            || i64::from(origin.0) + i64::from(area.width) > i64::from(clip.right())
            || i64::from(origin.1) + i64::from(area.height) > i64::from(clip.bottom())
        {
            return None;
        }
        let footprint = Rect::new(origin.0 as u16, origin.1 as u16, area.width, area.height);
        if composition
            .protected
            .iter()
            .any(|region| region.intersects(footprint))
            || touches_wide_text(target, footprint)
        {
            return None;
        }
        Some(Sprite {
            public_buffer: self.buffer(),
            origin,
            clip,
            layer: 1,
            id: 0,
        })
    }
}

/// Draws a shallow ellipse with contrasting rim and optional layered edge, or compact token.
///
/// Args: `spec` supplies already-public single-line text, space and caller-owned styles.
/// Returns: At most 32x5 cells. Text is never parsed, abbreviated or truncated. Labels over
/// 256 bytes, control text or labels exceeding available cells are omitted in full; inspect
/// `label_area` and retain the exact persistent public label elsewhere. No allocation follows
/// an unbounded input label or terminal size. Space of zero in either dimension is empty.
pub fn rasterize_chip(spec: ChipSpec<'_>) -> ChipRaster {
    let (width, height) = (spec.space.0.min(32), spec.space.1.min(5));
    if width == 0 || height == 0 {
        return ChipRaster {
            buffer: Buffer::empty(Rect::default()),
            label_area: None,
        };
    }
    let label = spec.public_label.filter(|label| {
        !label.is_empty() && label.len() <= 256 && !label.chars().any(char::is_control)
    });
    let measured = label
        .map(|label| (label, Line::from(label).width()))
        .filter(|(_, width)| *width > 0);
    let label = measured.map(|(label, _)| label);
    let label_width = measured.map(|(_, width)| width);
    let disk_fits =
        width >= 12 && height >= 3 && label_width.is_none_or(|size| size + 4 <= usize::from(width));
    if !disk_fits {
        return compact(label, label_width, width, spec.styles);
    }
    let disk_width = label_width.map_or(12, |size| (size + 4).clamp(12, 32) as u16);
    let edges = u16::from(spec.stack_edges.min(2)).min(height - 3);
    let mut buffer = Buffer::empty(Rect::new(0, 0, disk_width, 3 + edges));
    for x in 2..disk_width - 2 {
        buffer[(x, 0)].set_symbol("▄").set_style(spec.styles.rim);
    }
    for x in 1..disk_width - 1 {
        buffer[(x, 1)].set_symbol("█").set_style(spec.styles.face);
        buffer[(x, 2)].set_symbol("▀").set_style(spec.styles.rim);
    }
    buffer[(0, 1)].set_symbol("▌").set_style(spec.styles.rim);
    buffer[(disk_width - 1, 1)]
        .set_symbol("▐")
        .set_style(spec.styles.rim);
    for y in 3..3 + edges {
        buffer[(1, y)].set_symbol("╰").set_style(spec.styles.depth);
        buffer[(disk_width - 2, y)]
            .set_symbol("╯")
            .set_style(spec.styles.depth);
        for x in 2..disk_width - 2 {
            buffer[(x, y)]
                .set_symbol(if (x + y).is_multiple_of(3) {
                    "╪"
                } else {
                    "═"
                })
                .set_style(spec.styles.depth);
        }
    }
    let label_area = label.zip(label_width).map(|(label, size)| {
        let rect = Rect::new((disk_width - size as u16) / 2, 1, size as u16, 1);
        buffer.set_string(rect.x, rect.y, label, spec.styles.label);
        rect
    });
    ChipRaster { buffer, label_area }
}

fn compact(label: Option<&str>, size: Option<usize>, width: u16, styles: ChipStyles) -> ChipRaster {
    let label = label
        .zip(size)
        .filter(|(_, size)| *size > 0 && *size <= usize::from(width));
    let used = label.map_or(1, |(_, size)| {
        if size + 2 <= usize::from(width) {
            size as u16 + 2
        } else {
            size as u16
        }
    });
    let mut buffer = Buffer::empty(Rect::new(0, 0, used, 1));
    let label_area = if let Some((label, size)) = label {
        let x = used - size as u16;
        if x > 0 {
            buffer[(0, 0)].set_symbol("●").set_style(styles.rim);
        }
        buffer.set_string(x, 0, label, styles.label);
        Some(Rect::new(x, 0, size as u16, 1))
    } else {
        buffer[(0, 0)].set_symbol("●").set_style(styles.rim);
        None
    };
    ChipRaster { buffer, label_area }
}

fn touches_wide_text(target: &Buffer, footprint: Rect) -> bool {
    for y in footprint.y..footprint.bottom() {
        let start = footprint.x.saturating_sub(1).max(target.area.x);
        for x in start..footprint.right() {
            if Line::from(target[(x, y)].symbol()).width() > 1 {
                return true;
            }
        }
    }
    false
}
