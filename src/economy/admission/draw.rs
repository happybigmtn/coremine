//! The draw-level risk of A5 and A6 (ECONOMY §3.4 "Deterministic evaluation", "Books without
//! an exact per-draw law"): the members of a draw are every open book on its draw key plus
//! the candidate.
//!
//! - A draw of one book uses the book's exact law when its quote carries one.
//! - A draw of several books uses their exact joint law when re-quoting all their legs as one
//!   book prices them on one shared space (uncapped books of one game on one table state);
//!   otherwise the two-point bound on `[−ΣM, Σg⁺]` with mean ΣC, as the buffer does (D98).
//! - A book with no exact law uses the two-point bound with its exact C or, when unpriced, its
//!   §4 estimate as the mean (D25); a Mega Ball book whose quote reports no certified bound
//!   (several cards whose shared cap can bind) is refused at A6 (D71, ticket 24).
//!
//! A pending Craps contract is a member of its draw key with its whole-life law frozen at
//! acceptance, the simulator's treatment (decision D103). A Lightning Blackjack round, alone on
//! its draw, uses the potential-adjusted gain of the carry it redeems (ECONOMY §14).
use crate::economy::{
    admission::carry,
    journal::{
        buffer::{house_law, scaled},
        ledger::LedgerState,
    },
    quote::{
        types::{Leg, Moments, MomentsGap, Pricing, QuoteRequest, QuoteTerms},
        QuoteService,
    },
    ratio::Ratio,
    units::DrawKey,
};
use edge_math::{Atomic, Fixed, Law, Outcome, Rounding, TwoPointBound};

/// The mean, variance and certificate cumulant of the house gain on one draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DrawRisk {
    /// Mean house gain, per cent at scale 10¹⁸, rounded down.
    pub mean: Fixed,
    /// Variance of the house gain, cents² at scale 10¹⁸, rounded up.
    pub variance: Fixed,
    /// `log E[exp(−r·G)]` at the certificate rate, rounded up.
    pub cumulant: Fixed,
}

/// The range and mean of a book's house gain.
#[derive(Clone, Copy, Debug, Default)]
struct Range {
    mean: i128,
    max_profit: i128,
    gain: i128,
}

impl Range {
    fn plus(self, other: Self) -> Option<Self> {
        Some(Self {
            mean: self.mean.checked_add(other.mean)?,
            max_profit: self.max_profit.checked_add(other.max_profit)?,
            gain: self.gain.checked_add(other.gain)?,
        })
    }

    fn risk(self, rate: Fixed) -> Option<DrawRisk> {
        let bound = TwoPointBound::new(
            Fixed::from_raw(self.mean),
            Atomic(self.max_profit),
            Atomic(self.gain),
        )
        .ok()?;
        Some(DrawRisk {
            mean: Fixed::from_raw(self.mean),
            variance: bound.variance_up().ok()?,
            cumulant: bound.cumulant_up(rate).ok()?,
        })
    }
}

/// A book's mean house gain: its exact C, or for an unpriced book the §4 estimate, each
/// leg's own C or `stake × edge` of its law row (0 when the row states none).
fn mean_gain(terms: &QuoteTerms, quotes: &QuoteService) -> Option<Ratio> {
    if let Pricing::Exact { cost } = terms.pricing {
        return Some(cost);
    }
    let mut mean = Ratio::ZERO;
    for leg in &terms.legs {
        let edge = quotes.registry().row(&leg.law).and_then(|row| row.edge);
        let cost = match (leg.cost, edge) {
            (Some(cost), _) => cost,
            (None, Some(edge)) => edge.checked_mul(leg.stake.ratio()).ok()?,
            (None, None) => Ratio::ZERO,
        };
        mean = mean.checked_add(cost).ok()?;
    }
    Some(mean)
}

fn range(terms: &QuoteTerms, quotes: &QuoteService) -> Option<Range> {
    if terms.redeemed_carry().is_some() {
        return carry_range(terms, quotes);
    }
    let mean = scaled(mean_gain(terms, quotes)?, Rounding::Down).ok()?;
    let gain = [terms.stake, terms.max_contingent_stake, terms.fees]
        .into_iter()
        .try_fold(0_i128, |sum, part| sum.checked_add(i128::from(part.0)))?;
    Some(Range {
        mean,
        max_profit: i128::from(terms.max_profit.0),
        gain,
    })
}

/// A carry round's potential-adjusted support and mean, for the conservative shared-draw
/// bound. Summing the supports is safe even when different carries induce different play.
fn carry_range(terms: &QuoteTerms, quotes: &QuoteService) -> Option<Range> {
    let carry = terms.redeemed_carry()?;
    let law = quotes
        .registry()
        .lightning_carry()
        .house_law(carry, terms.stake)
        .ok()?;
    let mut mean = 0_i128;
    for outcome in &law {
        let weight = i128::try_from(outcome.weight).ok()?;
        mean = mean.checked_add(outcome.net.0.checked_mul(weight)?)?;
    }
    let low = law.iter().map(|outcome| outcome.net.0).min()?;
    let high = law.iter().map(|outcome| outcome.net.0).max()?;
    Some(Range {
        mean,
        max_profit: low.checked_neg()?.max(0),
        gain: high.max(0),
    })
}

/// The exact risk of a law the quote carries.
fn exact(moments: &Moments, rate: Fixed) -> Option<DrawRisk> {
    let Moments::Exact {
        law,
        mean_house_gain,
        variance,
    } = moments
    else {
        return None;
    };
    let (outcomes, denominator): (Vec<Outcome>, u128) = house_law(law)?;
    let cumulant = Law::new(&outcomes, denominator)
        .ok()?
        .cumulant_up(rate)
        .ok()?;
    Some(DrawRisk {
        mean: Fixed::from_raw(scaled(*mean_house_gain, Rounding::Down).ok()?),
        variance: Fixed::from_raw(scaled(variance.value(), Rounding::Up).ok()?),
        cumulant,
    })
}

/// One book alone on its draw.
fn single(terms: &QuoteTerms, quotes: &QuoteService, rate: Fixed) -> Option<DrawRisk> {
    if terms.redeemed_carry().is_some() {
        return carry::risk(terms, quotes, rate);
    }
    if let Moments::Unavailable {
        reason: MomentsGap::MultiCardBoundOpen,
    } = terms.moments
    {
        return None;
    }
    exact(&terms.moments, rate).or_else(|| range(terms, quotes)?.risk(rate))
}

/// The exact joint law of several books, when their legs re-quote as one uncapped book of one
/// game on one table state.
fn joint(books: &[&QuoteTerms], quotes: &QuoteService, rate: Fixed) -> Option<DrawRisk> {
    let first = books.first()?;
    let table = QuoteRequest::from_terms(first).ok()?.table;
    let mut legs: Vec<Leg> = Vec::new();
    for terms in books {
        let request = QuoteRequest::from_terms(terms).ok()?;
        let comparable = terms.game == first.game
            && request.table == table
            && terms.payout_policy.round_cap.is_none();
        if !comparable {
            return None;
        }
        legs.extend(request.legs);
    }
    let request = QuoteRequest {
        game: first.game,
        legs,
        table,
    };
    exact(&quotes.quote(&request).ok()?.terms.moments, rate)
}

/// The risk of the draw `draw` with `candidate` added, or `None` when it cannot be bounded
/// (a Mega Ball book whose shared cap can bind, or arithmetic that leaves its integer types):
/// A6 refuses.
pub(super) fn draw_risk(
    state: &LedgerState,
    quotes: &QuoteService,
    candidate: &QuoteTerms,
    draw: &DrawKey,
    rate: Fixed,
) -> Option<DrawRisk> {
    if let Moments::Unavailable {
        reason: MomentsGap::MultiCardBoundOpen,
    } = candidate.moments
    {
        return None;
    }
    let mut books: Vec<&QuoteTerms> = state
        .exposure
        .members(draw)
        .map(|book| &book.terms)
        .collect();
    if books.is_empty() {
        return if candidate.redeemed_carry().is_some() {
            carry::risk(candidate, quotes, rate)
        } else {
            single(candidate, quotes, rate)
        };
    }
    books.push(candidate);
    if let Some(risk) = joint(&books, quotes, rate) {
        return Some(risk);
    }
    let mut total = Range::default();
    for terms in books {
        total = total.plus(range(terms, quotes)?)?;
    }
    total.risk(rate)
}

/// Independent player/sequence factors sharing one beacon target. Their means, variances
/// and log moment-generating functions add; their pocket labels are separate sample spaces.
pub(super) fn independent_risk(
    state: &LedgerState,
    quotes: &QuoteService,
    candidate: &QuoteTerms,
    draw: &DrawKey,
    rate: Fixed,
) -> Option<DrawRisk> {
    let mut total = single(candidate, quotes, rate)?;
    for book in state.exposure.members(draw) {
        let factor = single(&book.terms, quotes, rate)?;
        total.mean = total.mean.checked_add(factor.mean).ok()?;
        total.variance = total.variance.checked_add(factor.variance).ok()?;
        total.cumulant = total.cumulant.checked_add(factor.cumulant).ok()?;
    }
    Some(total)
}
