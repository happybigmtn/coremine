//! American Roulette coverage: the pockets each ledger instance wins on (00 is pocket 37).
use crate::economy::quote::types::{Atom, Target};

pub(crate) const DOUBLE_ZERO: u8 = 37;
pub(crate) const POCKETS: u8 = 38;

const RED: [u8; 18] = [
    1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36,
];

fn pocket(atom: Atom) -> Option<u8> {
    match atom {
        Atom::DoubleZero => Some(DOUBLE_ZERO),
        Atom::Number(n) => u8::try_from(n).ok().filter(|n| *n <= 36),
    }
}

fn span(first: u8, len: u8) -> Vec<u8> {
    (first..first.saturating_add(len)).collect()
}

fn number_family(family: &str, n: u8) -> Option<Vec<u8>> {
    Some(match (family, n) {
        ("Street", 1..=34) => span(n, 3),
        ("ZeroStreet", 1) => vec![0, 1, 2],
        ("ZeroStreet", 2) => vec![DOUBLE_ZERO, 2, 3],
        ("ZeroStreet", 3) => vec![0, DOUBLE_ZERO, 2],
        ("Corner", 1..=32) => vec![n, n + 1, n + 3, n + 4],
        ("Line", 1..=31) => span(n, 6),
        ("Column", 1..=3) => (n..=36).step_by(3).collect(),
        ("Dozen", 1..=3) => span((n - 1) * 12 + 1, 12),
        _ => return None,
    })
}

fn outside_family(family: &str) -> Option<Vec<u8>> {
    let numbers = 1..=36_u8;
    Some(match family {
        "Five" => vec![0, DOUBLE_ZERO, 1, 2, 3],
        "Red" => RED.to_vec(),
        "Black" => numbers.filter(|n| !RED.contains(n)).collect(),
        "Even" => numbers.filter(|n| n % 2 == 0).collect(),
        "Odd" => numbers.filter(|n| n % 2 == 1).collect(),
        "Low" => span(1, 18),
        "High" => span(19, 18),
        _ => return None,
    })
}

/// Pockets covered by an American Roulette ledger instance.
pub(crate) fn american_pockets(family: &str, target: Target) -> Option<Vec<u8>> {
    match (family, target) {
        ("Straight", Target::One(atom)) => Some(vec![pocket(atom)?]),
        ("Split", Target::Pair(a, b)) => Some(vec![pocket(a)?, pocket(b)?]),
        (_, Target::One(Atom::Number(n))) => number_family(family, u8::try_from(n).ok()?),
        (_, Target::None) => outside_family(family),
        _ => None,
    }
}

/// European pockets (0–36) of the `XXXtreme` Lightning wheel.
pub(crate) const EUROPEAN_POCKETS: u8 = 37;

/// Pockets covered by an `XXXtreme` Lightning Roulette ledger instance.
pub(crate) fn european_pockets(family: &str, target: Target) -> Option<Vec<u8>> {
    let pockets = match (family, target) {
        ("ZeroTrio", Target::One(Atom::Number(n @ 1..=2))) => {
            let n = u8::try_from(n).ok()?;
            vec![0, n, n + 1]
        }
        ("ZeroFour", Target::None) => vec![0, 1, 2, 3],
        ("ZeroStreet" | "Five", _) => return None,
        _ => american_pockets(family, target)?,
    };
    pockets
        .iter()
        .all(|&p| p < EUROPEAN_POCKETS)
        .then_some(pockets)
}
