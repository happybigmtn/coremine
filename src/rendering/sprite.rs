use ratatui::{buffer::Buffer, layout::Rect, text::Line};

/// A borrowed, already-public raster. No outcome, amount or game state enters this API.
#[derive(Clone, Copy, Debug)]
pub struct Sprite<'a> {
    pub public_buffer: &'a Buffer,
    /// Signed top-left position permits an object to enter from outside the clip.
    pub origin: (i32, i32),
    pub clip: Rect,
    /// Ascending (layer, id); ids must be unique within each layer.
    pub layer: i16,
    pub id: u64,
}

/// Compose after felt/seams and before modals; protect persistent text and money explicitly.
pub struct Composition<'a> {
    pub clip: Rect,
    pub protected: &'a [Rect],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DuplicateLayerKey {
    pub layer: i16,
    pub id: u64,
}

/// Blits sprites in deterministic order with whole-glyph clipping and unchanged styles.
///
/// Args: `target` is a freshly drawn scene; `sprites` contain only disclosed payloads.
/// `composition` supplies the scene clip and protected persistent label regions.
/// Returns: A duplicate key error before any cell is changed, otherwise success.
/// Blank cells are transparent. No previous-frame erasure or clock mutation occurs.
pub fn compose(
    target: &mut Buffer,
    sprites: &mut [Sprite<'_>],
    composition: Composition<'_>,
) -> Result<(), DuplicateLayerKey> {
    sprites.sort_unstable_by_key(|sprite| (sprite.layer, sprite.id));
    for pair in sprites.windows(2) {
        if (pair[0].layer, pair[0].id) == (pair[1].layer, pair[1].id) {
            return Err(DuplicateLayerKey {
                layer: pair[0].layer,
                id: pair[0].id,
            });
        }
    }
    for sprite in sprites {
        blit(target, sprite, &composition);
    }
    Ok(())
}

fn blit(target: &mut Buffer, sprite: &Sprite<'_>, composition: &Composition<'_>) {
    let clip = target
        .area
        .intersection(composition.clip)
        .intersection(sprite.clip);
    let source = sprite.public_buffer;
    for sy in source.area.y..source.area.bottom() {
        let mut sx = source.area.x;
        while sx < source.area.right() {
            let cell = &source[(sx, sy)];
            let width = Line::from(cell.symbol())
                .width()
                .clamp(1, usize::from(u16::MAX)) as u16;
            let x = i64::from(sprite.origin.0) + i64::from(sx - source.area.x);
            let y = i64::from(sprite.origin.1) + i64::from(sy - source.area.y);
            if cell.symbol() != " " && fits(x, y, width, clip, composition.protected) {
                let x = x as u16;
                let y = y as u16;
                if whole_destination(target, x, y, width)
                    && u32::from(sx) + u32::from(width) <= u32::from(source.area.right())
                {
                    for offset in 0..width {
                        target[(x + offset, y)] = source[(sx + offset, sy)].clone();
                    }
                }
            }
            sx = sx.saturating_add(width);
        }
    }
}

fn fits(x: i64, y: i64, width: u16, clip: Rect, protected: &[Rect]) -> bool {
    if x < i64::from(clip.x)
        || y < i64::from(clip.y)
        || x + i64::from(width) > i64::from(clip.right())
        || y >= i64::from(clip.bottom())
    {
        return false;
    }
    let glyph = Rect::new(x as u16, y as u16, width, 1);
    !protected.iter().any(|region| region.intersects(glyph))
}

fn whole_destination(target: &Buffer, x: u16, y: u16, width: u16) -> bool {
    if x > target.area.x && Line::from(target[(x - 1, y)].symbol()).width() > 1 {
        return false;
    }
    let last = x + width - 1;
    Line::from(target[(last, y)].symbol()).width() <= 1
}
