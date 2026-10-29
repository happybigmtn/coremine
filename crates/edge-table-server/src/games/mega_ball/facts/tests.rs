//! The draw facts against the rule crate (ADR 0001; MB-17 acceptance). Expected values come
//! from the crate's public functions on whole rounds and from brute force over every ball,
//! never from the facts' own pruned search.
use super::*;
use craps_terminal::mega_ball::rules::{Generator, Mega, Round, LINE_BASE, MULTIPLIER_WEIGHTS};

fn ids(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("card-{i}")).collect()
}

fn ok<T>(r: Result<T, String>) -> T {
    r.unwrap_or_else(|e| unreachable!("{e}"))
}

/// A drawn round of `n` cards from `seed` with `gilt` gilt balls at the given multipliers.
fn round(seed: u64, n: usize, price: i64, multipliers: &[u16]) -> Round {
    let mut generator = Generator::new(seed);
    let cards = (0..n).map(|_| generator.card()).collect::<Vec<_>>();
    let drawn = generator.round(cards, price);
    let mut spare = (1..=51u8)
        .filter(|b| !drawn.balls.contains(b))
        .collect::<Vec<_>>();
    spare.rotate_left(usize::try_from(seed % 31).unwrap_or(0));
    Round {
        megas: multipliers
            .iter()
            .zip(spare)
            .map(|(m, number)| Mega {
                number,
                multiplier: *m,
            })
            .collect(),
        ..drawn
    }
}

#[test]
fn the_last_total_is_the_rounds_uncapped_return() {
    let r = round(7, 12, 100, &[10]);
    let f = ok(facts(&ids(12), &r));
    assert_eq!(f.steps.len(), 23);
    let last = f.steps.last().map(|s| s.total);
    assert_eq!(last, Some(r.uncapped_returns().iter().sum::<i64>()));
}

/// What the next ball is after a step, as the ADR's step order implies.
#[derive(Clone, Copy)]
enum NextBall {
    /// A ball whose multiplier is not yet known: appended to the balls.
    Plain,
    /// The gilt ball the dial has just landed at this multiplier.
    Gilt(u16),
    /// Nothing more is drawn.
    Nothing,
}

/// The drawn balls and gilt balls of the step at `position`, rebuilt from the step order the
/// ADR names (start, the twenty, then dial and gilt per gilt ball), and the next ball.
fn prefix(r: &Round, position: usize) -> (Vec<u8>, Vec<Mega>, NextBall) {
    if position <= 20 {
        return (r.balls[..position].to_vec(), Vec::new(), NextBall::Plain);
    }
    let g = position - 21;
    let i = g / 2;
    if g.is_multiple_of(2) {
        (
            r.balls.clone(),
            r.megas[..i].to_vec(),
            NextBall::Gilt(r.megas[i].multiplier),
        )
    } else {
        let next = if i + 1 < r.megas.len() {
            NextBall::Plain
        } else {
            NextBall::Nothing
        };
        (r.balls.clone(), r.megas[..=i].to_vec(), next)
    }
}

fn drawn(balls: &[u8], megas: &[Mega]) -> Vec<u8> {
    balls
        .iter()
        .copied()
        .chain(megas.iter().map(|m| m.number))
        .collect()
}

fn uncapped(r: &Round, balls: Vec<u8>, megas: Vec<Mega>) -> Vec<i64> {
    Round {
        cards: r.cards.clone(),
        stake_cents: r.stake_cents,
        balls,
        megas,
    }
    .uncapped_returns()
}

/// Unmarked cells on the card's best line, by rows, columns and diagonals walked as the
/// card's 5×5 grid (column-major, free centre marked), not by `line_cells`.
fn brute_need(card: &craps_terminal::mega_ball::rules::Card, drawn: &[u8]) -> usize {
    let open = |col: usize, row: usize| {
        let n = card.numbers[col * 5 + row];
        usize::from(n != 0 && !drawn.contains(&n))
    };
    let mut best = 5;
    for k in 0..5 {
        best = best.min((0..5).map(|c| open(c, k)).sum());
        best = best.min((0..5).map(|r| open(k, r)).sum());
    }
    best = best.min((0..5).map(|i| open(i, i)).sum());
    best.min((0..5).map(|i| open(i, 4 - i)).sum())
}

/// Every undrawn ball priced on the whole book: the paying balls (unsorted) and, per card, the
/// most one ball adds to it.
fn brute_wanted(
    r: &Round,
    ids: &[String],
    balls: &[u8],
    megas: &[Mega],
    next: NextBall,
    base: &[i64],
) -> (Vec<Wanted>, Vec<i64>) {
    let marked = drawn(balls, megas);
    let mut all = Vec::new();
    let mut near = vec![0_i64; ids.len()];
    if matches!(next, NextBall::Nothing) {
        return (all, near);
    }
    for ball in (1..=51u8).filter(|b| !marked.contains(b)) {
        let after = if let NextBall::Gilt(multiplier) = next {
            let mut m = megas.to_vec();
            m.push(Mega {
                number: ball,
                multiplier,
            });
            uncapped(r, balls.to_vec(), m)
        } else {
            let mut b = balls.to_vec();
            b.push(ball);
            uncapped(r, b, megas.to_vec())
        };
        let gains = after
            .iter()
            .zip(base)
            .map(|(a, b)| a - b)
            .collect::<Vec<_>>();
        let adds = gains.iter().sum::<i64>();
        for (c, g) in gains.iter().enumerate() {
            near[c] = near[c].max(*g);
        }
        let top = gains.iter().copied().max().unwrap_or(0);
        if adds > 0 {
            let c = gains.iter().position(|g| *g == top).unwrap_or(0);
            all.push(Wanted {
                ball,
                adds,
                card: ids[c].clone(),
            });
        }
    }
    (all, near)
}

/// Every check of the acceptance against the crate, on one round.
fn check(r: &Round) {
    let n = r.cards.len();
    let ids = ids(n);
    let f = ok(facts(&ids, r));
    let steps = 21 + 2 * r.megas.len();
    assert_eq!(f.version, 1);
    assert_eq!(f.steps.len(), steps);
    let uncapped_final = r.uncapped_returns();
    let credited = ok(r.returns());
    assert_eq!(f.capped, credited != uncapped_final);

    // Per card, the lines the events name and its highest gilding rebuild its final gross.
    let mut card_lines = vec![Vec::<usize>::new(); n];
    let mut boost = vec![1_i64; n];
    for (position, step) in f.steps.iter().enumerate() {
        let (balls, megas, next) = prefix(r, position);
        let marked = drawn(&balls, &megas);
        let base = uncapped(r, balls.clone(), megas.clone());
        assert_eq!(
            step.total,
            base.iter().sum::<i64>(),
            "total at step {position}"
        );
        for (id, line) in &step.lines {
            let c = ids.iter().position(|i| i == id).unwrap_or(usize::MAX);
            assert!(
                !card_lines[c].contains(line),
                "line {line} repeated on {id}"
            );
            card_lines[c].push(*line);
        }
        for (id, m) in &step.gilded {
            let c = ids.iter().position(|i| i == id).unwrap_or(usize::MAX);
            boost[c] = boost[c].max(i64::from(*m));
        }
        for (c, card) in r.cards.iter().enumerate() {
            let mut got = card_lines[c].clone();
            got.sort_unstable();
            assert_eq!(
                got,
                card.lines(&marked),
                "lines of card {c} at step {position}"
            );
            let need = f.need.get(&ids[c]).and_then(|s| s.chars().nth(position));
            let want = brute_need(card, &marked);
            assert_eq!(need, char::from_digit(u32::try_from(want).unwrap_or(9), 10));
            assert_eq!(want == 0, !card.lines(&marked).is_empty());
        }

        let (mut all, near) = brute_wanted(r, &ids, &balls, &megas, next, &base);
        let range = all
            .iter()
            .map(|w| w.adds)
            .min()
            .zip(all.iter().map(|w| w.adds).max());
        all.sort_by(|a, b| b.adds.cmp(&a.adds).then(a.ball.cmp(&b.ball)));
        all.truncate(6);
        assert_eq!(step.wanted, all, "wanted at step {position}");
        assert_eq!(step.range, range, "range at step {position}");
        let near = ids
            .iter()
            .zip(near.into_iter().zip(&r.cards))
            .filter(|(_, (g, card))| *g > 0 && brute_need(card, &marked) == 1)
            .map(|(id, (g, _))| (id, g))
            .map(|(id, g)| (id.clone(), g))
            .collect::<Vec<_>>();
        assert_eq!(step.near.0, near, "near at step {position}");
        for (id, _) in &step.near.0 {
            let need = f.need.get(id).and_then(|s| s.chars().nth(position));
            assert_eq!(need, Some('1'), "near card {id} is one ball from a line");
        }
    }
    let rebuilt = card_lines
        .iter()
        .zip(&boost)
        .map(|(lines, b)| r.stake_cents * LINE_BASE[lines.len().min(6)] * b)
        .collect::<Vec<_>>();
    assert_eq!(rebuilt, uncapped_final, "per-card final gross");
}

#[test]
fn one_round_agrees_with_the_crate_step_by_step() {
    check(&round(7, 12, 100, &[10]));
    check(&round(8, 30, 50, &[5, 100]));
}

#[test]
fn random_books_of_every_size_both_gilt_counts_and_every_multiplier() {
    let largest = if cfg!(debug_assertions) { 40 } else { 400 };
    let multipliers = MULTIPLIER_WEIGHTS.map(|(m, _)| m);
    let mut sizes = vec![1, 2, 6, 7, 24, 25, largest];
    sizes.retain(|s| *s <= largest);
    let mut case = 0_u64;
    for (k, m) in multipliers.iter().enumerate() {
        for gilt in [1, 2] {
            let second = multipliers[(k + 3) % multipliers.len()];
            let ms = if gilt == 1 {
                vec![*m]
            } else {
                vec![*m, second]
            };
            let size = sizes[usize::try_from(case).unwrap_or(0) % sizes.len()];
            check(&round(1000 + case, size, 100, &ms));
            case += 1;
        }
    }
    for seed in 0..12_u64 {
        let size =
            usize::try_from(1 + seed * 37 % u64::try_from(largest).unwrap_or(1)).unwrap_or(1);
        check(&round(
            5000 + seed,
            size,
            2500,
            &[multipliers[usize::try_from(seed % 7).unwrap_or(0)]],
        ));
    }
}

/// One card whose middle row (line 2: cells 2, 7, 12 free, 17, 22) holds `drawn` cells among
/// the twenty, the other twenty balls off the card, and gilt balls on the given cells.
fn crafted(drawn_cells: &[usize], gilt: &[(usize, u16)]) -> Round {
    let card = Generator::new(42).card();
    let mut balls = drawn_cells
        .iter()
        .map(|i| card.numbers[*i])
        .collect::<Vec<_>>();
    balls.extend(
        (1..=51u8)
            .filter(|n| !card.numbers.contains(n))
            .take(20 - drawn_cells.len()),
    );
    Round {
        megas: gilt
            .iter()
            .map(|(i, multiplier)| Mega {
                number: card.numbers[*i],
                multiplier: *multiplier,
            })
            .collect(),
        cards: vec![card],
        stake_cents: 100,
        balls,
    }
}

#[test]
fn no_step_before_its_gilt_step_marks_or_pays_the_gilt_number() {
    let r = crafted(&[2, 7, 17], &[(22, 20)]);
    check(&r);
    let f = ok(facts(&ids(1), &r));
    let need = f.need.get("card-1").cloned().unwrap_or_default();
    for step in &f.steps[..22] {
        assert!(step.lines.is_empty() && step.total == 0, "{step:?}");
    }
    assert_eq!(need.chars().nth(20), Some('1'));
    assert_eq!(need.chars().nth(21), Some('1'), "the dial marks nothing");
    assert_eq!(f.steps[20].wanted[0].ball, r.megas[0].number);
    assert_eq!(
        f.steps[20].wanted[0].adds, 100,
        "before the dial, at the lines' own value"
    );
    assert_eq!(
        f.steps[21].wanted[0].adds,
        100 * 20,
        "at the dial, at the landed multiplier"
    );
    let gilt = &f.steps[22];
    assert_eq!(gilt.lines, vec![("card-1".to_owned(), 2)]);
    assert_eq!(gilt.gilded, vec![("card-1".to_owned(), 20)]);
    assert_eq!(gilt.total, 2000);
    assert!(gilt.wanted.is_empty() && gilt.range.is_none() && gilt.near.0.is_empty());
}

#[test]
fn a_second_gilt_ball_completing_the_first_ones_line_gilds_at_the_higher_multiplier() {
    let r = crafted(&[2, 7], &[(17, 50), (22, 5)]);
    check(&r);
    let f = ok(facts(&ids(1), &r));
    let need = f.need.get("card-1").cloned().unwrap_or_default();
    assert_eq!(
        need.chars().nth(20),
        Some('2'),
        "neither gilt number marked in the twenty"
    );
    assert_eq!(
        need.chars().nth(22),
        Some('1'),
        "gilt ball 1 marked at its step"
    );
    assert!(f.steps[..24]
        .iter()
        .all(|s| s.total == 0 && s.gilded.is_empty()));
    assert_eq!(
        f.steps[23].wanted[0].adds,
        100 * 50,
        "the dial's ×5 meets gilt 1's ×50"
    );
    assert_eq!(f.steps[24].lines, vec![("card-1".to_owned(), 2)]);
    assert_eq!(f.steps[24].gilded, vec![("card-1".to_owned(), 50)]);
    assert_eq!(f.steps[24].total, 5000);
}

/// The largest book: 400 cards and two gilt balls in at most 250 ms in a release build (ADR
/// 0001; the debug build's time is reported only). ADR 0001's 32 KB of JSON cannot hold: `need`
/// alone is 15.5 KB at 400 cards and `near` 40–49 KB over the steps, 65–75 KB in all over 120
/// surveyed rounds (`size_survey`). This asserts the bound CR-MB5 proposes, 96 KiB, until the
/// ADR's owner decides.
#[test]
#[expect(
    clippy::print_stderr,
    reason = "the measured size and time are the ticket's record"
)]
fn four_hundred_cards_and_two_gilt_balls_fit_the_ceiling() {
    let mut worst = std::time::Duration::ZERO;
    let mut largest = 0;
    for seed in 0..6 {
        let price = if seed % 2 == 0 { 100 } else { 2500 };
        let r = round(900 + seed, 400, price, &[100, 50]);
        let start = std::time::Instant::now();
        let f = ok(facts(&ids(400), &r));
        worst = worst.max(start.elapsed());
        let json = serde_json::to_string(&f).unwrap_or_default();
        largest = largest.max(json.len());
    }
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    eprintln!(
        "MB-17 ceiling: 400 cards, two gilt: largest {largest} bytes, slowest {worst:?} ({build})"
    );
    assert!(largest <= 96 * 1024, "{largest} bytes");
    if !cfg!(debug_assertions) {
        assert!(worst.as_millis() <= 250, "{worst:?}");
    }
}

#[test]
fn the_facts_round_trip_through_json() {
    let f = ok(facts(&ids(9), &round(3, 9, 20, &[15, 25])));
    let json = serde_json::to_string(&f).unwrap_or_default();
    let back: DrawFacts = serde_json::from_str(&json).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(back, f);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!(value["steps"][0]["kind"], "start");
    assert_eq!(value["steps"][21]["kind"], "dial");
    assert_eq!(value["steps"][24]["kind"], "gilt");
    assert_eq!(value["steps"][24]["index"], 2);
    assert!(value["steps"][24]["range"].is_null());
    let keys = value["need"]
        .as_object()
        .map(|o| o.keys().cloned().collect::<Vec<_>>());
    assert_eq!(keys, Some(ids(9)), "need keeps purchase order");
}

fn most_without_near(f: &DrawFacts) -> usize {
    let mut g = f.clone();
    for step in &mut g.steps {
        step.near = CardMap::default();
    }
    serde_json::to_string(&g).map_or(0, |s| s.len())
}

#[test]
#[ignore = "diagnostic: the facts' size by part over many 400-card rounds"]
#[expect(clippy::print_stderr, reason = "the diagnostic's record")]
fn size_survey() {
    let size = |v: &dyn Fn() -> Result<String, serde_json::Error>| v().map_or(0, |s| s.len());
    for price in [1, 100, 2500] {
        let (mut most, mut near_most, mut need_most, mut delta_most, mut slowest) =
            (0, 0, 0, 0, std::time::Duration::ZERO);
        for seed in 0..40 {
            let r = round(7000 + seed, 400, price, &[100, 50]);
            let start = std::time::Instant::now();
            let f = ok(facts(&ids(400), &r));
            slowest = slowest.max(start.elapsed());
            most = most.max(size(&|| serde_json::to_string(&f)));
            need_most = need_most.max(size(&|| serde_json::to_string(&f.need)));
            let near = f
                .steps
                .iter()
                .map(|s| size(&|| serde_json::to_string(&s.near)))
                .sum::<usize>();
            near_most = near_most.max(near);
            // CR-MB5's alternative: each step's `near` as the changes from the step before
            let mut delta = 0;
            let mut before = CardMap::<i64>::default();
            for step in &f.steps {
                let mut changes = step
                    .near
                    .0
                    .iter()
                    .filter(|(id, v)| before.get(id) != Some(v))
                    .cloned()
                    .collect::<Vec<_>>();
                changes.extend(
                    before
                        .0
                        .iter()
                        .filter(|(id, _)| step.near.get(id).is_none())
                        .map(|(id, _)| (id.clone(), 0)),
                );
                delta += size(&|| serde_json::to_string(&CardMap(changes.clone())));
                before = step.near.clone();
            }
            let rest = most_without_near(&f);
            delta_most = delta_most.max(rest + delta);
        }
        eprintln!("MB-17 survey price {price}: largest {most} B (need {need_most} B, near over all steps {near_most} B), with near as changes {delta_most} B, slowest {slowest:?}");
    }
}
