//! American table focus geometry; membership remains in the own typed rules.
use super::rules::{Bet, Pocket};
use crossterm::event::KeyCode;

/// Logical centres, edges and intersections, including distinct American zeros.
pub fn betting_anchor(bet: Bet) -> Option<(i16, i16)> {
    if !bet.valid() {
        return None;
    }
    let number = |n: u8| {
        (
            2 + 2 * i16::from((n - 1) / 3),
            4 - 2 * i16::from((n - 1) % 3),
        )
    };
    Some(match bet {
        Bet::Straight(Pocket::DoubleZero) => (0, 0),
        Bet::Straight(Pocket::Number(0)) => (0, 4),
        Bet::Straight(Pocket::Number(n)) => number(n),
        Bet::Split([Pocket::Number(0), Pocket::DoubleZero]) => (0, 2),
        Bet::Split([Pocket::Number(0), Pocket::Number(1)]) => (1, 4),
        Bet::Split([Pocket::DoubleZero, Pocket::Number(3)]) => (1, 0),
        Bet::Split([Pocket::Number(a), Pocket::Number(b)]) => {
            let (ax, ay) = number(a);
            let (bx, by) = number(b);
            ((ax + bx) / 2, (ay + by) / 2)
        }
        Bet::Split(_) => return None,
        Bet::Street(n) => (number(n).0, 5),
        Bet::ZeroStreet(1) => (1, 3),
        Bet::ZeroStreet(2) => (1, 1),
        Bet::ZeroStreet(_) => (1, 2),
        Bet::Five => (1, 5),
        Bet::Corner(n) => {
            let (x, y) = number(n);
            (x + 1, y - 1)
        }
        Bet::Line(n) => (number(n).0 + 1, 5),
        Bet::Column(n) => (26, 2 * (3 - i16::from(n))),
        Bet::Dozen(n) => (5 + 8 * (i16::from(n) - 1), 6),
        Bet::Low => (3, 7),
        Bet::Even => (7, 7),
        Bet::Red => (11, 7),
        Bet::Black => (15, 7),
        Bet::Odd => (19, 7),
        Bet::High => (23, 7),
    })
}

/// Move to the next physical target; edges do not wrap across the table.
pub fn navigate_bet(selected: Bet, direction: KeyCode) -> Bet {
    let Some((x, y)) = betting_anchor(selected) else {
        return selected;
    };
    let (dx, dy) = match direction {
        KeyCode::Left => (-1, 0),
        KeyCode::Right => (1, 0),
        KeyCode::Up => (0, -1),
        KeyCode::Down => (0, 1),
        _ => return selected,
    };
    let candidates: Vec<_> = Bet::roster()
        .into_iter()
        .filter_map(|bet| {
            let (bx, by) = betting_anchor(bet)?;
            let forward = (bx - x) * dx + (by - y) * dy;
            let side = ((bx - x) * dy - (by - y) * dx).abs();
            (forward > 0).then_some((bet, forward, side))
        })
        .collect();
    if y >= 6 && dy != 0 {
        return candidates
            .into_iter()
            .min_by_key(|(_, forward, side)| (*forward, *side))
            .map_or(selected, |(bet, _, _)| bet);
    }
    if let Some((bet, _, _)) = candidates
        .iter()
        .filter(|(_, _, side)| *side == 0)
        .min_by_key(|(_, forward, _)| *forward)
    {
        return *bet;
    }
    if y >= 6 && dx != 0 {
        return selected;
    }
    candidates
        .into_iter()
        .min_by_key(|(_, forward, side)| (*forward, *side))
        .map_or(selected, |(bet, _, _)| bet)
}
