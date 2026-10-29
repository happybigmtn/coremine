//! Admission A1–A8 and the Lundberg certificate (ECONOMY §3.4; ticket 13): the house's only
//! defence is to refuse a whole book, before its outcome exists, when it is too big for the
//! house right now.
//!
//! [`decide`] is the whole verdict of `Economy::commit`, a pure function of the projected state
//! just before the book, the quote service and the book: the quote checks (`stale_quote`,
//! `quote_overflow`, `invalid_book`), `admission_halted`, the table maxima of A7 (the game's
//! own rules through its `validate_book` hook, which also refuse `invalid_book` and
//! `below_minimum_stake`, and the Mega Ball round stake), `insufficient_balance`, then A1–A6
//! and A8 in order. A Lightning Blackjack Main must name the account's open carry
//! (`stale_quote` otherwise); one that redeems it with a Main up to its limit was pre-admitted
//! when the carry was booked and skips A1–A6 (ECONOMY §14).
//! The first rule that fails is the binding rule. Replaying a request log against the
//! journal's state therefore reproduces every verdict and margin exactly (invariant 8).
//!
//! Every rule is integer arithmetic: K, the hour-start K and the open max profits in cents;
//! A5 as `Var·10¹⁸ ≤ c·K·mean` (`edge_math::a5_admits`); A6 as `Σ log E[exp(−r·G_f)] ≤ 0` at
//! scale 10¹⁸ with every `exp` and `ln` rounded up and `r = ⌈ln(365/ψ_c)·10¹⁸/F_anc⌉`.
mod carry;
mod draw;
mod limits;

pub use limits::{live_limit, live_limit_for, minimum_stake, LiveLimit, Wager, LIMIT_CEILING};

use crate::{
    economy::{
        journal::{
            events::{AdmissionRule, Margin, RefusalReason, RuleMargin},
            ledger::{DomainError, LedgerState},
        },
        owner::BookRequest,
        quote::{
            policy::Profile,
            types::{Eligibility, GameId, Quote, QuoteRequest, QuoteTerms},
            validate::{InvalidBook, ValidateBook},
            QuoteError, QuoteService,
        },
        units::{Cents, DrawKey, Scaled},
    },
    mega_ball::rules::MAX_ROUND_STAKE,
};
use edge_math::{
    a5_admits, certificate_rate, mul_div_floor, Atomic, Fixed, MathError, A5_C, SCALE,
};

/// A7's Mega Ball round stake: 10,000 CHIP of cards per round (ECONOMY §4).
pub const MEGA_BALL_ROUND_STAKE: Cents = Cents(MAX_ROUND_STAKE);

/// What admission decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every rule holds; the margins of A1–A6.
    Accept(Vec<RuleMargin>),
    /// The binding reason, with the live limit when the reason is numeric.
    Refuse {
        reason: RefusalReason,
        live_limit: Option<Cents>,
    },
}

impl Verdict {
    fn refuse(reason: RefusalReason, live_limit: Option<Cents>) -> Self {
        Self::Refuse { reason, live_limit }
    }
}

/// Admission could not reach a verdict: the request is malformed or the state overflows.
#[derive(Debug, thiserror::Error)]
pub enum AdmissionError {
    #[error("quote: {0}")]
    Quote(#[from] QuoteError),
    #[error("ledger: {0}")]
    Domain(#[from] DomainError),
    #[error("fixed-point arithmetic: {0}")]
    Math(#[from] MathError),
}

/// The refusal a quote failure becomes; other quote errors are not refusals of a well-formed
/// book and are returned.
fn quote_refusal(error: QuoteError) -> Result<Verdict, AdmissionError> {
    match error {
        QuoteError::Stale { .. } => Ok(Verdict::refuse(RefusalReason::StaleQuote, None)),
        QuoteError::Overflow => Ok(Verdict::refuse(RefusalReason::QuoteOverflow, None)),
        QuoteError::InvalidBook(_) => Ok(Verdict::refuse(RefusalReason::InvalidBook, None)),
        QuoteError::EmptyBook
        | QuoteError::InvalidStake(_)
        | QuoteError::UnknownWager { .. }
        | QuoteError::UnavailableInState { .. }
        | QuoteError::WrongTableState { .. }
        | QuoteError::MissingLaw(_)
        | QuoteError::MixedDraws
        | QuoteError::MixedHorizons
        | QuoteError::Arithmetic(_)
        | QuoteError::Id(_)
        | QuoteError::Encoding(_) => Err(error.into()),
    }
}

/// The refusal a failed game rule becomes: a maximum is A7 (with the maximum), a minimum is
/// `below_minimum_stake` (with the minimum), anything else `invalid_book`.
#[must_use]
pub fn rule_refusal(error: &InvalidBook) -> (RefusalReason, Option<Cents>) {
    match error {
        InvalidBook::AboveMaximum { maximum, .. }
        | InvalidBook::AboveTableMaximum { maximum, .. } => (RefusalReason::A7, Some(*maximum)),
        InvalidBook::BelowMinimum { minimum, .. } => {
            (RefusalReason::BelowMinimumStake, Some(*minimum))
        }
        InvalidBook::StakeQuantum { .. }
        | InvalidBook::PriceNotOffered { .. }
        | InvalidBook::Rule(_) => (RefusalReason::InvalidBook, None),
    }
}

/// The whole verdict of a commit, in the order of the module documentation.
///
/// # Errors
///
/// A request that is not a well-formed book, or overflow in the state.
pub fn decide(
    state: &LedgerState,
    quotes: &QuoteService,
    book: &BookRequest,
    rules: Option<&dyn ValidateBook>,
) -> Result<Verdict, AdmissionError> {
    match precheck(state, quotes, book, rules)? {
        Some(refusal) => Ok(refusal),
        None if carry::pre_admitted(state, book) => Ok(offered_for_value(state, &book.quote.terms)
            .unwrap_or_else(|| Verdict::Accept(Vec::new()))),
        None => admit(state, quotes, &book.quote, &book.draw_key),
    }
}

/// Reference admission for independent player/sequence factors on one beacon target.
/// Terminal callers use [`decide`], whose draw key names a shared outcome space. Request
/// logs using this entry identify their dependence as `independent_player_sequence` and
/// replay through this entry. Numeric refusal limits use the same independent factors.
///
/// # Errors
///
/// As [`decide`].
pub fn decide_independent(
    state: &LedgerState,
    quotes: &QuoteService,
    book: &BookRequest,
    rules: Option<&dyn ValidateBook>,
) -> Result<Verdict, AdmissionError> {
    match precheck(state, quotes, book, rules)? {
        Some(refusal) => Ok(refusal),
        None if carry::pre_admitted(state, book) => Ok(offered_for_value(state, &book.quote.terms)
            .unwrap_or_else(|| Verdict::Accept(Vec::new()))),
        None => admit_as(
            state,
            quotes,
            &book.quote,
            &book.draw_key,
            Dependence::Independent,
        ),
    }
}

#[derive(Clone, Copy)]
enum Dependence {
    Shared,
    Independent,
}

/// The checks before A1–A8: the quote, the halt, the game's own rules and the balance.
/// `None` when they all pass.
///
/// # Errors
///
/// A request that is not a well-formed book, or overflow in the state.
pub fn precheck(
    state: &LedgerState,
    quotes: &QuoteService,
    book: &BookRequest,
    rules: Option<&dyn ValidateBook>,
) -> Result<Option<Verdict>, AdmissionError> {
    let checked = quotes
        .confirm(&book.quote, &book.request)
        .and_then(|()| quotes.verify(&book.quote));
    if let Err(error) = checked {
        return quote_refusal(error).map(Some);
    }
    state.check_lightning_round(book.account, book.quote.terms.game)?;
    if !carry::names_open_carry(state, book) {
        return Ok(Some(Verdict::refuse(RefusalReason::StaleQuote, None)));
    }
    if state.admission_blocked(book.account, &book.quote.terms) {
        return Ok(Some(Verdict::refuse(RefusalReason::AdmissionHalted, None)));
    }
    if let Some(Err(error)) = rules.map(|rules| rules.validate_book(&book.request)) {
        let (reason, limit) = rule_refusal(&error);
        return Ok(Some(Verdict::refuse(reason, limit)));
    }
    let terms = &book.quote.terms;
    if terms.game == GameId::MegaBall && terms.stake > MEGA_BALL_ROUND_STAKE {
        return Ok(Some(Verdict::refuse(
            RefusalReason::A7,
            Some(MEGA_BALL_ROUND_STAKE),
        )));
    }
    let available = state
        .accounts
        .get(&book.account)
        .map(|view| view.available)
        .unwrap_or_default();
    let debit = terms
        .stake
        .checked_add(terms.fees)
        .ok_or(DomainError::Overflow)?;
    if debit > available {
        return Ok(Some(Verdict::refuse(
            RefusalReason::InsufficientBalance,
            Some(available),
        )));
    }
    Ok(None)
}

/// The state admission reads, gathered once.
struct Live {
    capacity: Cents,
    hour_start: Cents,
    rate: Fixed,
}

impl Live {
    fn of(state: &LedgerState) -> Result<Self, AdmissionError> {
        Ok(Self {
            capacity: state.capacity()?,
            hour_start: state.exposure.hour_start_capacity,
            rate: certificate_rate(Atomic(i128::from(state.model.anchor.0)))?,
        })
    }
}

/// Room under a size rule: `⌊base / divisor⌋ − used`, which may be negative.
fn room(base: Cents, divisor: i64, used: Cents) -> Cents {
    Cents(base.0 / divisor - used.0)
}

/// A1–A4: (rule, the room left with the candidate counted).
fn size_rooms(
    state: &LedgerState,
    live: &Live,
    terms: &QuoteTerms,
) -> Result<[(AdmissionRule, Cents); 4], AdmissionError> {
    let profit = terms.max_profit;
    let with = |open: Cents| open.checked_add(profit).ok_or(DomainError::Overflow);
    let hour = with(state.exposure.accepted_this_hour(terms.game))?;
    let reserve = crate::economy::journal::exposure::book_reserve(terms)?;
    let table = state
        .exposure
        .table_open(terms.game)?
        .checked_add(reserve)
        .ok_or(DomainError::Overflow)?;
    let house = state
        .exposure
        .open_total()?
        .checked_add(reserve)
        .ok_or(DomainError::Overflow)?;
    Ok([
        (AdmissionRule::A1, room(live.capacity, 50, profit)),
        (AdmissionRule::A2, room(live.hour_start, 10, hour)),
        (AdmissionRule::A3, room(live.capacity, 10, table)),
        (AdmissionRule::A4, room(live.capacity, 1, house)),
    ])
}

/// A5's room `⌊c·K·mean / 10¹⁸⌋ − Var` (cents² at scale 10¹⁸) and its verdict.
fn kelly(variance: Fixed, capacity: Cents, mean: Fixed) -> Result<(bool, i128), AdmissionError> {
    let capacity = Atomic(i128::from(capacity.0));
    let admitted = a5_admits(variance, capacity, mean)?;
    let allowance = if mean.raw() > 0 {
        let ck = A5_C
            .raw()
            .unsigned_abs()
            .checked_mul(capacity.0.unsigned_abs())
            .ok_or(MathError::Overflow)?;
        mul_div_floor(ck, mean.raw().unsigned_abs(), SCALE)?
    } else {
        0
    };
    let allowance = i128::try_from(allowance).map_err(|_| MathError::Overflow)?;
    let margin = allowance
        .checked_sub(variance.raw())
        .ok_or(MathError::Overflow)?;
    Ok((admitted, margin))
}

fn rule_reason(rule: AdmissionRule) -> RefusalReason {
    match rule {
        AdmissionRule::A1 => RefusalReason::A1,
        AdmissionRule::A2 => RefusalReason::A2,
        AdmissionRule::A3 => RefusalReason::A3,
        AdmissionRule::A4 => RefusalReason::A4,
        AdmissionRule::A5 => RefusalReason::A5,
        AdmissionRule::A6 => RefusalReason::A6,
        AdmissionRule::A7 => RefusalReason::A7,
        AdmissionRule::A8 => RefusalReason::A8,
    }
}

fn scaled_margin(rule: AdmissionRule, value: i128) -> Result<RuleMargin, AdmissionError> {
    let value = u128::try_from(value).map_err(|_| MathError::NegativeValue)?;
    Ok(RuleMargin {
        rule,
        margin: Margin::Scaled(Scaled(value)),
    })
}

/// A1–A8 for a verified quote on draw `draw`, against the state just before acceptance.
///
/// # Errors
///
/// Overflow in the state, or a quote whose law cannot be re-priced for a joint draw.
pub fn admit(
    state: &LedgerState,
    quotes: &QuoteService,
    quote: &Quote,
    draw: &DrawKey,
) -> Result<Verdict, AdmissionError> {
    admit_as(state, quotes, quote, draw, Dependence::Shared)
}

fn admit_as(
    state: &LedgerState,
    quotes: &QuoteService,
    quote: &Quote,
    draw: &DrawKey,
    dependence: Dependence,
) -> Result<Verdict, AdmissionError> {
    let terms = &quote.terms;
    let live = Live::of(state)?;
    let refuse = |rule| refuse_at(state, quotes, terms, draw, rule, dependence);
    let mut margins = Vec::with_capacity(6);
    for (rule, room) in size_rooms(state, &live, terms)? {
        if room.0 < 0 {
            return refuse(rule);
        }
        margins.push(RuleMargin {
            rule,
            margin: Margin::Cents(room),
        });
    }
    let risk = match dependence {
        Dependence::Shared => draw_risk_with_carry(state, quotes, terms, draw, live.rate),
        Dependence::Independent => draw::independent_risk(state, quotes, terms, draw, live.rate),
    };
    let Some(risk) = risk else {
        return refuse(AdmissionRule::A6);
    };
    let (admitted, kelly_room) = kelly(risk.variance, live.capacity, risk.mean)?;
    if !admitted {
        return refuse(AdmissionRule::A5);
    }
    margins.push(scaled_margin(AdmissionRule::A5, kelly_room)?);
    if risk.cumulant.raw() > 0 {
        return refuse(AdmissionRule::A6);
    }
    margins.push(scaled_margin(AdmissionRule::A6, -risk.cumulant.raw())?);
    Ok(offered_for_value(state, terms).unwrap_or(Verdict::Accept(margins)))
}

/// A shared draw also preserves the carry chain's pre-admission envelope.
fn draw_risk_with_carry(
    state: &LedgerState,
    quotes: &QuoteService,
    terms: &QuoteTerms,
    draw: &DrawKey,
    rate: Fixed,
) -> Option<draw::DrawRisk> {
    let mut risk = draw::draw_risk(state, quotes, terms, draw, rate)?;
    if terms.redeemed_carry().is_some() && state.exposure.members(draw).next().is_some() {
        let chain = carry::risk(terms, quotes, rate)?;
        risk.mean = risk.mean.min(chain.mean);
        risk.variance = risk.variance.max(chain.variance);
        risk.cumulant = risk.cumulant.max(chain.cumulant);
    }
    Some(risk)
}

/// A8: on the mainnet profile a book with a leg not offered for value is refused.
fn offered_for_value(state: &LedgerState, terms: &QuoteTerms) -> Option<Verdict> {
    match (state.genesis.profile, terms.eligibility) {
        (Profile::Mainnet, Eligibility::NotOfferedForValue(_)) => {
            Some(Verdict::refuse(RefusalReason::A8, Some(Cents::ZERO)))
        }
        (
            Profile::Mainnet | Profile::Testnet,
            Eligibility::Earns
            | Eligibility::NoEdge(_)
            | Eligibility::TestnetOnly(_)
            | Eligibility::NotOfferedForValue(_),
        ) => None,
    }
}

/// A refusal at one of A1–A6 with its live limit (CLIENT §5): the largest stake the book's
/// largest leg could take alone on this draw under that rule.
fn refuse_at(
    state: &LedgerState,
    quotes: &QuoteService,
    terms: &QuoteTerms,
    draw: &DrawKey,
    rule: AdmissionRule,
    dependence: Dependence,
) -> Result<Verdict, AdmissionError> {
    let request = QuoteRequest::from_terms(terms)?;
    let largest = request
        .legs
        .iter()
        .max_by_key(|leg| leg.stake)
        .ok_or(QuoteError::EmptyBook)?;
    let wager = Wager {
        game: request.game,
        family: largest.family.clone(),
        target: largest.target,
        table: request.table.clone(),
    };
    let limit = limits::rule_limit(state, quotes, &wager, draw, rule, dependence)?;
    Ok(Verdict::refuse(
        rule_reason(rule),
        Some(limit.unwrap_or(LIMIT_CEILING)),
    ))
}
