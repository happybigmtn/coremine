//! The hourly model inputs of ECONOMY §3.3 (decisions D01–D03, D25): the averages behind μ̂,
//! `μ̂_slow` and v̂, the 720-hour ring of cumulants behind `R_W`, the buffer B* and its
//! smoothing into B, and the 2,160-hour accepted-C history the Stalled band reads (§10).
//!
//! The projection feeds this from its own events, so replay rebuilds it exactly: `accepted`
//! adds the book's frozen C to the open hour and keeps the book's capped risk under its draw
//! key until its draw; `settled` (the draw) adds the draw's risk; `voided` (no draw) takes the
//! C back out. Books that share a draw key are one draw: a draw of one book keeps its exact
//! law, a draw of several the two-point bound of their summed range and mean (§3.4).
//! `hour_closed` closes the open hour, and every hour skipped before it as an empty hour.
//! Nothing here reads a realized result, so wash play cannot move the buffer.
//!
//! Every value is an integer at scale 10¹⁸ per cent (`edge-math`), rounded toward a larger
//! buffer: e7, e90, p, μ̂ and `μ̂_slow` down; w, v̂, every cumulant and B* up; `R_W` down.
use crate::economy::{
    journal::{ledger::DomainError, model::GENESIS_BUFFER},
    quote::{
        carry::{CarryLaw, CarryModel},
        types::{DrawLaw, Moments, QuoteTerms},
    },
    ratio::Ratio,
    register::{whole, RegisterAmounts, EDGE1_REGISTER},
    units::{AtomicPerChip, BookId, Cents, DrawKey, Scaled, Tranche},
    wide::{ModelMoney, Variance},
};
use edge_math::{
    mul_div_ceil, mul_div_floor, Atomic, Fixed, Law, MathError, Outcome, RootGrid, Rounding,
    TwoPointBound, D_168, D_2160, D_720, GRID_POINTS, L, SCALE,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// The `R_W` window: the last 720 hours (30 days).
pub const WINDOW_HOURS: usize = 720;
/// A lower B* waits out every higher B* of the last 168 hours (7 days) before B decays.
pub const NOTICE_HOURS: u64 = 168;
/// The accepted-C history of the Stalled band: the last 2,160 hours (90 days).
pub const ACTIVITY_HOURS: usize = 2_160;
/// The Stalled band's short activity window: the last 168 hours.
pub const WEEK_HOURS: usize = 168;
/// The head age past which a queue can be Stalled: 30 days.
pub const STALL_AGE_HOURS: u64 = 720;
/// EDGE-1's minimum buffer, 25,000 CHIP.
pub const MIN_BUFFER: ModelMoney = GENESIS_BUFFER;

const ATOMIC_PER_CHIP: u128 = 100;
const HOURS_PER_DAY: i128 = 24;

/// The declared number of atomic units per CHIP for the computational model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ModelScale(u128);

impl Default for ModelScale {
    fn default() -> Self {
        Self(ATOMIC_PER_CHIP)
    }
}

fn local_scale(scale: &ModelScale) -> bool {
    *scale == ModelScale::default()
}

const fn edge1_minimum_buffer() -> u64 {
    whole(EDGE1_REGISTER.minimum_buffer)
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if passes a reference
const fn is_edge1_minimum_buffer(amount: &u64) -> bool {
    *amount == edge1_minimum_buffer()
}

impl From<MathError> for DomainError {
    fn from(error: MathError) -> Self {
        Self::ModelArithmetic(error)
    }
}

fn rates(scale: ModelScale) -> Result<[Fixed; GRID_POINTS], DomainError> {
    Ok(RootGrid::new(scale.0)?.rates()?)
}

/// A Lightning round uses its actual frozen potential-adjusted law, never the generic
/// mean-zero cash bound. Invalid or unavailable carry arithmetic fails closed.
fn carry_law(terms: &QuoteTerms) -> Result<Option<CarryLaw>, DomainError> {
    terms
        .redeemed_carry()
        .map(|carry| {
            let model = CarryModel::embedded().ok_or(DomainError::CarryModelUnavailable)?;
            Ok(model.risk_law(carry, terms.stake)?)
        })
        .transpose()
}

fn checked_add(a: i128, b: i128) -> Result<i128, DomainError> {
    a.checked_add(b).ok_or(DomainError::Overflow)
}

fn magnitude(raw: i128) -> Result<u128, DomainError> {
    u128::try_from(raw).map_err(|_| DomainError::ModelArithmetic(MathError::NegativeValue))
}

fn signed(raw: u128) -> Result<i128, DomainError> {
    i128::try_from(raw).map_err(|_| DomainError::Overflow)
}

/// `value` in cents at scale 10¹⁸, rounded in `rounding`'s direction.
pub(crate) fn scaled(value: Ratio, rounding: Rounding) -> Result<i128, DomainError> {
    let numer = Fixed::from_raw(value.numer());
    let denom = Fixed::from_raw(value.denom());
    Ok(numer.div(denom, rounding)?.raw())
}

/// `d·x`, rounded in `rounding`'s direction.
fn decayed(decay: Fixed, x: i128, rounding: Rounding) -> Result<i128, DomainError> {
    Ok(Fixed::from_raw(x).mul(decay, rounding)?.raw())
}

/// `d·average + (1 − d)·input`, each product rounded in `rounding`'s direction.
fn ewma(decay: Fixed, average: i128, input: i128, rounding: Rounding) -> Result<i128, DomainError> {
    let weight = Fixed::ONE.checked_sub(decay)?;
    let fresh = Fixed::from_raw(input).mul(weight, rounding)?.raw();
    checked_add(decayed(decay, average, rounding)?, fresh)
}

/// The variance and the cumulant on the root grid that one draw adds to its hour.
/// The law is capped: the house never loses more than the books' max profit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawRisk {
    /// Variance of the house gain, cents² at scale 10¹⁸, rounded up.
    pub variance: i128,
    /// `K(r_j) = ln E[exp(−r_j·G)]` for `j = 0 … 80`, at scale 10¹⁸, rounded up.
    pub cumulant: Vec<i128>,
}

impl DrawRisk {
    /// The risk of a book: its exact law when the quote carries one within the max profit,
    /// otherwise the two-point bound on `[−M, g⁺]` with mean C (D25), `g⁺` counting every
    /// contingent stake the price covers. An unpriced book uses mean 0, which dominates every
    /// law on the same range with a non-negative house edge.
    ///
    /// # Errors
    ///
    /// [`DomainError::ModelArithmetic`] if the bound cannot be formed (C outside the range)
    /// or a value overflows.
    pub fn of_terms(terms: &QuoteTerms) -> Result<Self, DomainError> {
        Self::at_scale(terms, ModelScale::default())
    }

    fn at_scale(terms: &QuoteTerms, scale: ModelScale) -> Result<Self, DomainError> {
        if let Some(law) = carry_law(terms)? {
            let cumulant = rates(scale)?
                .into_iter()
                .map(|rate| Ok(law.cumulant_up(rate)?.raw()))
                .collect::<Result<Vec<_>, DomainError>>()?;
            return Ok(Self {
                variance: law.variance.raw(),
                cumulant,
            });
        }
        let range = BookRange::of_terms(terms)?;
        if let Moments::Exact { law, variance, .. } = &terms.moments {
            if let Some(risk) = exact(law, terms.max_profit, variance.value(), &rates(scale)?) {
                return Ok(risk);
            }
        }
        range.bound(scale)
    }

    /// `self − other`, term by term.
    fn difference(&self, other: &Self) -> Result<Self, DomainError> {
        let less = |a: i128, b: i128| a.checked_sub(b).ok_or(DomainError::Overflow);
        let mut cumulant = Vec::with_capacity(GRID_POINTS);
        for (a, b) in self.cumulant.iter().zip(&other.cumulant) {
            cumulant.push(less(*a, *b)?);
        }
        Ok(Self {
            variance: less(self.variance, other.variance)?,
            cumulant,
        })
    }
}

/// The range and mean of a book's house gain, or of a draw's summed books: mean C at scale
/// 10¹⁸ (0 when unpriced), max profit M and max gain `g⁺` in cents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct BookRange {
    mean: i128,
    max_profit: i128,
    gain: i128,
}

impl BookRange {
    fn of_terms(terms: &QuoteTerms) -> Result<Self, DomainError> {
        if let Some(law) = carry_law(terms)? {
            let low = law
                .outcomes
                .iter()
                .map(|o| o.net.0)
                .min()
                .ok_or(MathError::EmptyLaw)?;
            let high = law
                .outcomes
                .iter()
                .map(|o| o.net.0)
                .max()
                .ok_or(MathError::EmptyLaw)?;
            let scale = i128::try_from(SCALE).map_err(|_| DomainError::Overflow)?;
            return Ok(Self {
                mean: law.mean.raw(),
                max_profit: low
                    .div_euclid(scale)
                    .checked_neg()
                    .ok_or(DomainError::Overflow)?
                    .max(0),
                gain: checked_add(
                    high.div_euclid(scale),
                    i128::from(high.rem_euclid(scale) != 0),
                )?
                .max(0),
            });
        }
        let mean = terms
            .pricing
            .cost()
            .map_or(Ok(0), |cost| scaled(cost, Rounding::Down))?;
        let gain = [terms.stake, terms.max_contingent_stake, terms.fees]
            .into_iter()
            .try_fold(0_i128, |sum, part| checked_add(sum, i128::from(part.0)))?;
        let range = Self {
            mean,
            max_profit: i128::from(terms.max_profit.0),
            gain,
        };
        range.two_point()?;
        Ok(range)
    }

    fn two_point(self) -> Result<TwoPointBound, DomainError> {
        Ok(TwoPointBound::new(
            Fixed::from_raw(self.mean),
            Atomic(self.max_profit),
            Atomic(self.gain),
        )?)
    }

    fn plus(self, other: Self) -> Result<Self, DomainError> {
        Ok(Self {
            mean: checked_add(self.mean, other.mean)?,
            max_profit: checked_add(self.max_profit, other.max_profit)?,
            gain: checked_add(self.gain, other.gain)?,
        })
    }

    /// The two-point bound on `[−M, g⁺]` with this mean (ECONOMY §3.4).
    fn bound(self, scale: ModelScale) -> Result<DrawRisk, DomainError> {
        let bound = self.two_point()?;
        let mut cumulant = Vec::with_capacity(GRID_POINTS);
        for rate in rates(scale)? {
            cumulant.push(bound.cumulant_up(rate)?.raw());
        }
        Ok(DrawRisk {
            variance: bound.variance_up()?.raw(),
            cumulant,
        })
    }
}

/// An accepted book not yet drawn: its draw and its own risk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OpenBook {
    draw: DrawKey,
    risk: DrawRisk,
    range: BookRange,
}

/// A draw with a book still open: how many are open, and the books drawn so far as one draw.
/// Each `settled` adds the risk of the drawn books together less what the draw already
/// added, so a draw's hours sum to the risk of all its books as one draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OpenDraw {
    open: usize,
    drawn: usize,
    range: BookRange,
    added: DrawRisk,
}

impl OpenDraw {
    fn new() -> Self {
        Self {
            open: 0,
            drawn: 0,
            range: BookRange::default(),
            added: DrawRisk {
                variance: 0,
                cumulant: vec![0; GRID_POINTS],
            },
        }
    }

    /// The draw after `book` is drawn, and the risk that adds to the open hour.
    fn draw(&self, book: &OpenBook, scale: ModelScale) -> Result<(Self, DrawRisk), DomainError> {
        let range = self.range.plus(book.range)?;
        let total = if self.drawn == 0 {
            book.risk.clone()
        } else {
            range.bound(scale)?
        };
        let added = total.difference(&self.added)?;
        let next = Self {
            open: self.open.saturating_sub(1),
            drawn: self.drawn.saturating_add(1),
            range,
            added: total,
        };
        Ok((next, added))
    }
}

fn lcm(a: u128, b: u128) -> Option<u128> {
    let (mut x, mut y) = (a, b);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    (a / x.max(1)).checked_mul(b)
}

/// The law of the house gain `−net` with weights over one common denominator, or `None`
/// when the denominators' least common multiple or a weight does not fit `u128`.
pub(crate) fn house_law(law: &DrawLaw) -> Option<(Vec<Outcome>, u128)> {
    let mut denominator: u128 = 1;
    for point in &law.points {
        denominator = lcm(denominator, u128::try_from(point.probability.denom()).ok()?)?;
    }
    let mut outcomes = Vec::with_capacity(law.points.len());
    for point in &law.points {
        let numer = u128::try_from(point.probability.numer()).ok()?;
        let denom = u128::try_from(point.probability.denom()).ok()?;
        outcomes.push(Outcome {
            net: Atomic(-i128::from(point.net.0)),
            weight: numer.checked_mul(denominator / denom)?,
        });
    }
    Some((outcomes, denominator))
}

/// The exact law's risk, or `None` when the law exceeds the max profit or does not fit the
/// fixed-point law (the caller then falls back to the two-point bound).
fn exact(
    law: &DrawLaw,
    max_profit: Cents,
    variance: Ratio,
    rates: &[Fixed; GRID_POINTS],
) -> Option<DrawRisk> {
    if law.points.iter().any(|point| point.net > max_profit) {
        return None;
    }
    let (outcomes, denominator) = house_law(law)?;
    let law = Law::new(&outcomes, denominator).ok()?;
    let mut cumulant = Vec::with_capacity(GRID_POINTS);
    for rate in rates {
        cumulant.push(law.cumulant_up(*rate).ok()?.raw());
    }
    Some(DrawRisk {
        variance: scaled(variance, Rounding::Up).ok()?,
        cumulant,
    })
}

/// What the open hour has gathered so far.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HourInputs {
    /// `c_h`: Σ frozen C of the books accepted (and not voided) in the hour, rounded down.
    pub cost: i128,
    /// `v_h`: Σ variance of the draws drawn in the hour.
    pub variance: Variance,
    /// `K_h(r_j)`: Σ cumulants of the draws drawn in the hour.
    pub cumulant: Vec<i128>,
}

impl Default for HourInputs {
    fn default() -> Self {
        Self {
            cost: 0,
            variance: Variance::ZERO,
            cumulant: vec![0; GRID_POINTS],
        }
    }
}

/// The buffer's asymmetric smoothing (ECONOMY §3.3 "Smoothing"; D03):
/// `B_h = max(the largest B* of hours h − 167 … h, ⌊d_720·B_{h−1}⌋)`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BufferSmoothing {
    /// The B* that can still be the 168-hour maximum, decreasing from the front.
    stars: VecDeque<(Tranche, ModelMoney)>,
}

impl BufferSmoothing {
    /// B at the end of `hour`, given that hour's B* and the previous B.
    ///
    /// # Errors
    ///
    /// Overflow if the decayed buffer does not fit.
    pub fn step(
        &mut self,
        hour: Tranche,
        star: ModelMoney,
        previous: ModelMoney,
    ) -> Result<ModelMoney, DomainError> {
        while self.stars.back().is_some_and(|(_, held)| *held <= star) {
            self.stars.pop_back();
        }
        self.stars.push_back((hour, star));
        while self
            .stars
            .front()
            .is_some_and(|(at, _)| at.0.saturating_add(NOTICE_HOURS) <= hour.0)
        {
            self.stars.pop_front();
        }
        let held = self.stars.front().map_or(star, |(_, held)| *held);
        let decayed = previous.mul_div_u128_floor(magnitude(D_720.raw())?, SCALE)?;
        Ok(held.max(decayed))
    }
}

/// The published values of one hour end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HourOutputs {
    pub mu_hat: Scaled,
    pub mu_slow: Scaled,
    pub v_hat: Variance,
    /// `R_W` per declared atomic unit at scale 10¹⁸ (cents for the local economy).
    pub root: Scaled,
    pub star: ModelMoney,
    pub buffer: ModelMoney,
}

/// Accepted C in the Stalled band's two windows, at scale 10¹⁸ per cent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activity {
    /// C accepted in the last 168 hours.
    pub week: i128,
    /// C accepted in the last 2,160 hours.
    pub quarter: i128,
}

impl Activity {
    /// Whether the 7-day activity is below half of its 90-day level (7/90 of the quarter):
    /// `180·week < 7·quarter`.
    ///
    /// # Errors
    ///
    /// Overflow in the products.
    pub fn stalled(self) -> Result<bool, DomainError> {
        let week = self.week.checked_mul(180).ok_or(DomainError::Overflow)?;
        let level = self.quarter.checked_mul(7).ok_or(DomainError::Overflow)?;
        Ok(week < level)
    }
}

/// A change to the inputs one book event makes, computed before any write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InputUpdate {
    book: BookId,
    pending: HourInputs,
    /// The book while it stays open; `None` removes it.
    open: Option<OpenBook>,
    /// The book's draw while a book on it stays open; `None` removes it.
    draw: (DrawKey, Option<OpenDraw>),
}

/// The hourly model inputs and their windows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInputs {
    /// Omitted at the local cent scale so existing checkpoint identities stay stable.
    #[serde(default, skip_serializing_if = "local_scale")]
    atomic_scale: ModelScale,
    /// `B_min` in whole units of the register's currency (ECONOMY §3.3); omitted when it is
    /// EDGE-1's, so existing checkpoint identities stay stable.
    #[serde(
        default = "edge1_minimum_buffer",
        skip_serializing_if = "is_edge1_minimum_buffer"
    )]
    minimum_buffer: u64,
    /// The draw and capped risk of every accepted book not yet drawn.
    open: BTreeMap<BookId, OpenBook>,
    /// Every draw with a book not yet drawn or voided.
    draws: BTreeMap<DrawKey, OpenDraw>,
    /// The open hour's inputs.
    pending: HourInputs,
    /// `n_h`: hour ends closed since genesis.
    hours: u64,
    e7: i128,
    e90: i128,
    p: i128,
    w: Variance,
    /// `d_168^n` and `d_2160^n`, running products rounded down.
    power_168: i128,
    power_2160: i128,
    /// `K_h` of each of the last 720 hours, oldest first, and their sum.
    ring: VecDeque<Vec<i128>>,
    window: Vec<i128>,
    /// `c_h` of each of the last 2,160 hours, oldest first.
    activity: VecDeque<i128>,
    smoothing: BufferSmoothing,
}

impl Default for ModelInputs {
    fn default() -> Self {
        Self {
            atomic_scale: ModelScale::default(),
            minimum_buffer: edge1_minimum_buffer(),
            open: BTreeMap::new(),
            draws: BTreeMap::new(),
            pending: HourInputs::default(),
            hours: 0,
            e7: 0,
            e90: 0,
            p: 0,
            w: Variance::ZERO,
            power_168: Fixed::ONE.raw(),
            power_2160: Fixed::ONE.raw(),
            ring: VecDeque::new(),
            window: vec![0; GRID_POINTS],
            activity: VecDeque::new(),
            smoothing: BufferSmoothing::default(),
        }
    }
}

impl ModelInputs {
    pub(crate) fn check_unit(&self, unit: AtomicPerChip) -> Result<(), DomainError> {
        if self.atomic_scale.0 != u128::from(unit.get()) {
            return Err(DomainError::ModelUnitMismatch {
                policy_unit: unit.get(),
                model_unit: self.atomic_scale.0,
            });
        }
        Ok(())
    }

    /// The inputs of a ledger at a policy unit (positive, representing every genesis model
    /// constant) that applies `register`'s `B_min`.
    pub(crate) fn for_register(unit: AtomicPerChip, register: &RegisterAmounts) -> Self {
        Self {
            atomic_scale: ModelScale(u128::from(unit.get())),
            minimum_buffer: whole(register.minimum_buffer),
            ..Self::default()
        }
    }

    /// A computational reference at a declared atomic scale (ticket 40). Existing economy
    /// commands continue to use cents. Values passed to [`Self::close_inputs`] are already
    /// in this scale; outputs are computed here, never rescaled after rounding.
    ///
    /// # Errors
    ///
    /// Zero scale or an unrepresentable minimum buffer.
    pub fn at_atomic_scale(atomic_per_chip: u128) -> Result<Self, DomainError> {
        RootGrid::new(atomic_per_chip)?;
        minimum_buffer(ModelScale(atomic_per_chip), edge1_minimum_buffer())?;
        Ok(Self {
            atomic_scale: ModelScale(atomic_per_chip),
            ..Self::default()
        })
    }

    /// Closes exactly the next computational hour from externally gathered, frozen inputs.
    /// `Cents` is the local ledger's storage wrapper; here its integer holds the declared
    /// scale's atomic units. This does not change an `Economy` or write a journal event.
    ///
    /// # Errors
    ///
    /// Out-of-order hours, malformed cumulant vectors, negative variance/buffer or overflow.
    /// Refusal leaves this model unchanged.
    pub fn close_inputs(
        &mut self,
        hour: Tranche,
        inputs: HourInputs,
        buffer: ModelMoney,
    ) -> Result<HourOutputs, DomainError> {
        self.check_inputs(hour, &inputs)?;
        let mut next = self.clone();
        let output = next.end_hour(hour, inputs, buffer)?;
        *self = next;
        Ok(output)
    }

    fn check_inputs(&self, hour: Tranche, inputs: &HourInputs) -> Result<(), DomainError> {
        if hour.0 != self.hours {
            return Err(DomainError::HourOutOfOrder {
                last: self.hours.checked_sub(1).map(Tranche),
                got: hour,
            });
        }
        if inputs.cumulant.len() != GRID_POINTS {
            return Err(DomainError::DerivedMismatch {
                event: "hour_inputs",
                field: "cumulant_count",
                expected: GRID_POINTS.to_string(),
                got: inputs.cumulant.len().to_string(),
            });
        }

        Ok(())
    }

    /// The open hour's inputs so far.
    #[must_use]
    pub fn pending(&self) -> &HourInputs {
        &self.pending
    }

    /// Accepted C in the Stalled band's windows, the last closed hour included.
    ///
    /// # Errors
    ///
    /// Overflow in the sums.
    pub fn activity(&self) -> Result<Activity, DomainError> {
        let mut activity = Activity {
            week: 0,
            quarter: 0,
        };
        for (age, cost) in self.activity.iter().rev().enumerate() {
            activity.quarter = checked_add(activity.quarter, *cost)?;
            if age < WEEK_HOURS {
                activity.week = checked_add(activity.week, *cost)?;
            }
        }
        Ok(activity)
    }

    /// C accepted in the open hour and the `closed` hours before it, at scale 10¹⁸ per cent.
    ///
    /// # Errors
    ///
    /// Overflow in the sum.
    pub fn accepted_c(&self, closed: usize) -> Result<i128, DomainError> {
        self.activity
            .iter()
            .rev()
            .take(closed)
            .try_fold(self.pending.cost, |total, cost| checked_add(total, *cost))
    }

    /// `accepted`: the book's C joins the open hour; its risk waits for its draw.
    pub(crate) fn on_accept(
        &self,
        book: BookId,
        draw: &DrawKey,
        terms: &QuoteTerms,
    ) -> Result<InputUpdate, DomainError> {
        let mut pending = self.pending.clone();
        if let Some(cost) = terms.pricing.cost() {
            pending.cost = checked_add(pending.cost, scaled(cost, Rounding::Down)?)?;
        }
        let mut state = self.draws.get(draw).cloned().unwrap_or_else(OpenDraw::new);
        state.open = state.open.checked_add(1).ok_or(DomainError::Overflow)?;
        Ok(InputUpdate {
            book,
            pending,
            open: Some(OpenBook {
                draw: draw.clone(),
                risk: DrawRisk::at_scale(terms, self.atomic_scale)?,
                range: BookRange::of_terms(terms)?,
            }),
            draw: (draw.clone(), Some(state)),
        })
    }

    /// `settled`: the book's draw is drawn in the open hour, jointly with the books of the
    /// same draw drawn before it.
    pub(crate) fn on_draw(&self, book: BookId) -> Result<InputUpdate, DomainError> {
        let open = self.open.get(&book).ok_or(DomainError::UnknownBook(book))?;
        let state = self
            .draws
            .get(&open.draw)
            .ok_or(DomainError::UnknownBook(book))?;
        let (state, added) = state.draw(open, self.atomic_scale)?;
        let mut pending = self.pending.clone();
        pending.variance = pending.variance.checked_apply_delta(added.variance)?;
        for (sum, value) in pending.cumulant.iter_mut().zip(&added.cumulant) {
            *sum = checked_add(*sum, *value)?;
        }
        let state = (state.open > 0).then_some(state);
        Ok(InputUpdate {
            book,
            pending,
            open: None,
            draw: (open.draw.clone(), state),
        })
    }

    /// `voided`: the book never reaches chance, so its C leaves the open hour and it leaves
    /// its draw.
    pub(crate) fn on_void(
        &self,
        book: BookId,
        cost: Option<Ratio>,
    ) -> Result<InputUpdate, DomainError> {
        let open = self.open.get(&book).ok_or(DomainError::UnknownBook(book))?;
        let mut pending = self.pending.clone();
        if let Some(cost) = cost {
            pending.cost = pending
                .cost
                .checked_sub(scaled(cost, Rounding::Down)?)
                .ok_or(DomainError::Overflow)?;
        }
        let mut state = self
            .draws
            .get(&open.draw)
            .cloned()
            .ok_or(DomainError::UnknownBook(book))?;
        state.open = state.open.saturating_sub(1);
        let state = (state.open > 0).then_some(state);
        Ok(InputUpdate {
            book,
            pending,
            open: None,
            draw: (open.draw.clone(), state),
        })
    }

    pub(crate) fn apply(&mut self, update: InputUpdate) {
        self.pending = update.pending;
        match update.open {
            Some(book) => {
                self.open.insert(update.book, book);
            }
            None => {
                self.open.remove(&update.book);
            }
        }
        let (key, draw) = update.draw;
        match draw {
            Some(draw) => {
                self.draws.insert(key, draw);
            }
            None => {
                self.draws.remove(&key);
            }
        }
    }

    /// The inputs after closing `hour` (and every hour after `last` before it, empty), with
    /// the buffer moved on from `buffer`.
    pub(crate) fn closed(
        &self,
        last: Option<Tranche>,
        hour: Tranche,
        buffer: ModelMoney,
    ) -> Result<(Self, HourOutputs), DomainError> {
        let mut next = self.clone();
        let mut buffer = buffer;
        let first = last.map_or(hour.0, |last| last.0.saturating_add(1));
        for skipped in first..hour.0 {
            buffer = next
                .end_hour(Tranche(skipped), HourInputs::default(), buffer)?
                .buffer;
        }
        let pending = std::mem::take(&mut next.pending);
        let outputs = next.end_hour(hour, pending, buffer)?;
        Ok((next, outputs))
    }

    fn end_hour(
        &mut self,
        hour: Tranche,
        inputs: HourInputs,
        buffer: ModelMoney,
    ) -> Result<HourOutputs, DomainError> {
        self.average(&inputs)?;
        self.roll(inputs)?;
        let mu_hat = self.mu_hourly()?.checked_mul(HOURS_PER_DAY);
        let mu_hat = magnitude(mu_hat.ok_or(DomainError::Overflow)?)?;
        let daily = |raw: i128| -> Result<u128, DomainError> {
            magnitude(
                raw.checked_mul(HOURS_PER_DAY)
                    .ok_or(DomainError::Overflow)?,
            )
        };
        let mu_slow = daily(self.p)?;
        let v_hat = self.w.checked_mul_u64(24)?;
        let window: [Fixed; GRID_POINTS] =
            core::array::from_fn(|j| Fixed::from_raw(self.window[j]));
        let root = magnitude(
            RootGrid::new(self.atomic_scale.0)?
                .interpolate_root(&window)?
                .raw(),
        )?;
        let star = buffer_star(
            root,
            mu_hat,
            v_hat,
            minimum_buffer(self.atomic_scale, self.minimum_buffer)?,
        )?;
        Ok(HourOutputs {
            mu_hat: Scaled(mu_hat),
            mu_slow: Scaled(mu_slow),
            v_hat,
            root: Scaled(root),
            star,
            buffer: self.smoothing.step(hour, star, buffer)?,
        })
    }

    /// e7, e90, p and w, and the running powers.
    fn average(&mut self, inputs: &HourInputs) -> Result<(), DomainError> {
        self.hours = self.hours.checked_add(1).ok_or(DomainError::Overflow)?;
        self.power_168 = decayed(D_168, self.power_168, Rounding::Down)?;
        self.power_2160 = decayed(D_2160, self.power_2160, Rounding::Down)?;
        self.e7 = ewma(D_168, self.e7, inputs.cost, Rounding::Down)?;
        self.e90 = ewma(D_2160, self.e90, inputs.cost, Rounding::Down)?;
        self.p = self.e7.max(decayed(D_720, self.p, Rounding::Down)?);
        let decay = magnitude(D_168.raw())?;
        let held = self.w.mul_div_u128_ceil(decay, SCALE)?;
        let fresh = inputs.variance.mul_div_u128_ceil(SCALE - decay, SCALE)?;
        self.w = held.checked_add(fresh)?;
        Ok(())
    }

    /// Pushes the hour into the cumulant ring and the activity history.
    fn roll(&mut self, inputs: HourInputs) -> Result<(), DomainError> {
        for (sum, value) in self.window.iter_mut().zip(&inputs.cumulant) {
            *sum = checked_add(*sum, *value)?;
        }
        self.ring.push_back(inputs.cumulant);
        if self.ring.len() > WINDOW_HOURS {
            if let Some(old) = self.ring.pop_front() {
                for (sum, value) in self.window.iter_mut().zip(old) {
                    *sum = sum.checked_sub(value).ok_or(DomainError::Overflow)?;
                }
            }
        }
        self.activity.push_back(inputs.cost);
        if self.activity.len() > ACTIVITY_HOURS {
            self.activity.pop_front();
        }
        Ok(())
    }

    /// `max(0, min(e7, e90·(1 − d_168^n)/(1 − d_2160^n)))` per hour, rounded down.
    fn mu_hourly(&self) -> Result<i128, DomainError> {
        if self.e7 <= 0 || self.e90 <= 0 {
            return Ok(0);
        }
        let one = Fixed::ONE.raw();
        let corrected = mul_div_floor(
            magnitude(self.e90)?,
            magnitude(one - self.power_168)?,
            magnitude(one - self.power_2160)?,
        )?;
        Ok(self.e7.min(signed(corrected)?))
    }
}

/// `B* = max(25,000, ⌈L/R_W⌉, ⌈v̂·L/(2μ̂)⌉)`, a term with a zero divisor being 0.
fn buffer_star(
    root: u128,
    mu_hat: u128,
    v_hat: Variance,
    minimum: ModelMoney,
) -> Result<ModelMoney, DomainError> {
    let log_factor = magnitude(L.raw())?;
    let tail = if root == 0 {
        ModelMoney::ZERO
    } else {
        ModelMoney::from_u128(mul_div_ceil(log_factor, 1, root)?)
    };
    let variance = if mu_hat == 0 {
        ModelMoney::ZERO
    } else {
        // ceil(N/(2μ)) = ceil(ceil(N/μ)/2), without forming an overflowing 2μ.
        let ratio = v_hat
            .mul_div_u128_ceil(log_factor, mu_hat)?
            .mul_div_u128_ceil(1, 2)?
            .mul_div_u128_ceil(1, SCALE)?;
        ModelMoney(ratio.0)
    };
    Ok(minimum.max(tail.max(variance)))
}

fn minimum_buffer(scale: ModelScale, whole_units: u64) -> Result<ModelMoney, DomainError> {
    Ok(ModelMoney::from_u128(scale.0).checked_mul_u64(whole_units)?)
}
