use ratatui::layout::Rect;

/// Geometry preference only; the caller chooses copy, colors, borders and disclosure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardDetail {
    Portrait,
    Compact,
}

/// One centred footprint for a card back, edge and face within its semantic slot.
/// No rank, suit, multiplier, clock or turn phase is accepted by this helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardTurnGeometry {
    pub full: Rect,
    pub detail: CardDetail,
}

impl CardTurnGeometry {
    /// Fits an original card object without expanding a portrait across its entire column.
    ///
    /// Args: `slot` is the caller's current layout region. `minimum_face_width` includes
    /// any border and the widest required public copy row, measured in terminal cells.
    /// Returns: None for an empty slot. Short/narrow slots use the entire width for compact
    /// copy; the caller keeps full public identity/multiplier text outside the turning sliver.
    /// Portrait width is height + 2 cells, widened as needed for the supplied public copy.
    pub fn fit(slot: Rect, minimum_face_width: u16) -> Option<Self> {
        if slot.is_empty() {
            return None;
        }
        let minimum = minimum_face_width.max(1);
        let portrait = slot.height >= 5 && slot.width >= minimum.max(6);
        let width = if portrait {
            slot.height.saturating_add(2).max(minimum).min(slot.width)
        } else {
            slot.width
        };
        Some(Self {
            full: Rect::new(
                slot.x + (slot.width - width) / 2,
                slot.y,
                width,
                slot.height,
            ),
            detail: if portrait {
                CardDetail::Portrait
            } else {
                CardDetail::Compact
            },
        })
    }

    /// Returns the centred horizontal aperture, intersected with the actual drawing clip.
    ///
    /// Args: `expansion` is caller-selected geometry in 0..1, not elapsed turn progress.
    /// Zero produces a one-cell edge; one produces the full footprint. Invalid values or
    /// a fully clipped object return None. The caller must choose Back/Edge/Face separately;
    /// asking for this rectangle never authorizes drawing a concealed face.
    pub fn aperture(self, expansion: f32, clip: Rect) -> Option<Rect> {
        if self.full.is_empty() || !expansion.is_finite() {
            return None;
        }
        let width = (f64::from(self.full.width) * f64::from(expansion.clamp(0.0, 1.0)))
            .round()
            .max(1.0) as u16;
        let rect = Rect::new(
            self.full.x + (self.full.width - width) / 2,
            self.full.y,
            width,
            self.full.height,
        )
        .intersection(clip);
        if rect.is_empty() {
            return None;
        }
        Some(rect)
    }
}
