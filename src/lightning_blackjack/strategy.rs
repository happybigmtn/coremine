//! Lightning strategy hint: the declared optimal policy of the AUTHORED model.
//!
//! Mirrors the declared hint of `research/economics/models/lightning_blackjack.py`
//! (decision D92): infinite-deck dealer odds, the full boost m − 1 whatever the
//! eligible fraction, and the v2 continuation values. A hand's value is its cash (a
//! win pays the boosted profit on eligible principal) plus the continuation value of
//! the carry the round earns.
//! The carry depends only on the highest standing total across the round's hands,
//! because if any hand wins, that hand wins. Floating point is fine here: the
//! hint only chooses a decision and never settles money.
use super::rules::{Lightning, OFFER_SETS};
use crate::blackjack::rules::{Card, Decision, Phase, Table};

/// Continuation value h(m) of a carried multiplier, in units of Main: the
/// `hint_continuation_inputs` of `research/economics/models/lightning_blackjack_v2.json`,
/// the exact h(m) of a fresh 8-deck shoe rounded to 9 places (decision D92).
pub const CONTINUATION_VALUES: [(u8, f64); 12] = [
    (1, 0.0),
    (2, 0.477_008_214),
    (3, 1.058_454_754),
    (4, 1.705_272_196),
    (5, 2.376_504_845),
    (6, 3.053_487_114),
    (8, 4.414_166_87),
    (10, 5.779_383_984),
    (12, 7.147_054_44),
    (15, 9.200_988_873),
    (20, 12.626_722_483),
    (25, 16.054_065_103),
];

const RANKS: [(u8, f64); 10] = [
    (1, 1.0 / 13.0),
    (2, 1.0 / 13.0),
    (3, 1.0 / 13.0),
    (4, 1.0 / 13.0),
    (5, 1.0 / 13.0),
    (6, 1.0 / 13.0),
    (7, 1.0 / 13.0),
    (8, 1.0 / 13.0),
    (9, 1.0 / 13.0),
    (10, 4.0 / 13.0),
];
/// Standing classes: 0 is bust (or no standing hand yet), 16 is any total ≤16.
const CLASSES: [usize; 7] = [0, 16, 17, 18, 19, 20, 21];
const HARD_LIMIT: usize = 32;

fn total(hard: usize, ace: bool) -> usize {
    if ace && hard + 10 <= 21 {
        hard + 10
    } else {
        hard
    }
}

fn class(total: usize) -> usize {
    if total > 21 {
        0
    } else {
        total.max(16)
    }
}

/// Continuation value of carrying `multiplier` into the next round.
pub fn continuation(multiplier: u8) -> f64 {
    CONTINUATION_VALUES
        .iter()
        .find(|(m, _)| *m == multiplier)
        .map_or(0.0, |(_, v)| *v)
}

/// Dealer final totals given the upcard and no dealer blackjack (22 = bust).
fn dealer_final(up: u8) -> [f64; 23] {
    fn from(hard: usize, ace: bool, weight: f64, out: &mut [f64; 23]) {
        let t = total(hard, ace);
        if t >= 17 {
            out[t.min(22)] += weight;
            return;
        }
        for (rank, p) in RANKS {
            from(hard + usize::from(rank), ace || rank == 1, weight * p, out);
        }
    }
    let mut out = [0.0; 23];
    let holes: Vec<(u8, f64)> = RANKS
        .iter()
        .copied()
        .filter(|(hole, _)| !matches!((up, *hole), (1, 10) | (10, 1)))
        .collect();
    let norm: f64 = holes.iter().map(|(_, p)| p).sum();
    for (hole, p) in holes {
        from(
            usize::from(up + hole),
            up == 1 || hole == 1,
            p / norm,
            &mut out,
        );
    }
    out
}

struct Context {
    /// Expected base net of one standing unit per class.
    unit: [f64; 22],
    /// Expected carry bonus if the round's best standing class is `best`.
    carry: [f64; 22],
}

/// Values of every hand state for one terminal valuation `after[class]`.
struct Solved {
    end: [[f64; 2]; 22],
    later: [[f64; 2]; HARD_LIMIT],
}

impl Context {
    fn new(up: u8, boost: f64, bonus: [f64; 6]) -> Self {
        let dealer = dealer_final(up);
        let mut unit = [0.0; 22];
        let mut carry = [0.0; 22];
        unit[0] = -1.0;
        for t in CLASSES.into_iter().skip(1) {
            let win: f64 = (0..23)
                .filter(|d| *d == 22 || t > *d)
                .map(|d| dealer[d])
                .sum();
            let lose: f64 = (0..22).filter(|d| t < *d).map(|d| dealer[d]).sum();
            unit[t] = win * (1.0 + boost) - lose;
            carry[t] = win * bonus[t.max(17) - 17];
        }
        Self { unit, carry }
    }

    fn solve(&self, after: &[f64; 22]) -> Solved {
        let mut end = [[0.0; 2]; 22];
        for t in CLASSES {
            end[t] = [self.unit[t] + after[t], 2.0 * self.unit[t] + after[t]];
        }
        let mut later = [[0.0; 2]; HARD_LIMIT];
        for hard in (2..HARD_LIMIT).rev() {
            for ace in [false, true] {
                let t = total(hard, ace);
                let stand = end[class(t)][0];
                later[hard][usize::from(ace)] = if t >= 21 {
                    stand
                } else {
                    stand.max(Self::hit(&later, hard, ace))
                };
            }
        }
        Solved { end, later }
    }

    fn hit(later: &[[f64; 2]; HARD_LIMIT], hard: usize, ace: bool) -> f64 {
        RANKS
            .iter()
            .map(|(rank, p)| {
                let next = (hard + usize::from(*rank)).min(HARD_LIMIT - 1);
                p * later[next][usize::from(ace || *rank == 1)]
            })
            .sum()
    }

    fn after_alone(&self) -> [f64; 22] {
        self.carry
    }

    fn after_prior(&self, prior: usize) -> [f64; 22] {
        let mut after = [0.0; 22];
        for t in CLASSES {
            after[t] = self.carry[t.max(prior)];
        }
        after
    }

    /// Rest-of-round value when the other split hand (already dealt) plays next.
    fn after_pending(&self, other: &[u8], other_stood: bool) -> [f64; 22] {
        let (hard, ace) = hard_ace(other);
        let mut after = [0.0; 22];
        for t in CLASSES {
            let rest = self.after_prior(t);
            after[t] = if other_stood {
                let u = class(total(hard, ace));
                self.unit[u] + rest[u]
            } else {
                self.solve(&rest).later[hard][usize::from(ace)]
            };
        }
        after
    }

    fn split_value(&self, rank: u8) -> f64 {
        let mut out = 0.0;
        for (y, py) in RANKS {
            if rank == 1 {
                let ty = class(total(1 + usize::from(y), true));
                for (x, px) in RANKS {
                    let tx = class(total(1 + usize::from(x), true));
                    out += px * py * (self.unit[tx] + self.unit[ty] + self.carry[tx.max(ty)]);
                }
                continue;
            }
            let after = self.after_pending(&[rank, y], false);
            let first = self.solve(&after);
            for (x, px) in RANKS {
                let hard = usize::from(rank + x);
                out += px * py * first.later[hard][usize::from(x == 1)];
            }
        }
        out
    }

    /// Best action for a live hand; ties keep the earlier of Stand, Hit, Double, Split.
    fn choose(&self, cards: &[u8], after: &[f64; 22], can_double: bool, split: bool) -> Decision {
        let (hard, ace) = hard_ace(cards);
        let solved = self.solve(after);
        let mut options = vec![
            (Decision::Stand, solved.end[class(total(hard, ace))][0]),
            (Decision::Hit, Self::hit(&solved.later, hard, ace)),
        ];
        if can_double {
            let double = RANKS
                .iter()
                .map(|(rank, p)| {
                    p * solved.end[class(total(hard + usize::from(*rank), ace || *rank == 1))][1]
                })
                .sum();
            options.push((Decision::Double, double));
        }
        if split {
            options.push((Decision::Split, self.split_value(cards[0])));
        }
        let mut best = options[0];
        for option in options.into_iter().skip(1) {
            if option.1 > best.1 {
                best = option;
            }
        }
        best.0
    }
}

fn hard_ace(cards: &[u8]) -> (usize, bool) {
    (
        cards.iter().map(|r| usize::from(*r)).sum(),
        cards.contains(&1),
    )
}

fn ranks(cards: &[Card]) -> Vec<u8> {
    cards.iter().map(|c| c.rank.min(10)).collect()
}

/// Carry-blind basic strategy for one hand state (Hit, Stand or Double).
pub fn basic_choice(up: u8, cards: &[u8], can_double: bool) -> Decision {
    let context = Context::new(up, 0.0, [0.0; 6]);
    context.choose(cards, &context.after_alone(), can_double, false)
}

/// Whether carry-blind basic strategy splits a pair of `rank` against `up`.
pub fn basic_splits(up: u8, rank: u8) -> bool {
    let context = Context::new(up, 0.0, [0.0; 6]);
    context.choose(&[rank, rank], &context.after_alone(), true, true) == Decision::Split
}

/// The declared optimal action for the focused hand, or `None` without a decision.
///
/// `aware` uses the round's full boost m − 1 (whatever the eligible fraction, D92), the
/// round's offer set and the earned carry's continuation value; otherwise it is carry-blind
/// basic strategy.
pub fn advise(table: &Table, lightning: &Lightning, aware: bool) -> Option<Decision> {
    match table.phase {
        Phase::Insurance => return Some(Decision::DeclineInsurance),
        Phase::Player => {}
        _ => return None,
    }
    let (seat, at) = table.turn?;
    let hands = &table.seats.get(seat)?.hands;
    let hand = hands.get(at)?;
    let up = table.dealer.first()?.rank.min(10);
    let context = if aware {
        let boost = f64::from(lightning.round_multiplier.saturating_sub(1));
        let offer = if OFFER_SETS.contains(&lightning.quotes) {
            lightning.quotes
        } else {
            OFFER_SETS[0]
        };
        Context::new(up, boost, offer.map(continuation))
    } else {
        Context::new(up, 0.0, [0.0; 6])
    };
    let after = match (hands.len(), at) {
        (1, _) => context.after_alone(),
        (_, 0) => {
            let other = &hands[1];
            context.after_pending(&ranks(&other.cards), other.stood)
        }
        _ => {
            let (hard, ace) = hard_ace(&ranks(&hands[0].cards));
            context.after_prior(class(total(hard, ace)))
        }
    };
    let cards = ranks(&hand.cards);
    let can_double = table.can_decide(Decision::Double).is_ok();
    let can_split = table.can_decide(Decision::Split).is_ok();
    Some(context.choose(&cards, &after, can_double, can_split))
}
