//! The band arithmetic behind [`project`](super::project): exact convolution in fixed point,
//! seeded path sampling over the exact law, and the normal approximation's checkpoint walk.
//! Integer arithmetic only, so a band is reproducible on every platform.
use crate::economy::{quote::types::DrawLaw, ratio::Ratio};
use std::collections::BTreeMap;

/// The fixed-point scale of probabilities: 2⁶³.
pub(super) const SCALE: u128 = 1 << 63;

/// `p` at [`SCALE`], rounded down (a 256-bit product, so any denominator works).
pub(super) fn to_fixed(probability: Ratio) -> Option<u128> {
    let numer = u128::try_from(probability.numer()).ok()?;
    let denom = u128::try_from(probability.denom()).ok()?;
    edge_math::mul_div_floor(numer, SCALE, denom).ok()
}

/// A fixed-point probability as an exact ratio.
pub(super) fn fixed_ratio(raw: u128) -> Option<Ratio> {
    Ratio::new(i128::try_from(raw).ok()?, i128::try_from(SCALE).ok()?).ok()
}

/// The 5th, 50th and 95th percentile at one checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Quantiles {
    pub run: u32,
    pub p05: i64,
    pub p50: i64,
    pub p95: i64,
}

/// The exact method's result: quantiles at each checkpoint and the final law's mass.
pub(super) struct Exact {
    pub quantiles: Vec<Quantiles>,
    pub states: usize,
    /// Mass lost to rounding down, at [`SCALE`]: every reported probability is at most
    /// this much below its exact value.
    pub lost: u128,
    pub ahead: u128,
    pub behind: u128,
}

/// Limits of the exact method.
pub(super) struct ExactLimits {
    pub max_states: usize,
    pub max_transitions: u64,
}

/// The first net whose cumulative mass reaches `per_mille` thousandths.
fn exact_percentile(states: &BTreeMap<i64, u128>, per_mille: u128) -> i64 {
    let threshold = SCALE / 1000 * per_mille;
    let mut cumulative = 0_u128;
    for (&net, &mass) in states {
        cumulative += mass;
        if cumulative >= threshold {
            return net;
        }
    }
    states.keys().next_back().copied().unwrap_or(0)
}

/// The cumulative law of `runs` independent rounds by repeated convolution, every product
/// rounded down; `None` when it would leave `limits` or an `i64` net.
pub(super) fn exact(
    law: &DrawLaw,
    runs: u32,
    checkpoints: &[u32],
    limits: &ExactLimits,
) -> Option<Exact> {
    // n independent rounds of a law with two or more outcomes reach at least n + 1 nets.
    if law.points.len() > 1 && runs as usize >= limits.max_states {
        return None;
    }
    let steps: Vec<(i64, u128)> = law
        .points
        .iter()
        .map(|point| Some((point.net.0, to_fixed(point.probability)?)))
        .collect::<Option<_>>()?;
    let mut states: BTreeMap<i64, u128> = BTreeMap::from([(0, SCALE)]);
    let mut transitions = 0_u64;
    let mut quantiles = Vec::with_capacity(checkpoints.len());
    let mut next_checkpoint = checkpoints.iter().peekable();
    for run in 1..=runs {
        let mut next: BTreeMap<i64, u128> = BTreeMap::new();
        for (&net, &mass) in &states {
            for &(step, probability) in &steps {
                // Both factors are at most 2⁶³, so the product fits in u128.
                let weight = mass * probability / SCALE;
                if weight > 0 {
                    *next.entry(net.checked_add(step)?).or_default() += weight;
                }
            }
            transitions += steps.len() as u64;
            if next.len() > limits.max_states || transitions > limits.max_transitions {
                return None;
            }
        }
        states = next;
        if next_checkpoint.peek() == Some(&&run) {
            next_checkpoint.next();
            quantiles.push(Quantiles {
                run,
                p05: exact_percentile(&states, 50),
                p50: exact_percentile(&states, 500),
                p95: exact_percentile(&states, 950),
            });
        }
    }
    let total: u128 = states.values().sum();
    Some(Exact {
        quantiles,
        states: states.len(),
        lost: SCALE - total,
        ahead: states.range(1..).map(|(_, &m)| m).sum(),
        behind: states.range(..0).map(|(_, &m)| m).sum(),
    })
}

/// SplitMix64: a small deterministic generator for sampling (not economic entropy).
pub(super) struct SplitMix(u64);

impl SplitMix {
    pub(super) const fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(super) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// The law as cumulative thresholds at [`SCALE`] (the last one absorbs rounding): a
/// uniform 63-bit draw below `threshold` and at or above the previous one gives `net`.
fn thresholds(law: &DrawLaw) -> Option<Vec<(u64, i64)>> {
    let mut cumulative = 0_u128;
    let mut out = Vec::with_capacity(law.points.len());
    for point in &law.points {
        cumulative = (cumulative + to_fixed(point.probability)?).min(SCALE);
        out.push((u64::try_from(cumulative).ok()?, point.net.0));
    }
    if let Some(last) = out.last_mut() {
        last.0 = u64::try_from(SCALE).ok()?;
    }
    Some(out)
}

/// Sampled paths: cumulative nets at each checkpoint, final nets and peak-to-trough
/// drawdowns, one entry per path.
pub(super) struct Simulation {
    pub at_checkpoints: Vec<Vec<i64>>,
    pub finals: Vec<i64>,
    pub drawdowns: Vec<i64>,
}

/// `paths` independent Runs of `runs` rounds drawn from `law`.
pub(super) fn simulate(
    law: &DrawLaw,
    runs: u32,
    paths: u32,
    rng: &mut SplitMix,
    checkpoints: &[u32],
) -> Option<Simulation> {
    let table = thresholds(law)?;
    let mut at_checkpoints: Vec<Vec<i64>> =
        vec![Vec::with_capacity(paths as usize); checkpoints.len()];
    let mut finals = Vec::with_capacity(paths as usize);
    let mut drawdowns = Vec::with_capacity(paths as usize);
    for _ in 0..paths {
        let (mut net, mut peak, mut drawdown) = (0_i64, 0_i64, 0_i64);
        let mut index = 0;
        for run in 1..=runs {
            let draw = rng.next() >> 1;
            let at = table.partition_point(|(threshold, _)| *threshold <= draw);
            let outcome = table.get(at).or(table.last()).map_or(0, |t| t.1);
            net = net.checked_add(outcome)?;
            peak = peak.max(net);
            drawdown = drawdown.max(peak - net);
            if checkpoints.get(index) == Some(&run) {
                at_checkpoints[index].push(net);
                index += 1;
            }
        }
        finals.push(net);
        drawdowns.push(drawdown);
    }
    Some(Simulation {
        at_checkpoints,
        finals,
        drawdowns,
    })
}

/// The `per_mille` empirical quantile (sorts `values`).
pub(super) fn pick(values: &mut [i64], per_mille: usize) -> i64 {
    values.sort_unstable();
    let at = (values.len() * per_mille / 1000).min(values.len().saturating_sub(1));
    values.get(at).copied().unwrap_or(0)
}

/// One standard normal draw at scale 2³², by the Irwin–Hall sum of twelve uniforms
/// (mean 6, variance 1), in integers.
fn standard_normal_fixed(rng: &mut SplitMix) -> i128 {
    let sum: i128 = (0..12).map(|_| i128::from(rng.next() >> 32)).sum();
    sum - 6 * (1 << 32)
}

/// Peak-to-trough drawdowns of `paths` Gaussian walks with the Run's per-round mean and
/// variance, observed only at `checkpoints` (the normal approximation's drawdown).
/// `sigma_at(k)` is √(k · variance) in cents.
pub(super) fn gaussian_drawdowns(
    mean_per_run: Ratio,
    sigma_for: impl Fn(u32) -> Option<i64>,
    checkpoints: &[u32],
    paths: u32,
    rng: &mut SplitMix,
) -> Option<Vec<i64>> {
    const UNIT: i128 = 1 << 32;
    let mut increments = Vec::with_capacity(checkpoints.len());
    let mut previous = 0_u32;
    for &run in checkpoints {
        let steps = run - previous;
        previous = run;
        let mean = mean_per_run
            .checked_mul(Ratio::integer(i128::from(steps) * UNIT))
            .ok()?
            .floor();
        increments.push((mean, i128::from(sigma_for(steps)?)));
    }
    let mut drawdowns = Vec::with_capacity(paths as usize);
    for _ in 0..paths {
        let (mut net, mut peak, mut drawdown) = (0_i128, 0_i128, 0_i128);
        for &(mean, sigma) in &increments {
            net =
                net.checked_add(mean.checked_add(sigma.checked_mul(standard_normal_fixed(rng))?)?)?;
            peak = peak.max(net);
            drawdown = drawdown.max(peak - net);
        }
        drawdowns.push(i64::try_from(drawdown / UNIT).ok()?);
    }
    Some(drawdowns)
}
