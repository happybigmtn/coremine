//! Per-draw liability vectors, their cumulant, and the two-point bound.

use crate::error::MathError;
use crate::fixed::{signed_from_magnitude, Atomic, Fixed, Rounding, SCALE};
use crate::root::{RootGrid, GRID_POINTS};
use crate::transcendental::{exp, ln};
use crate::wide::mul_div_ceil;

/// One outcome of a draw: the house's net gain and its probability weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// The house's net gain on the draw in this outcome (negative when it pays out).
    pub net: Atomic,
    /// The outcome's probability is `weight / denominator` of its [`Law`].
    pub weight: u128,
}

/// Sorts `outcomes` by net and merges outcomes with the same net, summing their weights.
/// Returns the number of distinct nets; the aggregated vector is `outcomes[..count]`.
///
/// # Errors
///
/// [`MathError::Overflow`] if a merged weight overflows.
pub fn aggregate_by_net(outcomes: &mut [Outcome]) -> Result<usize, MathError> {
    outcomes.sort_unstable_by_key(|outcome| outcome.net);
    let mut count: usize = 0;
    for index in 0..outcomes.len() {
        let current = outcomes[index];
        match count.checked_sub(1).map(|last| &mut outcomes[last]) {
            Some(last) if last.net == current.net => {
                last.weight = last
                    .weight
                    .checked_add(current.weight)
                    .ok_or(MathError::Overflow)?;
            }
            Some(_) | None => {
                outcomes[count] = current;
                count += 1;
            }
        }
    }
    Ok(count)
}

/// An exact per-draw law of the house's gain: each outcome has probability
/// `weight / denominator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Law<'a> {
    outcomes: &'a [Outcome],
    denominator: u128,
}

impl<'a> Law<'a> {
    /// A law over `outcomes` whose weights sum exactly to `denominator`.
    ///
    /// # Errors
    ///
    /// [`MathError::EmptyLaw`] for no outcomes, [`MathError::DivisionByZero`] for a zero
    /// denominator, [`MathError::WeightsDoNotSumToDenominator`] otherwise when the weights do
    /// not sum to the denominator.
    pub fn new(outcomes: &'a [Outcome], denominator: u128) -> Result<Self, MathError> {
        if outcomes.is_empty() {
            return Err(MathError::EmptyLaw);
        }
        if denominator == 0 {
            return Err(MathError::DivisionByZero);
        }
        let total = outcomes.iter().try_fold(0_u128, |sum, outcome| {
            sum.checked_add(outcome.weight)
                .ok_or(MathError::WeightsDoNotSumToDenominator)
        })?;
        if total != denominator {
            return Err(MathError::WeightsDoNotSumToDenominator);
        }
        Ok(Self {
            outcomes,
            denominator,
        })
    }

    /// The outcomes, as given.
    #[must_use]
    pub const fn outcomes(&self) -> &'a [Outcome] {
        self.outcomes
    }

    /// The common denominator of the weights.
    #[must_use]
    pub const fn denominator(&self) -> u128 {
        self.denominator
    }

    /// The cumulant `K(r) = ln E[exp(−r·G)]`, rounded up, as a log-sum-exp: every `exp` and
    /// `ln` is rounded up. `rate` is per atomic unit at scale 10¹⁸.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] if `r·g` or the result does not fit.
    pub fn cumulant_up(&self, rate: Fixed) -> Result<Fixed, MathError> {
        self.cumulant_with(|outcome| {
            rate.raw()
                .checked_mul(outcome.net.0)
                .and_then(i128::checked_neg)
                .ok_or(MathError::Overflow)
        })
    }

    /// The cumulant with gains represented at scale 10¹⁸ per atomic unit, for fractional
    /// contractual potentials. Each exponent is rounded up before the log-sum-exp.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] if an exponent or the result does not fit.
    pub fn cumulant_fixed_up(&self, rate: Fixed) -> Result<Fixed, MathError> {
        let negative_rate = rate.raw().checked_neg().ok_or(MathError::Overflow)?;
        self.cumulant_with(|outcome| {
            Fixed::from_raw(negative_rate)
                .mul(Fixed::from_raw(outcome.net.0), Rounding::Up)
                .map(Fixed::raw)
        })
    }

    fn cumulant_with(
        &self,
        exponent: impl Fn(&Outcome) -> Result<i128, MathError>,
    ) -> Result<Fixed, MathError> {
        let mut top = i128::MIN;
        for outcome in self.outcomes.iter().filter(|outcome| outcome.weight > 0) {
            top = top.max(exponent(outcome)?);
        }
        let mut sum: u128 = 0;
        for outcome in self.outcomes.iter().filter(|outcome| outcome.weight > 0) {
            let shifted = exponent(outcome)?
                .checked_sub(top)
                .ok_or(MathError::Overflow)?;
            let factor = exp(Fixed::from_raw(shifted), Rounding::Up)?
                .raw()
                .unsigned_abs();
            let term = mul_div_ceil(outcome.weight, factor, self.denominator)?;
            sum = sum.checked_add(term).ok_or(MathError::Overflow)?;
        }
        let log_sum = ln(
            Fixed::from_raw(signed_from_magnitude(sum, false)?),
            Rounding::Up,
        )?;
        Fixed::from_raw(top).checked_add(log_sum)
    }

    /// [`Law::cumulant_up`] at every point of `grid`.
    ///
    /// # Errors
    ///
    /// As [`Law::cumulant_up`].
    pub fn cumulant_grid_up(&self, grid: &RootGrid) -> Result<[Fixed; GRID_POINTS], MathError> {
        let rates = grid.rates()?;
        let mut values = [Fixed::ZERO; GRID_POINTS];
        for (value, rate) in values.iter_mut().zip(rates) {
            *value = self.cumulant_up(rate)?;
        }
        Ok(values)
    }
}

/// The worst law with a book's exact mean `C` on `[−M, g⁺]` (ECONOMY §3.4, "Books without
/// an exact per-draw law"): the two-point law on `{−M, g⁺}`, which has the largest
/// `E[e^(−rG)]` for every `r` and the largest variance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwoPointBound {
    loss_weight: u128,
    gain_weight: u128,
    max_profit: Atomic,
    max_gain: Atomic,
}

impl TwoPointBound {
    /// The bound for a book with exact mean house gain `mean` (per atomic unit at scale
    /// 10¹⁸), maximum profit `max_profit` (M) and maximum house gain `max_gain` (g⁺).
    ///
    /// # Errors
    ///
    /// [`MathError::MeanOutsideRange`] unless `M ≥ 0`, `g⁺ ≥ 0` and `−M ≤ C ≤ g⁺`;
    /// [`MathError::DivisionByZero`] if `M = g⁺ = 0`; [`MathError::Overflow`] if `M` or `g⁺`
    /// do not fit at scale 10¹⁸.
    pub fn new(mean: Fixed, max_profit: Atomic, max_gain: Atomic) -> Result<Self, MathError> {
        if max_profit.0 < 0 || max_gain.0 < 0 {
            return Err(MathError::MeanOutsideRange);
        }
        let loss = Fixed::from_units(max_profit.0)?;
        let gain = Fixed::from_units(max_gain.0)?;
        let loss_weight = gain.checked_sub(mean)?.raw();
        let gain_weight = mean.checked_add(loss)?.raw();
        if loss_weight < 0 || gain_weight < 0 {
            return Err(MathError::MeanOutsideRange);
        }
        if loss_weight == 0 && gain_weight == 0 {
            return Err(MathError::DivisionByZero);
        }
        Ok(Self {
            loss_weight: loss_weight.unsigned_abs(),
            gain_weight: gain_weight.unsigned_abs(),
            max_profit,
            max_gain,
        })
    }

    /// `ln` of `((g⁺ − C)·e^(rM) + (C + M)·e^(−r·g⁺)) / (g⁺ + M)`, rounded up: the cumulant
    /// of the two-point law, an upper bound on the book's own cumulant.
    ///
    /// # Errors
    ///
    /// As [`Law::cumulant_up`].
    pub fn cumulant_up(&self, rate: Fixed) -> Result<Fixed, MathError> {
        let outcomes = [
            Outcome {
                net: Atomic(-self.max_profit.0),
                weight: self.loss_weight,
            },
            Outcome {
                net: self.max_gain,
                weight: self.gain_weight,
            },
        ];
        let denominator = self
            .loss_weight
            .checked_add(self.gain_weight)
            .ok_or(MathError::Overflow)?;
        Law::new(&outcomes, denominator)?.cumulant_up(rate)
    }

    /// The two-point variance `(g⁺ − C)(C + M)`, in atomic units squared at scale 10¹⁸,
    /// rounded up.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] if it does not fit.
    pub fn variance_up(&self) -> Result<Fixed, MathError> {
        let variance = mul_div_ceil(self.loss_weight, self.gain_weight, SCALE)?;
        signed_from_magnitude(variance, false).map(Fixed::from_raw)
    }
}
