//! The underwater boost's arithmetic (ECONOMY §3.7; D13, D14): the unit value bound Û₅⁺, the
//! posted multiplier and the pro-rata fraction.
//!
//! # The reference algorithm for Û₅⁺
//!
//! `Û₅ = ½ ∫₀^∞ e^(−ρt) μ / (S + μt + S_v·1[t < T]) dt` has the closed form
//!
//! ```text
//! Û₅ = ½ [ g(α₁) − e^(−ρT)·g(α₁ + ρT) + e^(−ρT)·g(α₂ + ρT) ],   g(x) = eˣ·E1(x),
//! α₁ = ρ(S + S_v)/μ,  α₂ = ρS/μ                (the first two terms only when T > 0).
//! ```
//!
//! Every step below is rounded so the result can only move up:
//!
//! 1. ρ is [`RHO`], `ln(1.05)/365` rounded down. Û₅ falls as ρ rises, so the value with
//!    `RHO` bounds the true one from above; everything after is exact interval arithmetic
//!    for that ρ.
//! 2. Each argument x of g is bracketed, at scale 10³⁶ while x < 340 and at 10¹⁸ above.
//!    g decreases, so an upper bound of g reads the bracket's low end and a lower bound its
//!    high end.
//! 3. g is bracketed. For x ≤ 4: `eˣ·(−γ − ln x + Σₖ (−1)^(k+1) xᵏ/(k·k!))`, with ln x
//!    taken at scale 10³⁶ (so a tiny x keeps its relative precision) and the alternating
//!    series summed until a term is at most one raw unit, which then bounds the tail; eˣ
//!    and the series rise with x, ln x falls. For x > 4: the continued fraction of A&S 5.1.22,
//!    `1/(x + 1/(1 + 1/(x + 2/(1 + 2/(x + …)))))`, evaluated from the bottom with
//!    alternating directed rounding; its 65th convergent lies above g and its 64th below.
//!    Above x = 10¹⁸, g < 10⁻¹⁸, so the bracket is [0, 1 raw].
//! 4. The two products with `e^(−ρT)` and the final halving are rounded in the same
//!    direction as the term they produce.
//!
//! The result satisfies `Û₅ ≤ Û₅⁺ ≤ Û₅ + 10⁻⁹`, checked against a 60-digit reference.
//! Two limits are exact: μ = 0 gives 0, and an integrand that is infinite at t = 0 (S = 0
//! with no genesis stake beside it) gives [`UnitValue::Unbounded`]. An argument below
//! 10⁻³⁶ is reported unbounded as well: a valid upper bound, which posts m = 1.

use crate::error::MathError;
use crate::fixed::{Atomic, Fixed, Rounding, SCALE};
use crate::transcendental::{exp, ln};
use crate::wide::{mul_div_ceil, mul_div_floor};

/// ρ = ln(1.05)/365, the daily continuous rate of a 5% yearly discount, rounded down.
pub const RHO: Fixed = Fixed::from_raw(133_671_682_655_978);
/// Euler's γ = 0.5772156649015328606…, rounded down and up.
const GAMMA_DOWN: i128 = 577_215_664_901_532_860;
const GAMMA_UP: i128 = GAMMA_DOWN + 1;
/// The series is used up to x = 4, the continued fraction above.
const SERIES_LIMIT: u128 = 4 * SCALE;
/// Above x = 10¹⁸, g(x) < 10⁻¹⁸.
const NEGLIGIBLE: u128 = SCALE * SCALE;
/// The even convergent of the continued fraction, below g; the next one is above it.
const FRACTION_DEPTH: u32 = 64;
/// The fine scale of a small argument, 10³⁶.
const WORK: u128 = SCALE * SCALE;

/// Û₅⁺: an upper bound of the unit value, or unbounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitValue {
    /// `Û₅ ≤ value ≤ Û₅ + 10⁻⁹`, at scale 10¹⁸.
    Bounded(Fixed),
    /// Û₅ = ∞: the supply is empty with nothing beside it.
    Unbounded,
}

/// What Û₅ is computed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitValueInputs {
    /// S, the activated eligible supply, in atomic units.
    pub supply: Atomic,
    /// `S_v`, the genesis stake, in atomic units.
    pub genesis_stake: Atomic,
    /// μ = `μ̂_slow`, expected C per day, at scale 10¹⁸ per atomic unit.
    pub mu_per_day: Fixed,
    /// `T_sun`, whole days to the sunset (0 once it has passed).
    pub days_to_sunset: u32,
}

/// An argument x of g, bracketed: at scale 10³⁶ while it fits (x below about 340, where
/// the series needs ln x to a relative 10⁻¹⁸ however small x is), else at scale 10¹⁸, or so
/// large that g is below one raw unit.
#[derive(Debug, Clone, Copy)]
enum Argument {
    Fine { low: u128, high: u128 },
    Coarse { low: u128, high: u128 },
    Negligible,
}

fn unsigned(value: i128) -> Result<u128, MathError> {
    u128::try_from(value).map_err(|_| MathError::NegativeValue)
}

fn signed(value: u128) -> Result<i128, MathError> {
    i128::try_from(value).map_err(|_| MathError::Overflow)
}

/// `ρ·units/μ`, bracketed.
fn argument(units: u128, mu: u128) -> Result<Argument, MathError> {
    let numerator = unsigned(RHO.raw())?
        .checked_mul(units)
        .ok_or(MathError::Overflow)?;
    for (scale, fine) in [(WORK, true), (SCALE, false)] {
        let (Ok(low), Ok(high)) = (
            mul_div_floor(numerator, scale, mu),
            mul_div_ceil(numerator, scale, mu),
        ) else {
            continue;
        };
        return Ok(match fine {
            true => Argument::Fine { low, high },
            false if low > NEGLIGIBLE => Argument::Negligible,
            false => Argument::Coarse { low, high },
        });
    }
    Ok(Argument::Negligible)
}

/// `x + ρT`, with `rho_t` at scale 10¹⁸.
fn shifted(x: Argument, rho_t: u128) -> Argument {
    let add = |value: u128, shift: u128| value.checked_add(shift);
    match x {
        Argument::Fine { low, high } => match (
            rho_t.checked_mul(SCALE).and_then(|shift| add(low, shift)),
            rho_t.checked_mul(SCALE).and_then(|shift| add(high, shift)),
        ) {
            (Some(low), Some(high)) => Argument::Fine { low, high },
            (Some(_) | None, _) => Argument::Coarse {
                low: low / SCALE + rho_t,
                high: high.div_ceil(SCALE) + rho_t,
            },
        },
        Argument::Coarse { low, high } => match high.checked_add(rho_t) {
            Some(high) if high <= NEGLIGIBLE => Argument::Coarse {
                low: low + rho_t,
                high,
            },
            Some(_) | None => Argument::Negligible,
        },
        Argument::Negligible => Argument::Negligible,
    }
}

/// `g(x) = eˣ·E1(x)` over the bracket, rounded in `rounding`'s direction (g decreases, so
/// the upper bound reads the low end); `None` for g(0) = ∞.
fn g_bound(x: Argument, rounding: Rounding) -> Result<Option<Fixed>, MathError> {
    let (low, high) = match x {
        Argument::Negligible => {
            return Ok(Some(Fixed::from_raw(match rounding {
                Rounding::Down => 0,
                Rounding::Up => 1,
            })))
        }
        Argument::Fine { low: 0, .. } if rounding == Rounding::Up => return Ok(None),
        Argument::Fine { low, high } => (low, high),
        Argument::Coarse { low, high } => {
            return fraction(
                match rounding {
                    Rounding::Up => low,
                    Rounding::Down => high,
                },
                rounding,
            )
            .map(Some)
        }
    };
    let coarse = match rounding {
        Rounding::Up => low / SCALE,
        Rounding::Down => high.div_ceil(SCALE),
    };
    if coarse <= SERIES_LIMIT {
        series_bound(low, high, rounding).map(Some)
    } else {
        fraction(coarse, rounding).map(Some)
    }
}

/// g above 4 from the continued fraction: the odd convergent above it, the even below.
fn fraction(x: u128, rounding: Rounding) -> Result<Fixed, MathError> {
    let depth = match rounding {
        Rounding::Down => FRACTION_DEPTH,
        Rounding::Up => FRACTION_DEPTH + 1,
    };
    fraction_bound(x, depth, rounding)
}

/// `Σₖ (−1)^(k+1) xᵏ/(k·k!)` for `0 < x ≤ 4`, bounded in `rounding`'s direction. The terms
/// never increase for x ≤ 4, so once a term is at most one raw unit the tail is too.
fn series_sum(x: u128, rounding: Rounding) -> Result<i128, MathError> {
    let (mut high, mut low) = (SCALE, SCALE);
    let mut sum: i128 = 0;
    let mut k: u128 = 1;
    loop {
        high = mul_div_ceil(high, x, SCALE.checked_mul(k).ok_or(MathError::Overflow)?)?;
        low = mul_div_floor(low, x, SCALE.checked_mul(k).ok_or(MathError::Overflow)?)?;
        let (term_high, term_low) = (signed(high.div_ceil(k))?, signed(low / k)?);
        let positive = k % 2 == 1;
        sum += match (positive, rounding) {
            (true, Rounding::Up) => term_high,
            (true, Rounding::Down) => term_low,
            (false, Rounding::Up) => -term_low,
            (false, Rounding::Down) => -term_high,
        };
        if term_high <= 1 {
            return Ok(match rounding {
                Rounding::Up => sum + 1,
                Rounding::Down => sum - 1,
            });
        }
        k += 1;
    }
}

/// `eˣ·E1(x)` for x ≤ 4 in `[low, high]` at scale 10³⁶, from the power series of E1:
/// `eˣ·(−γ − ln x + Σ(x))`. eˣ and Σ rise with x and ln x is taken at 10³⁶, so the upper
/// bound reads eˣ and Σ at the high end and ln x at the low end, and the lower bound the
/// reverse.
fn series_bound(low: u128, high: u128, rounding: Rounding) -> Result<Fixed, MathError> {
    let opposite = match rounding {
        Rounding::Down => Rounding::Up,
        Rounding::Up => Rounding::Down,
    };
    let (gamma, rising, logged) = match rounding {
        Rounding::Down => (GAMMA_UP, low / SCALE, high),
        Rounding::Up => (GAMMA_DOWN, high.div_ceil(SCALE), low),
    };
    let ln_x = ln(Fixed::from_raw(signed(logged)?), opposite)?.raw()
        - ln(Fixed::from_raw(signed(WORK)?), rounding)?.raw();
    let sum = series_sum(rising, rounding)?;
    let e1 = Fixed::from_raw((-gamma - ln_x + sum).max(0));
    exp(Fixed::from_raw(signed(rising)?), rounding)?.mul(e1, rounding)
}

/// The `depth`-th convergent of `1/(x + 1/(1 + 1/(x + 2/(1 + 2/(x + …)))))`, evaluated from
/// the bottom. Level k has numerator `max(1, ⌊k/2⌋)` and denominator x (k odd) or 1 (k
/// even); each level falls as the one below it rises, so the rounding alternates and the
/// top level is rounded in `rounding`'s direction.
fn fraction_bound(x: u128, depth: u32, rounding: Rounding) -> Result<Fixed, MathError> {
    let mut tail: u128 = 0;
    for level in (1..=depth).rev() {
        let numerator = u128::from((level / 2).max(1)) * SCALE;
        let base = if level % 2 == 1 { x } else { SCALE };
        let denominator = base.checked_add(tail).ok_or(MathError::Overflow)?;
        let same = level % 2 == 1;
        tail = match (rounding, same) {
            (Rounding::Up, true) | (Rounding::Down, false) => {
                mul_div_ceil(numerator, SCALE, denominator)?
            }
            (Rounding::Down, true) | (Rounding::Up, false) => {
                mul_div_floor(numerator, SCALE, denominator)?
            }
        };
    }
    signed(tail).map(Fixed::from_raw)
}

/// Û₅⁺ for `inputs` (see the module documentation for the algorithm).
///
/// # Errors
///
/// [`MathError::NegativeValue`] if S, `S_v` or μ is negative; [`MathError::Overflow`] if
/// S + `S_v` does not fit.
pub fn unit_value_up(inputs: UnitValueInputs) -> Result<UnitValue, MathError> {
    let supply = unsigned(inputs.supply.0)?;
    let stake = unsigned(inputs.genesis_stake.0)?;
    let mu = unsigned(inputs.mu_per_day.raw())?;
    if mu == 0 {
        return Ok(UnitValue::Bounded(Fixed::ZERO));
    }
    let days = inputs.days_to_sunset;
    let rho_t = unsigned(RHO.raw())? * u128::from(days);
    let decay = Fixed::from_raw(-signed(rho_t)?);
    let tail_arg = shifted(argument(supply, mu)?, rho_t);
    let Some(tail) = g_bound(tail_arg, Rounding::Up)? else {
        return Ok(UnitValue::Unbounded);
    };
    let mut total = exp(decay, Rounding::Up)?.mul(tail, Rounding::Up)?;
    if days > 0 {
        let with_stake = supply.checked_add(stake).ok_or(MathError::Overflow)?;
        let alpha = argument(with_stake, mu)?;
        let Some(head) = g_bound(alpha, Rounding::Up)? else {
            return Ok(UnitValue::Unbounded);
        };
        let after = g_bound(shifted(alpha, rho_t), Rounding::Down)?.unwrap_or(Fixed::ZERO);
        let after = exp(decay, Rounding::Down)?.mul(after, Rounding::Down)?;
        total = total.checked_add(head)?.checked_sub(after)?;
    }
    let half = total.raw().max(0).unsigned_abs().div_ceil(2);
    Ok(UnitValue::Bounded(Fixed::from_raw(signed(half)?)))
}

/// Whether `j/100 ≤ 1.10·1.01^k`, compared as exact fractions: `j·100^k ≤ 110·101^k`.
/// From k = 13 the right side exceeds 1.25, so every j up to 125 qualifies.
fn within_growth(j: u16, k: u32) -> bool {
    if k >= 13 {
        return true;
    }
    let left = u128::from(j) * 100_u128.pow(k);
    let right = 110 * 101_u128.pow(k);
    left <= right
}

/// The multiplier an underwater close posts, in hundredths: the largest j in 100 ..= 125
/// with `j/100 ≤ 1.10·1.01^k` and `j·Û₅⁺ ≤ 90`, or 100 if none qualifies (ECONOMY §3.7,
/// D13). A close that is not underwater posts 100 without calling this.
#[must_use]
pub fn posted_multiplier(unit_value: UnitValue, k: u32) -> u16 {
    let UnitValue::Bounded(unit_value) = unit_value else {
        return 100;
    };
    let ceiling = 90 * SCALE;
    (100..=125)
        .rev()
        .find(|&j| {
            let cost = unit_value
                .raw()
                .unsigned_abs()
                .saturating_mul(u128::from(j));
            within_growth(j, k) && cost <= ceiling
        })
        .unwrap_or(100)
}

/// `f = min(1, room/requested)` rounded down to 10⁻¹⁸, and 1 when nothing is requested
/// (ECONOMY §3.7, D14). Both amounts are in the same unit.
///
/// # Errors
///
/// [`MathError::Overflow`] if `room·10¹⁸` overflows the 256-bit quotient (never for
/// `room ≤ requested`).
pub fn pro_rata(room: u128, requested: u128) -> Result<Fixed, MathError> {
    if room >= requested {
        return Ok(Fixed::ONE);
    }
    let fraction = mul_div_floor(room, SCALE, requested)?;
    signed(fraction).map(Fixed::from_raw)
}
