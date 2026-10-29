//! Ordinary G screencast pacing, rounded within the retained observation bounds.
//! Third-card timing extends that cadence as a terminal design choice.

/// Face-down arrivals retain the ordinary alternating Player/Banker deal order.
pub fn arrival_at(order: usize) -> u64 {
    const FIRST_FOUR: [u64; 4] = [3300, 3600, 4750, 5350];
    FIRST_FOUR
        .get(order)
        .copied()
        .unwrap_or_else(|| 10600 + 1200 * order.saturating_sub(4) as u64)
}

/// Both Player faces turn before Banker faces; this is independent of deal order.
pub fn face_at(order: usize) -> u64 {
    const FIRST_FOUR: [u64; 4] = [6250, 7450, 8550, 9800];
    FIRST_FOUR
        .get(order)
        .copied()
        .unwrap_or_else(|| 11500 + 1200 * order.saturating_sub(4) as u64)
}

pub fn public_at(cards: usize) -> u64 {
    face_at(cards.saturating_sub(1))
}

/// Preserve a readable result hold and reset; Space/Enter can skip once.
/// Natural and six-card credit still share this boundary, a documented adaptation.
pub fn restored_at(cards: usize) -> u64 {
    public_at(cards) + 4500
}

/// Commission A's witnessed five-card reset separates collection, displayed
/// credit and readiness. Relative offsets are rounded terminal adaptations;
/// the existing absolute deal cadence is retained. Other branches stay unchanged.
pub fn collection_at(cards: usize) -> Option<u64> {
    (cards == 5).then(|| public_at(cards) + 2200)
}

pub fn credited_at(cards: usize) -> u64 {
    if cards == 5 {
        public_at(cards) + 2000
    } else {
        restored_at(cards)
    }
}

pub const COLLECTION_MS: u64 = 1300;
