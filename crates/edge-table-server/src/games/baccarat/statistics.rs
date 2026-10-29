//! The statistics drawer's shoe counts (grill Q175): coups, Player, Banker and Tie counts and
//! shares, naturals, pairs and the longest streak, from the same public outcomes as the roads.
use super::roads::CoupOutcome;
use craps_terminal::baccarat::rules::Winner;
use serde::{Deserialize, Serialize};

/// A count and its share of the shoe's coups in thousandths, rounded half up (0 when no coup
/// has been dealt). The browser formats 429 as "42.9%".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub count: usize,
    pub per_mille: usize,
}

/// The longest run of one side's wins, ties skipped as the big road skips them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Streak {
    pub winner: Winner,
    pub length: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShoeStatistics {
    pub coups: usize,
    pub player: Share,
    pub banker: Share,
    pub tie: Share,
    pub naturals: usize,
    pub player_pairs: usize,
    pub banker_pairs: usize,
    pub longest_streak: Option<Streak>,
}

fn share(count: usize, coups: usize) -> Share {
    let per_mille = if coups == 0 {
        0
    } else {
        (count * 2000 + coups) / (2 * coups)
    };
    Share { count, per_mille }
}

/// The shoe's statistics from its coups in deal order.
#[must_use]
pub fn statistics(outcomes: &[CoupOutcome]) -> ShoeStatistics {
    let count = |w| outcomes.iter().filter(|o| o.winner == w).count();
    let mut longest: Option<Streak> = None;
    let mut current: Option<Streak> = None;
    for o in outcomes.iter().filter(|o| o.winner != Winner::Tie) {
        current = Some(match current {
            Some(s) if s.winner == o.winner => Streak {
                length: s.length + 1,
                ..s
            },
            _ => Streak {
                winner: o.winner,
                length: 1,
            },
        });
        if let Some(c) = current {
            if longest.is_none_or(|l| c.length > l.length) {
                longest = Some(c);
            }
        }
    }
    let coups = outcomes.len();
    ShoeStatistics {
        coups,
        player: share(count(Winner::Player), coups),
        banker: share(count(Winner::Banker), coups),
        tie: share(count(Winner::Tie), coups),
        naturals: outcomes.iter().filter(|o| o.natural).count(),
        player_pairs: outcomes.iter().filter(|o| o.player_pair).count(),
        banker_pairs: outcomes.iter().filter(|o| o.banker_pair).count(),
        longest_streak: longest,
    }
}
