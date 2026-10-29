//! The tournament module's pure functions (spec "The score and the edge add-back",
//! "Measuring risk", "Standings"): the add-back accumulator, the risk of a variance, ranking
//! with ties, the percentile and the tie split of prizes. Everything is integer and exact.
use craps_terminal::economy::ratio::Ratio;

/// Sub-atomic units per atomic unit: 10¹⁸ (ECONOMY §3.1 "Entitlements").
pub const SUB: i128 = 1_000_000_000_000_000_000;

/// c = ⌊C · 10¹⁸⌋, rounded toward −∞, of an exact expected cost written `n/d` in atomic
/// units.
///
/// # Errors
/// The cost is not an exact ratio (an unpriced book), or overflows.
pub fn sub_atomic(cost: &str) -> Result<i128, String> {
    let ratio: Ratio = cost
        .parse()
        .map_err(|_| format!("the cost {cost:?} is not exact"))?;
    ratio
        .floor_shifted(18)
        .map(|(whole, _)| whole)
        .map_err(|error| format!("the cost {cost} overflows: {error:?}"))
}

/// One entrant's add-back accumulator: A, the sub-atomic sum of every settled book's c, and
/// M, the whole points credited so far (ECONOMY's issuance rule: floor to 10⁻¹⁸, carry the
/// remainder).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddBack {
    pub accumulated: i128,
    pub credited: i64,
}

impl AddBack {
    /// Adds a settled book's `c` and returns Δ = ⌊A / 10¹⁸⌋ − M, the points to credit now
    /// (negative: to debit).
    pub fn settle(&mut self, c: i128) -> i64 {
        self.accumulated += c;
        let due = self.accumulated.div_euclid(SUB) - i128::from(self.credited);
        i64::try_from(due).unwrap_or(if due > 0 { i64::MAX } else { i64::MIN })
    }

    /// Records what the ledger actually moved: a debit beyond the spendable balance moves
    /// less, and the shortfall stays as a debt that later credits net against.
    pub fn moved(&mut self, amount: i64) {
        self.credited += amount;
    }

    /// The remainder not yet credited, A − 10¹⁸·M, in sub-atomic units.
    #[must_use]
    pub fn remainder(&self) -> i128 {
        self.accumulated - i128::from(self.credited) * SUB
    }
}

/// What crediting one settled book did: its `c`, the signed points the ledger moved, and the
/// fault, if a module-made call failed (spec "The score and the edge add-back": a fault, never
/// a refusal; TM-02 voids on it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub c: i128,
    pub moved: i64,
    pub fault: Option<String>,
}

impl AddBack {
    /// Settles a book of exact expected cost `cost` and asks `ledger` to move the whole points
    /// due. A cost that is not exact adds back 0, and a failed ledger call moves 0 (the debt
    /// stays in the remainder); both are faults.
    pub fn credit<E: std::fmt::Debug>(
        &mut self,
        cost: &str,
        ledger: impl FnOnce(i64) -> Result<i64, E>,
    ) -> Credit {
        let (c, mut fault) = match sub_atomic(cost) {
            Ok(c) => (c, None),
            Err(error) => (0, Some(format!("the add-back of a settled book: {error}"))),
        };
        let due = self.settle(c);
        let moved = if due == 0 {
            0
        } else {
            match ledger(due) {
                Ok(moved) => moved,
                Err(error) => {
                    fault.get_or_insert(format!("the add-back of {due} failed: {error:?}"));
                    0
                }
            }
        };
        self.moved(moved);
        Credit { c, moved, fault }
    }
}

/// The identity stack = score (spec "Identity"): with no unrevealed result, spendable·10¹⁸ +
/// (A − 10¹⁸·M) equals the score. A mismatch is a fault, described here.
#[must_use]
pub fn stack_fault(spendable: i64, remainder: i128, score: i128) -> Option<String> {
    let stack = i128::from(spendable) * SUB + remainder;
    (stack != score).then(|| {
        format!("the stack {stack} (spendable {spendable}, uncredited {remainder}) is not the score {score}")
    })
}

/// risk = ⌈√V⌉ of a variance V in atomic units², exactly.
#[must_use]
pub fn risk(variance: Ratio) -> i64 {
    let (n, d) = (variance.numer(), variance.denom());
    if n <= 0 {
        return 0;
    }
    let (n, d) = (n.unsigned_abs(), d.unsigned_abs());
    // The least r with r²·d ≥ n.
    let mut r = (n / d).isqrt();
    while r.saturating_mul(r).saturating_mul(d) < n {
        r += 1;
    }
    while r > 0 && (r - 1) * (r - 1) * d >= n {
        r -= 1;
    }
    i64::try_from(r).unwrap_or(i64::MAX)
}

/// The two-point (Bhatia–Davis) variance bound of a single leg without moments: (max profit
/// + C) · (stake + fees + max contingent stake − C).
///
/// # Errors
/// The product overflows.
pub fn two_point(max_profit: i64, outlay: i64, cost: Ratio) -> Result<Ratio, String> {
    let up = Ratio::integer(i128::from(max_profit))
        .checked_add(cost)
        .map_err(|e| format!("{e:?}"))?;
    let down = Ratio::integer(i128::from(outlay))
        .checked_sub(cost)
        .map_err(|e| format!("{e:?}"))?;
    up.checked_mul(down).map_err(|e| format!("{e:?}"))
}

/// One ranked entrant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ranked {
    /// The entrant's registration index.
    pub index: usize,
    /// The tie group's first place, from 1.
    pub place: usize,
    /// How many share the group (1: alone).
    pub tied: usize,
}

/// Ranks exact scores, highest first: equal scores share a group whose place is its first;
/// within a group, registration order (`scores` is in registration order).
#[must_use]
pub fn rank(scores: &[i128]) -> Vec<Ranked> {
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|a, b| scores[*b].cmp(&scores[*a]).then(a.cmp(b)));
    let mut ranked = Vec::with_capacity(order.len());
    let mut at = 0;
    while at < order.len() {
        let score = scores[order[at]];
        let tied = order[at..]
            .iter()
            .take_while(|i| scores[**i] == score)
            .count();
        for index in &order[at..at + tied] {
            ranked.push(Ranked {
                index: *index,
                place: at + 1,
                tied,
            });
        }
        at += tied;
    }
    ranked
}

/// "Top q%" in tenths of a percent: q = 100 · (r + t − 1) / N, rounded up, so it never
/// flatters.
#[must_use]
pub fn percentile_tenths(place: usize, tied: usize, field: usize) -> u64 {
    if field == 0 {
        return 0;
    }
    let at_or_above = (place + tied - 1) as u64;
    (1_000 * at_or_above).div_ceil(field as u64)
}

/// Each entrant's prize under `places` (the prize of place 1, 2, … ; places beyond it pay 0)
/// with ties split: a group on places r … r+t−1 shares their sum, ⌊pot/t⌋ each and the
/// leftover atomic units one each in registration order. Indexed by registration index.
#[must_use]
pub fn prizes(ranked: &[Ranked], places: &[i64]) -> Vec<i64> {
    let mut paid = vec![0; ranked.len()];
    let mut at = 0;
    while at < ranked.len() {
        let group = &ranked[at..at + ranked[at].tied.max(1)];
        let first = ranked[at].place - 1;
        let pot: i64 = (first..first + group.len())
            .map(|place| places.get(place).copied().unwrap_or(0))
            .sum();
        let t = i64::try_from(group.len()).unwrap_or(1);
        let mut members: Vec<usize> = group.iter().map(|r| r.index).collect();
        members.sort_unstable();
        let leftover = pot - t * (pot / t);
        for (k, member) in members.iter().enumerate() {
            paid[*member] = pot / t + i64::from(i64::try_from(k).unwrap_or(i64::MAX) < leftover);
        }
        at += group.len();
    }
    paid
}

/// The frozen payout of a field of `n` up to 5 (Q145): the whole pool to first.
#[must_use]
pub fn winner_takes_pool(pool: i64) -> Vec<i64> {
    vec![pool]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratio(n: i128, d: i128) -> Ratio {
        Ratio::new(n, d).unwrap_or_else(|e| unreachable!("{e:?}"))
    }

    #[test]
    fn the_cost_floors_toward_minus_infinity() {
        // 1.00 × 2/38 = 100/19 atomic.
        assert_eq!(sub_atomic("100/19").ok(), Some(5_263_157_894_736_842_105));
        assert_eq!(sub_atomic("-1/3").ok(), Some(-333_333_333_333_333_334));
        assert!(sub_atomic("unpriced").is_err());
    }

    #[test]
    fn the_accumulator_credits_whole_points_and_carries_the_rest() {
        let mut addback = AddBack::default();
        let c = sub_atomic("100/19").unwrap_or_default();
        assert_eq!(addback.settle(c), 5);
        addback.moved(5);
        assert_eq!(addback.remainder(), c - 5 * SUB);
        // 19 books of 100/19 add back exactly 100.
        let mut total = 5;
        for _ in 1..19 {
            let due = addback.settle(c);
            addback.moved(due);
            total += due;
        }
        assert_eq!(total, 99, "19·c falls 5 sub-atomic units short of 100");
        assert!(addback.remainder() < SUB);
    }

    #[test]
    fn crediting_a_book_moves_the_whole_points_due_with_no_fault() {
        let mut addback = AddBack::default();
        let credit = addback.credit("100/19", Ok::<i64, String>);
        assert_eq!(credit.c, 5_263_157_894_736_842_105);
        assert_eq!(credit.moved, 5);
        assert_eq!(credit.fault, None);
        assert_eq!(addback.credited, 5);
    }

    #[test]
    fn a_failed_add_back_call_is_a_fault_that_moves_nothing() {
        let mut addback = AddBack::default();
        let credit = addback.credit("100/19", |_| Err::<i64, _>("deposit refused"));
        assert_eq!(credit.moved, 0);
        assert_eq!(addback.credited, 0, "the debt stays in the remainder");
        let fault = credit.fault.unwrap_or_default();
        assert!(
            fault.contains("deposit refused") && fault.contains('5'),
            "{fault}"
        );
    }

    #[test]
    fn an_unparsable_cost_is_a_fault_that_adds_back_nothing() {
        let mut addback = AddBack::default();
        let mut called = false;
        let credit = addback.credit("unpriced", |due| {
            called = true;
            Ok::<i64, String>(due)
        });
        assert_eq!((credit.c, credit.moved), (0, 0));
        assert!(!called, "no economy call for a zero add-back");
        let fault = credit.fault.unwrap_or_default();
        assert!(fault.contains("unpriced"), "{fault}");
    }

    #[test]
    fn the_stack_equals_the_score_or_it_is_a_fault() {
        let score = 1_000 * SUB + 7;
        assert_eq!(stack_fault(1_000, 7, score), None);
        let fault = stack_fault(1_000, 6, score).unwrap_or_default();
        assert!(fault.contains("stack"), "{fault}");
        assert!(stack_fault(999, 7, score).is_some());
    }

    #[test]
    fn a_debit_short_of_the_balance_stays_a_debt() {
        let mut addback = AddBack::default();
        assert_eq!(addback.settle(-10 * SUB), -10);
        addback.moved(-4);
        // The next credit nets the 6 still owed.
        assert_eq!(addback.settle(20 * SUB), 14);
    }

    #[test]
    fn risk_is_the_exact_ceiling_of_the_standard_deviation() {
        assert_eq!(risk(ratio(100_000_000, 1)), 10_000);
        assert_eq!(risk(ratio(100_000_001, 1)), 10_001);
        assert_eq!(risk(ratio(99_999_999, 1)), 10_000);
        assert_eq!(risk(ratio(1, 4)), 1);
        assert_eq!(risk(Ratio::ZERO), 0);
        // Red 100.13: V = s²·360/361.
        assert_eq!(risk(ratio(10_013 * 10_013 * 360, 361)), 10_000);
        assert_eq!(risk(ratio(10_014 * 10_014 * 360, 361)), 10_001);
    }

    #[test]
    fn ties_share_a_place_and_split_its_prize_with_the_remainder_in_registration_order() {
        let ranked = rank(&[5, 9, 9, 1, 9]);
        let places: Vec<(usize, usize, usize)> =
            ranked.iter().map(|r| (r.index, r.place, r.tied)).collect();
        assert_eq!(
            places,
            [(1, 1, 3), (2, 1, 3), (4, 1, 3), (0, 4, 1), (3, 5, 1)]
        );
        assert_eq!(
            prizes(&ranked, &winner_takes_pool(5_000)),
            [0, 1_667, 1_667, 0, 1_666]
        );
        assert_eq!(
            prizes(&rank(&[3, 2]), &winner_takes_pool(2_000)),
            [2_000, 0]
        );
        let all: i64 = prizes(&rank(&[1, 1, 1]), &winner_takes_pool(3_001))
            .iter()
            .sum();
        assert_eq!(all, 3_001);
    }

    #[test]
    fn a_ranking_uses_the_exact_score_not_the_floored_one() {
        // Both show 1,000.00 pts; one sub-atomic unit apart, they are not tied.
        let ranked = rank(&[100_000 * SUB, 100_000 * SUB + 1]);
        assert_eq!(
            ranked
                .iter()
                .map(|r| (r.index, r.place, r.tied))
                .collect::<Vec<_>>(),
            [(1, 1, 1), (0, 2, 1)]
        );
        assert_eq!(prizes(&ranked, &winner_takes_pool(2_000)), [0, 2_000]);
    }

    #[test]
    fn the_percentile_counts_everyone_tied_and_rounds_up() {
        assert_eq!(percentile_tenths(1, 1, 48), 21);
        assert_eq!(percentile_tenths(23, 1, 48), 480);
        assert_eq!(percentile_tenths(6, 3, 48), 167);
    }
}
