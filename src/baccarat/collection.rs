//! Five-card discard travel borrows only cards whose faces are already public.
use super::rules::Card;
use crate::{
    presentation::{card_tile, RED, WHITE},
    rendering::AnchorPath,
};
use ratatui::{
    layout::{Offset, Rect},
    Frame,
};

/// Reproject the same cue age after resize; all faces converge on a discard
/// footprint inside the card stage. Camera, stacking and perspective are adapted.
pub(super) fn render(frame: &mut Frame, cards: &[(Card, Rect)], stage: Rect, progress: f32) {
    for (card, from) in cards {
        let discard = Rect::new(stage.x + 2, from.y, from.width, from.height);
        let path = AnchorPath {
            from: *from,
            to: discard,
            bend: Offset { x: 0, y: 0 },
        };
        let Some((x, y)) = path.project(progress) else {
            continue;
        };
        let rect = Rect::new(
            (x - f64::from(from.width - 1) / 2.0).round() as u16,
            (y - f64::from(from.height - 1) / 2.0).round() as u16,
            from.width,
            from.height,
        )
        .intersection(stage);
        if rect.width != from.width || rect.height != from.height {
            continue;
        }
        card_tile(
            frame,
            rect,
            Some(&card.label()),
            if matches!(card.suit, 1 | 2) {
                RED
            } else {
                WHITE
            },
            false,
        );
    }
}
