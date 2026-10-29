//! Lightning Blackjack's carry contract (ECONOMY §14 "Lightning Blackjack fix"; ticket 34).
//!
//! The model `lightning-blackjack-carry-v2-reshuffle`
//! (`research/economics/models/lightning_blackjack_v2.json`) values a carry of multiplier m
//! and limit L (the fee of the round that earned it) at h(m)·L, and gives, per carry, the
//! exact joint law of a round's base net, winning units, base profit and next carry. This
//! module reads both exactly, at scale 10¹⁸, from the JSON's rational strings:
//!
//! - the payable `⌈h(m)·L⌉` that the daily close excludes from X while the carry is open or
//!   pending redemption;
//! - the carry's exposure `2·m·L` for A3 and A4: the most a winning double, or two winning
//!   split hands, can add at m on L;
//! - a round's house law of the potential-adjusted gain for A5 and A6: minus the player's round
//!   net (fee included, the boost paid on the eligible part A = min(Main, L)) and minus
//!   h(next)·Main + h(m)·L. Each probability is floored to 10⁻¹⁸ and the remainder goes to the
//!   house's worst outcome, h(next) is rounded up and h(m) down, and each gain is floored to
//!   10⁻¹⁸ cents for admission (whole cents for the conservative support bound): every
//!   rounding moves toward refusal.
use crate::economy::{
    hash::Digest,
    quote::{registry::RegistryError, types::Carry},
    units::{CarryMultiplier, Cents},
};
use edge_math::{Atomic, Fixed, Law, MathError, Outcome, Rounding};
use serde_json::Value;
use std::{cmp::Ordering, collections::BTreeMap, sync::OnceLock};

/// The carry's life: it is forfeited at the 7th daily close after its fee round (ECONOMY §13).
pub const CARRY_LIFE_EPOCHS: u32 = 7;
/// The scale of h(m) and of every probability weight: 10¹⁸.
pub const SCALE: u128 = 1_000_000_000_000_000_000;
const SCALE_I128: i128 = 1_000_000_000_000_000_000;

/// A carry the model cannot price, or arithmetic that leaves its integer types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CarryError {
    #[error("{0:?} is not a carry multiplier of the model")]
    UnknownMultiplier(CarryMultiplier),
    #[error("carry arithmetic overflowed")]
    Overflow,
}

/// h(m)·10¹⁸ rounded down and up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Potential {
    down: u128,
    up: u128,
}

/// One row of a carry's law: base net, winning units and base profit per Main (net and profit
/// doubled to stay integral), the next carry and the probability floored to 10⁻¹⁸.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GainRow {
    two_net: i64,
    wins: i64,
    two_base: i64,
    next: CarryMultiplier,
    weight: u128,
}

/// The v2 carry model: h(m) and the per-carry round laws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarryModel {
    potentials: BTreeMap<CarryMultiplier, Potential>,
    laws: BTreeMap<CarryMultiplier, Vec<GainRow>>,
    digest: Digest,
}

/// The low 32 bits of `value`.
fn low(value: u64) -> u32 {
    u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX)
}

/// A non-negative integer of any size, as little-endian base-2³² limbs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Big(Vec<u32>);

impl Big {
    fn parse(digits: &str) -> Option<Self> {
        if digits.is_empty() {
            return None;
        }
        let mut out = Self::default();
        for digit in digits.chars() {
            out.mul_add(10, digit.to_digit(10)?);
        }
        Some(out)
    }

    fn mul_add(&mut self, factor: u32, addend: u32) {
        let mut carry = u64::from(addend);
        for limb in &mut self.0 {
            let value = u64::from(*limb) * u64::from(factor) + carry;
            *limb = low(value);
            carry = value >> 32;
        }
        if carry > 0 {
            self.0.push(low(carry));
        }
    }

    fn times(&self, factor: u128) -> Self {
        let part = |shift: u32| {
            u32::try_from((factor >> shift) & u128::from(u32::MAX)).unwrap_or(u32::MAX)
        };
        let parts = [part(0), part(32), part(64), part(96)];
        let mut out = vec![0_u32; self.0.len() + parts.len() + 1];
        for (i, a) in self.0.iter().enumerate() {
            let mut carry = 0_u64;
            for (j, b) in parts.iter().enumerate() {
                let value = u64::from(out[i + j]) + u64::from(*a) * u64::from(*b) + carry;
                out[i + j] = low(value);
                carry = value >> 32;
            }
            let mut k = i + parts.len();
            while carry > 0 {
                let value = u64::from(out[k]) + carry;
                out[k] = low(value);
                carry = value >> 32;
                k += 1;
            }
        }
        Self(out)
    }

    fn compare(&self, other: &Self) -> Ordering {
        let significant = |limbs: &[u32]| {
            limbs
                .iter()
                .rposition(|limb| *limb != 0)
                .map_or(0, |i| i + 1)
        };
        let (a, b) = (
            &self.0[..significant(&self.0)],
            &other.0[..significant(&other.0)],
        );
        a.len()
            .cmp(&b.len())
            .then_with(|| a.iter().rev().cmp(b.iter().rev()))
    }
}

/// `⌊value·10¹⁸⌋` and whether it is exact, for a non-negative rational `"n"` or `"n/d"`
/// whose scaled quotient is below 2¹⁰⁰. Larger values are not representable here.
fn scaled_floor(text: &str) -> Option<(u128, bool)> {
    let (numerator, denominator) = text.split_once('/').unwrap_or((text, "1"));
    let mut scaled = Big::parse(numerator)?;
    for _ in 0..2 {
        scaled.mul_add(1_000_000_000, 0);
    }
    let denominator = Big::parse(denominator)?;
    if denominator.compare(&Big::default()) == Ordering::Equal {
        return None;
    }
    if denominator.times(1 << 100).compare(&scaled) != Ordering::Greater {
        return None;
    }
    let mut quotient = 0_u128;
    for bit in (0..100).rev() {
        let trial = quotient | (1 << bit);
        if denominator.times(trial).compare(&scaled) != Ordering::Greater {
            quotient = trial;
        }
    }
    let exact = denominator.times(quotient).compare(&scaled) == Ordering::Equal;
    Some((quotient, exact))
}

fn malformed(field: &'static str) -> RegistryError {
    RegistryError::Field {
        context: "lightning_blackjack_v2".into(),
        field,
    }
}

fn exact_text<'v>(value: &'v Value, field: &'static str) -> Result<&'v str, RegistryError> {
    value
        .get("exact")
        .and_then(Value::as_str)
        .ok_or_else(|| malformed(field))
}

fn multiplier(key: &str, field: &'static str) -> Result<CarryMultiplier, RegistryError> {
    key.parse()
        .map(CarryMultiplier)
        .map_err(|_| malformed(field))
}

fn parse_potentials(aware: &Value) -> Result<BTreeMap<CarryMultiplier, Potential>, RegistryError> {
    const FIELD: &str = "multiplier_aware.continuation_value";
    let values = aware
        .get("continuation_value")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed(FIELD))?;
    let mut out = BTreeMap::new();
    for (key, value) in values {
        let (down, exact) =
            scaled_floor(exact_text(value, FIELD)?).ok_or_else(|| malformed(FIELD))?;
        let up = if exact { down } else { down + 1 };
        out.insert(multiplier(key, FIELD)?, Potential { down, up });
    }
    Ok(out)
}

fn parse_row(row: &Value) -> Option<GainRow> {
    let cells = row.as_array().filter(|cells| cells.len() == 5)?;
    let next = u8::try_from(cells[3].as_u64()?).ok()?;
    Some(GainRow {
        two_net: cells[0].as_i64()?,
        wins: cells[1].as_i64()?,
        two_base: cells[2].as_i64()?,
        next: CarryMultiplier(next),
        weight: scaled_floor(cells[4].as_str()?)?.0,
    })
}

fn parse_laws(aware: &Value) -> Result<BTreeMap<CarryMultiplier, Vec<GainRow>>, RegistryError> {
    const FIELD: &str = "multiplier_aware.potential_adjusted_gain.by_carry";
    let by_carry = aware
        .get("potential_adjusted_gain")
        .and_then(|gain| gain.get("by_carry"))
        .and_then(Value::as_object)
        .ok_or_else(|| malformed(FIELD))?;
    let mut out = BTreeMap::new();
    for (key, rows) in by_carry {
        let rows = rows
            .as_array()
            .ok_or_else(|| malformed(FIELD))?
            .iter()
            .map(parse_row)
            .collect::<Option<Vec<_>>>()
            .filter(|rows| rows.iter().map(|row| row.weight).sum::<u128>() <= SCALE)
            .ok_or_else(|| malformed(FIELD))?;
        out.insert(multiplier(key, FIELD)?, rows);
    }
    Ok(out)
}

impl CarryModel {
    /// The immutable compiled carry law, shared by journal replay. Parsing a broken model
    /// fails closed; no event may invent its own continuation value.
    pub(crate) fn embedded() -> Option<&'static Self> {
        static MODEL: OnceLock<Option<CarryModel>> = OnceLock::new();
        MODEL
            .get_or_init(|| {
                let model = serde_json::from_str(include_str!(
                    "../../../research/economics/models/lightning_blackjack_v2.json"
                ))
                .ok()?;
                Self::parse(&model).ok()
            })
            .as_ref()
    }

    /// Reads the model JSON exactly.
    ///
    /// # Errors
    ///
    /// A missing or malformed field, a value that is not a non-negative rational, a law whose
    /// floored weights exceed 1, or a next carry the model does not value.
    pub fn parse(model: &Value) -> Result<Self, RegistryError> {
        let aware = model
            .get("multiplier_aware")
            .ok_or_else(|| malformed("multiplier_aware"))?;
        let potentials = parse_potentials(aware)?;
        let laws = parse_laws(aware)?;
        let valued = |m: &CarryMultiplier| potentials.contains_key(m);
        let complete = laws.keys().all(valued)
            && potentials.keys().all(|m| laws.contains_key(m))
            && laws.values().flatten().all(|row| valued(&row.next));
        if !complete
            || !valued(&CarryMultiplier(1))
            || potentials.keys().any(|m| m.0 > 25 || m.0 == 0)
        {
            return Err(malformed("by_carry"));
        }
        Ok(Self {
            potentials,
            laws,
            digest: Digest::of_json(model)?,
        })
    }

    /// The digest of the model JSON, part of every Lightning Blackjack law hash.
    #[must_use]
    pub fn digest(&self) -> Digest {
        self.digest
    }

    /// Whether `multiplier` is a carry a round can earn (an offered multiplier above 1).
    #[must_use]
    pub fn offers(&self, multiplier: CarryMultiplier) -> bool {
        multiplier.0 > 1 && self.potentials.contains_key(&multiplier)
    }

    fn potential(&self, multiplier: CarryMultiplier) -> Result<Potential, CarryError> {
        self.potentials
            .get(&multiplier)
            .copied()
            .ok_or(CarryError::UnknownMultiplier(multiplier))
    }

    /// The payable `⌈h(m)·L⌉` an open carry holds back from X (zero without a carry).
    ///
    /// # Errors
    ///
    /// A multiplier the model does not value, or overflow.
    pub fn payable(&self, carry: Carry) -> Result<Cents, CarryError> {
        let up = self.potential(carry.multiplier)?.up;
        let limit = u128::try_from(carry.limit.0).map_err(|_| CarryError::Overflow)?;
        let scaled = up.checked_mul(limit).ok_or(CarryError::Overflow)?;
        let cents = scaled.div_ceil(SCALE);
        i64::try_from(cents)
            .map(Cents)
            .map_err(|_| CarryError::Overflow)
    }

    /// The carry's exposure `2·m·L` (zero without a carry).
    ///
    /// # Errors
    ///
    /// Overflow.
    pub fn exposure(carry: Carry) -> Result<Cents, CarryError> {
        if !carry.is_held() {
            return Ok(Cents::ZERO);
        }
        carry
            .limit
            .0
            .checked_mul(2 * i64::from(carry.multiplier.0))
            .map(Cents)
            .ok_or(CarryError::Overflow)
    }

    /// Additional pre-admission reserve for every successor of a mandatory-fee round.
    /// At Main ≤ L, every successor limit is ≤ L and every offered multiplier is ≤ 25.
    /// This covers the largest split/double exposure 2·25·L throughout the chain.
    ///
    /// # Errors
    ///
    /// Overflow of the reserve in cents.
    pub fn chain_reserve(limit: Cents) -> Result<Cents, CarryError> {
        limit
            .0
            .checked_mul(50)
            .map(Cents)
            .ok_or(CarryError::Overflow)
    }

    /// All carry states reachable from a fee round, including the unboosted state.
    pub fn multipliers(&self) -> impl Iterator<Item = CarryMultiplier> + '_ {
        self.potentials.keys().copied()
    }

    /// Shared directed moments and law for admission and the drawn-hour buffer.
    pub(crate) fn risk_law(&self, carry: Carry, main: Cents) -> Result<CarryLaw, CarryError> {
        let outcomes = self.house_law_fixed(carry, main)?;
        let moments = || -> Result<(Fixed, Fixed), MathError> {
            let mut mean = Fixed::ZERO;
            for outcome in &outcomes {
                let weight = Fixed::from_raw(
                    i128::try_from(outcome.weight).map_err(|_| MathError::Overflow)?,
                );
                let gain = Fixed::from_raw(outcome.net.0);
                mean = mean.checked_add(weight.mul(gain, Rounding::Down)?)?;
            }
            // Each h endpoint differs from its exact rational by less than one raw
            // quantum; multiplication contributes Main + L, and the final floor < 1.
            let width = i128::from(main.0).abs() + i128::from(carry.limit.0).abs() + 1;
            let second = second_moment_up(&outcomes, width)?;
            // A lower positive mean gives a lower mean². For a non-positive mean,
            // subtract zero so the result still bounds variance from above.
            let positive = mean.max(Fixed::ZERO);
            let variance = second.checked_sub(positive.mul(positive, Rounding::Down)?)?;
            Ok((mean, variance))
        };
        let (mean, variance) = moments().map_err(|_| CarryError::Overflow)?;
        Ok(CarryLaw {
            outcomes,
            mean,
            variance,
        })
    }

    /// The house law of the potential-adjusted gain of one round with Main `main` redeeming
    /// `carry`: outcomes in cents whose weights sum to 10¹⁸.
    ///
    /// # Errors
    ///
    /// A carry the model does not value, or overflow.
    pub fn house_law(&self, carry: Carry, main: Cents) -> Result<Vec<Outcome>, CarryError> {
        let mut law = self.house_law_fixed(carry, main)?;
        for outcome in &mut law {
            outcome.net.0 = outcome.net.0.div_euclid(SCALE_I128);
        }
        Ok(law)
    }

    /// As `house_law`, with gain at scale 10¹⁸ per cent, rounded toward refusal. Keeping
    /// subcent potential avoids imposing a fictitious whole-cent cost on every outcome.
    ///
    /// # Errors
    ///
    /// A carry the model does not value, or arithmetic overflow.
    pub fn house_law_fixed(&self, carry: Carry, main: Cents) -> Result<Vec<Outcome>, CarryError> {
        let rows = self
            .laws
            .get(&carry.multiplier)
            .ok_or(CarryError::UnknownMultiplier(carry.multiplier))?;
        let released = self.potential(carry.multiplier)?.down;
        let round = Round {
            main: i128::from(main.0),
            eligible: i128::from(main.0.min(carry.limit.0)),
            limit: i128::from(carry.limit.0),
            multiplier: i128::from(carry.multiplier.0),
            released: i128::try_from(released).map_err(|_| CarryError::Overflow)?,
        };
        let mut outcomes = Vec::with_capacity(rows.len() + 1);
        for row in rows {
            let charged =
                i128::try_from(self.potential(row.next)?.up).map_err(|_| CarryError::Overflow)?;
            outcomes.push(Outcome {
                net: Atomic(round.house_gain(row, charged).ok_or(CarryError::Overflow)?),
                weight: row.weight,
            });
        }
        let assigned: u128 = outcomes.iter().map(|outcome| outcome.weight).sum();
        let worst = outcomes
            .iter()
            .map(|outcome| outcome.net)
            .min()
            .ok_or(CarryError::UnknownMultiplier(carry.multiplier))?;
        outcomes.push(Outcome {
            net: worst,
            weight: SCALE - assigned,
        });
        Ok(outcomes)
    }
}

/// True row gain is in [adverse gain, adverse gain + width]. Floor probabilities
/// account for their own squared intervals; their residual can belong to any row.
/// This bounds the exact rational second moment, independently of stochastic ordering.
fn second_moment_up(outcomes: &[Outcome], width: i128) -> Result<Fixed, MathError> {
    let (residual, rows) = outcomes.split_last().ok_or(MathError::NegativeValue)?;
    let mut second = Fixed::ZERO;
    let mut largest = Fixed::ZERO;
    for row in rows {
        let upper = row.net.0.checked_add(width).ok_or(MathError::Overflow)?;
        let magnitude = row
            .net
            .0
            .checked_abs()
            .ok_or(MathError::Overflow)?
            .max(upper.checked_abs().ok_or(MathError::Overflow)?);
        let endpoint = Fixed::from_raw(magnitude);
        let square = endpoint.mul(endpoint, Rounding::Up)?;
        largest = largest.max(square);
        let weight = Fixed::from_raw(i128::try_from(row.weight).map_err(|_| MathError::Overflow)?);
        second = second.checked_add(weight.mul(square, Rounding::Up)?)?;
    }
    let remainder =
        Fixed::from_raw(i128::try_from(residual.weight).map_err(|_| MathError::Overflow)?);
    second.checked_add(remainder.mul(largest, Rounding::Up)?)
}

/// One actual frozen carry/stake law, at 10¹⁸ subcents, used by both admission and buffer.
pub(crate) struct CarryLaw {
    pub outcomes: Vec<Outcome>,
    pub mean: Fixed,
    pub variance: Fixed,
}

impl CarryLaw {
    pub fn cumulant_up(&self, rate: Fixed) -> Result<Fixed, MathError> {
        Law::new(&self.outcomes, SCALE)?.cumulant_fixed_up(rate)
    }
}

/// One round's stakes and the potential its carry releases, in cents (h at 10¹⁸).
struct Round {
    main: i128,
    eligible: i128,
    limit: i128,
    multiplier: i128,
    released: i128,
}

impl Round {
    /// The house's potential-adjusted gain in one row, floored to 10⁻¹⁸ cents:
    /// `⌊−(net·S + [m > 1]·(m·W − B)·A − S + h(next)·S − h(m)·L)⌋`.
    fn house_gain(&self, row: &GainRow, charged: i128) -> Option<i128> {
        let boost = if self.multiplier > 1 {
            (2 * self.multiplier * i128::from(row.wins) - i128::from(row.two_base))
                .checked_mul(self.eligible)?
        } else {
            0
        };
        let cash_twice = i128::from(row.two_net)
            .checked_mul(self.main)?
            .checked_add(boost)?
            .checked_sub(2 * self.main)?;
        let potential = charged
            .checked_mul(self.main)?
            .checked_sub(self.released.checked_mul(self.limit)?)?;
        let player = cash_twice
            .checked_mul(SCALE_I128)?
            .checked_add(potential.checked_mul(2)?)?;
        player.checked_neg().map(|gain| gain.div_euclid(2))
    }
}
