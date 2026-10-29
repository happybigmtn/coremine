//! Exact computational Run pricing for D83's four independent-draw games.
//!
//! Each stake multiple is re-quoted, preserving actual fee and settlement floors. This
//! module reserves no funds, performs no admission and executes no rounds. Stops are
//! evaluated on cumulative player net before the NEXT round. Fixed state/transition
//! budgets and checked i128 rational arithmetic refuse with `quote_overflow`; no law,
//! probability or tail is approximated. Missing exact joint laws are refused for stops.
use crate::economy::{
    quote::{
        policy::{Policy, PolicyVersion},
        types::{DrawLaw, GameId, LawPoint, LegTerms, Moments, Quote, QuoteRequest},
        QuoteError, QuoteService,
    },
    ratio::{Ratio, RatioError},
    units::Cents,
};
use crate::{american_roulette, dream_catcher, mega_ball, xxxtreme_lightning_roulette};
use serde::Serialize;
use std::collections::BTreeMap;

/// Maximum placed legs, bounding quote-service work before the path computation.
pub const MAX_BOOK_LEGS: usize = 128;
/// Maximum points in an exact round law; excess refuses rather than truncating it.
pub const MAX_LAW_POINTS: usize = 4_096;
/// Maximum distinct cumulative-net states retained at a round boundary.
pub const MAX_STATES: usize = 4_096;
/// Maximum cumulative state × outcome transitions for one policy.
pub const MAX_TRANSITIONS: usize = 100_000;
/// Ticket 26's rule 2 (a length L of 1 … 100): every Run [`RunPolicy::new`] builds. Under
/// EDGE-2 it stays the ceiling of a Run with an explicit schedule or a stop (D130).
pub const MAX_RUN_LENGTH: u32 = 100;
/// D130: the longest flat, stop-free Run [`RunPolicy::flat`] builds, EDGE-2's local-ledger
/// ceiling. A policy version may commit less.
pub const MAX_FLAT_RUN_LENGTH: u32 = 10_000;
/// Maximum priced legs a Run retains, the sum over its rounds of each round's legs (D130's
/// measured resources). A priced round keeps its own quote, about 0.44 KB a leg in a release
/// build, so this bounds a Run's quotes near 44 MB; ticket 26's longest Run of the largest
/// book retains 12,800.
pub const MAX_RUN_LEG_ROUNDS: usize = 100_000;
/// Maximum exact law points a Run retains, the sum over its rounds of each round's law
/// points: what ticket 26's longest Run of the largest law retains (100 × [`MAX_LAW_POINTS`]),
/// so no Run ticket 26 commits is refused by it.
pub const MAX_RUN_LAW_POINT_ROUNDS: usize = 100 * MAX_LAW_POINTS;

/// Where a committed Run's rounds are admitted (D130): the local ledger admits the whole Run
/// before its first round; devnet admits each round as its own book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunLedger {
    Local,
    Devnet,
}

/// The longest Run a policy version commits, by the Run's shape and ledger (D130, CR-04 adopted
/// with changes). Each is a maximum, not an entitlement: funds, capacity, the fixed pricing
/// budgets and each round's own admission still apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunCeilings {
    flat_local: u32,
    flat_devnet: u32,
    scheduled_or_stopped: u32,
}

impl RunCeilings {
    /// Ticket 26's accepted EDGE-1 contract: every Run 1 … 100, whatever its shape or ledger.
    pub const EDGE1: Self = Self {
        flat_local: MAX_RUN_LENGTH,
        flat_devnet: MAX_RUN_LENGTH,
        scheduled_or_stopped: MAX_RUN_LENGTH,
    };
    /// EDGE-2 (D130): a flat, stop-free Run up to 10,000 rounds on the local ledger and 1,000
    /// on devnet; a Run with an explicit schedule or a stop keeps 100.
    pub const EDGE2: Self = Self {
        flat_local: MAX_FLAT_RUN_LENGTH,
        flat_devnet: 1_000,
        scheduled_or_stopped: MAX_RUN_LENGTH,
    };

    /// The ceilings of `version`. Only EDGE-2's hashed policy has D130's longer Runs; EDGE-2 as
    /// it ran before CM-13's register, kept for its logs, keeps ticket 26's.
    #[must_use]
    pub const fn of_version(version: PolicyVersion) -> Self {
        match version {
            PolicyVersion::Edge2 => Self::EDGE2,
            PolicyVersion::Edge1 | PolicyVersion::Edge2PreResize => Self::EDGE1,
        }
    }

    /// The ceilings of the known version whose policy `policy` is, and ticket 26's for any
    /// other policy (a published successor or a hand-built genesis).
    #[must_use]
    pub fn of(policy: &Policy) -> Self {
        PolicyVersion::ALL
            .into_iter()
            .find(|version| version.policy_at(policy.profile, policy.atomic_per_chip) == *policy)
            .map_or(Self::EDGE1, Self::of_version)
    }

    /// The longest flat, stop-free Run on `ledger`.
    #[must_use]
    pub const fn flat(self, ledger: RunLedger) -> u32 {
        match ledger {
            RunLedger::Local => self.flat_local,
            RunLedger::Devnet => self.flat_devnet,
        }
    }

    /// The longest Run with an explicit schedule or a stop, on either ledger.
    #[must_use]
    pub const fn scheduled_or_stopped(self) -> u32 {
        self.scheduled_or_stopped
    }

    /// The longest Run of `policy`'s shape on `ledger`.
    #[must_use]
    pub fn of_run(self, policy: &RunPolicy, ledger: RunLedger) -> u32 {
        if policy.is_flat_and_stop_free() {
            self.flat(ledger)
        } else {
            self.scheduled_or_stopped
        }
    }
}

/// Why the composer cannot offer a Run for this game (D83).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnavailableReason {
    SharedShoe,
    DecisionOrContract,
}
impl UnavailableReason {
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::SharedShoe => "Runs unavailable · rounds share a shoe",
            Self::DecisionOrContract => "Runs unavailable · decision or contract policy",
        }
    }
}

/// Games with an independent qualified per-round quote law.
///
/// # Errors
/// Returns the disclosed unavailable reason for shoe, decision or contract games.
pub const fn availability(game: GameId) -> Result<(), UnavailableReason> {
    match game {
        GameId::AmericanRoulette
        | GameId::XxxtremeLightningRoulette
        | GameId::DreamCatcher
        | GameId::MegaBall => Ok(()),
        GameId::Craps | GameId::LightningBlackjack => Err(UnavailableReason::DecisionOrContract),
        GameId::Baccarat
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::Blackjack
        | GameId::DragonTiger => Err(UnavailableReason::SharedShoe),
    }
}

/// A Run cannot be priced exactly; no economic state has been changed.
#[derive(Debug, thiserror::Error)]
pub enum RunPricingError {
    #[error(
        "invalid Run policy: length 1..100 (1..10000 flat and stop-free), positive multiples and \
         positive stops required"
    )]
    InvalidPolicy,
    #[error("Run Length above the ceiling of {ceiling} rounds")]
    LengthAboveCeiling { ceiling: u32 },
    #[error(
        "quote_overflow: the Run's priced rounds pass the fixed budget; at most {longest} rounds \
         of this book"
    )]
    RunStateOverBudget { longest: u32 },
    #[error("{}", .0.message())]
    Unavailable(UnavailableReason),
    #[error("quote_overflow")]
    QuoteOverflow,
    #[error("exact per-round joint law unavailable for stopped Run")]
    ExactLawUnavailable,
    #[error("book has no exact expected cost")]
    UnpricedBook,
    #[error("book quote refused: {0}")]
    Quote(QuoteError),
}
impl From<RatioError> for RunPricingError {
    fn from(_: RatioError) -> Self {
        Self::QuoteOverflow
    }
}
impl From<QuoteError> for RunPricingError {
    fn from(error: QuoteError) -> Self {
        match error {
            QuoteError::Overflow => Self::QuoteOverflow,
            QuoteError::EmptyBook
            | QuoteError::InvalidStake(_)
            | QuoteError::UnknownWager { .. }
            | QuoteError::UnavailableInState { .. }
            | QuoteError::WrongTableState { .. }
            | QuoteError::MissingLaw(_)
            | QuoteError::MixedDraws
            | QuoteError::MixedHorizons
            | QuoteError::InvalidBook(_)
            | QuoteError::Arithmetic(_)
            | QuoteError::Id(_)
            | QuoteError::Encoding(_)
            | QuoteError::Stale { .. } => Self::Quote(error),
        }
    }
}
impl RunPricingError {
    #[must_use]
    pub fn refusal_reason(&self) -> &'static str {
        match self {
            Self::QuoteOverflow | Self::RunStateOverBudget { .. } => "quote_overflow",
            Self::InvalidPolicy => "invalid_run_policy",
            Self::LengthAboveCeiling { .. } => "run_length",
            Self::Unavailable(_) => "runs_unavailable",
            Self::ExactLawUnavailable => "run_joint_law_unavailable",
            Self::UnpricedBook => "unpriced_run",
            Self::Quote(error) => error.refusal_reason().unwrap_or("run_book_quote_refused"),
        }
    }
}

/// A positive integer multiple of the placed book; no fractional scaling or decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct StakeMultiple(u32);
impl StakeMultiple {
    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Immutable priced policy. Stop thresholds are positive cents of cumulative player net.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RunPolicy {
    multiples: Vec<StakeMultiple>,
    stop_loss: Option<Cents>,
    take_profit: Option<Cents>,
}
impl RunPolicy {
    /// Builds a policy; length is 1..100 and all multiples/stops must be positive.
    ///
    /// # Errors
    /// Returns [`RunPricingError::InvalidPolicy`] for invalid length, multiples or stops.
    pub fn new(
        multiples: Vec<u32>,
        stop_loss: Option<Cents>,
        take_profit: Option<Cents>,
    ) -> Result<Self, RunPricingError> {
        if !u32::try_from(multiples.len()).is_ok_and(|length| length <= MAX_RUN_LENGTH) {
            return Err(RunPricingError::InvalidPolicy);
        }
        Self::checked(multiples, stop_loss, take_profit)
    }

    /// Builds a flat, stop-free policy (D130): `length` rounds of one stake `multiple`, no
    /// stop-loss and no take-profit, `length` 1 … [`MAX_FLAT_RUN_LENGTH`].
    ///
    /// # Errors
    /// [`RunPricingError::LengthAboveCeiling`] above [`MAX_FLAT_RUN_LENGTH`];
    /// [`RunPricingError::InvalidPolicy`] for a zero length or multiple.
    pub fn flat(multiple: u32, length: u32) -> Result<Self, RunPricingError> {
        if length > MAX_FLAT_RUN_LENGTH {
            return Err(RunPricingError::LengthAboveCeiling {
                ceiling: MAX_FLAT_RUN_LENGTH,
            });
        }
        let length = usize::try_from(length).map_err(|_| RunPricingError::InvalidPolicy)?;
        Self::checked(vec![multiple; length], None, None)
    }

    fn checked(
        multiples: Vec<u32>,
        stop_loss: Option<Cents>,
        take_profit: Option<Cents>,
    ) -> Result<Self, RunPricingError> {
        if multiples.is_empty() || multiples.contains(&0) {
            return Err(RunPricingError::InvalidPolicy);
        }
        if [stop_loss, take_profit]
            .into_iter()
            .flatten()
            .any(|s| s.0 <= 0)
        {
            return Err(RunPricingError::InvalidPolicy);
        }
        Ok(Self {
            multiples: multiples.into_iter().map(StakeMultiple).collect(),
            stop_loss,
            take_profit,
        })
    }

    #[must_use]
    pub fn multiples(&self) -> &[StakeMultiple] {
        &self.multiples
    }

    #[must_use]
    pub const fn stop_loss(&self) -> Option<Cents> {
        self.stop_loss
    }

    #[must_use]
    pub const fn take_profit(&self) -> Option<Cents> {
        self.take_profit
    }

    /// Whether every round has the same stake multiple and there is no stop (D130's flat,
    /// stop-free Run).
    #[must_use]
    pub fn is_flat_and_stop_free(&self) -> bool {
        self.stop_loss.is_none()
            && self.take_profit.is_none()
            && self.multiples.windows(2).all(|pair| pair[0] == pair[1])
    }

    /// The longest Run of this policy's shape (D130): [`MAX_FLAT_RUN_LENGTH`] when it is flat
    /// and stop-free, else [`MAX_RUN_LENGTH`]. A policy version's own ceiling may be lower.
    #[must_use]
    pub fn max_length(&self) -> u32 {
        if self.is_flat_and_stop_free() {
            MAX_FLAT_RUN_LENGTH
        } else {
            MAX_RUN_LENGTH
        }
    }

    fn continues(&self, net: Cents) -> bool {
        self.stop_loss.is_none_or(|sl| net.0 > -sl.0)
            && self.take_profit.is_none_or(|tp| net.0 < tp.0)
    }
}

/// Computational pre-commit figures. Amounts are cents, rates dimensionless exact ratios.
#[derive(Clone, Debug, Serialize)]
pub struct RunQuote {
    pub policy: RunPolicy,
    pub cost: Ratio,
    pub expected_stake: Ratio,
    pub expected_fees: Ratio,
    pub rate_stake: Ratio,
    pub rate_all_in: Ratio,
    pub max_liability: Cents,
    /// Unclipped sum required by D83's separate hourly A2 pre-acceptance check.
    pub sum_max_profit: Cents,
    pub largest_round_profit: Cents,
    /// Includes mandatory fees once, since they must also be funded before play.
    pub worst_outlay: Cents,
    pub max_extra_stake: Cents,
    pub play_probabilities: Vec<Ratio>,
    pub rounds: Vec<Quote>,
    /// Exact native laws, including the mutually exclusive Dream Catcher terminal join.
    pub round_laws: Vec<DrawLaw>,
}

fn scaled_quote(
    service: &QuoteService,
    request: &QuoteRequest,
    multiple: StakeMultiple,
) -> Result<Quote, RunPricingError> {
    let mut scaled = request.clone();
    for leg in &mut scaled.legs {
        leg.stake.0 = leg
            .stake
            .0
            .checked_mul(i64::from(multiple.0))
            .ok_or(RunPricingError::QuoteOverflow)?;
    }
    validated_quote(service, &scaled)
}

fn validated_quote(
    service: &QuoteService,
    request: &QuoteRequest,
) -> Result<Quote, RunPricingError> {
    let quoted = match request.game {
        GameId::AmericanRoulette => {
            service.quote_valid(request, &american_roulette::economy::rules())
        }
        GameId::XxxtremeLightningRoulette => {
            service.quote_valid(request, &xxxtreme_lightning_roulette::economy::rules())
        }
        GameId::DreamCatcher => service.quote_valid(request, &dream_catcher::economy::rules()),
        GameId::MegaBall => service.quote_valid(request, &mega_ball::economy::bundle_rules()),
        GameId::Craps | GameId::LightningBlackjack => {
            return Err(RunPricingError::Unavailable(
                UnavailableReason::DecisionOrContract,
            ));
        }
        GameId::Baccarat
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::Blackjack
        | GameId::DragonTiger => {
            return Err(RunPricingError::Unavailable(UnavailableReason::SharedShoe));
        }
    };
    Ok(quoted?)
}

fn total(mut values: impl Iterator<Item = Cents>) -> Result<Cents, RunPricingError> {
    values.try_fold(Cents::ZERO, |sum, v| {
        sum.checked_add(v).ok_or(RunPricingError::QuoteOverflow)
    })
}

fn debit(quote: &Quote) -> Result<Cents, RunPricingError> {
    quote
        .terms
        .stake
        .checked_add(quote.terms.fees)
        .ok_or(RunPricingError::QuoteOverflow)
}

fn stopped_bound(
    sum: Cents,
    stop: Option<Cents>,
    largest: Cents,
) -> Result<Cents, RunPricingError> {
    let bound = stop.map_or(i128::from(sum.0), |v| {
        i128::from(v.0) + i128::from(largest.0)
    });
    i64::try_from(bound.min(i128::from(sum.0)))
        .map(Cents)
        .map_err(|_| RunPricingError::QuoteOverflow)
}

fn weighted(
    rounds: &[Quote],
    probabilities: &[Ratio],
    amount: impl Fn(&Quote) -> Result<Ratio, RunPricingError>,
) -> Result<Ratio, RunPricingError> {
    rounds
        .iter()
        .zip(probabilities)
        .try_fold(Ratio::ZERO, |sum, (q, p)| {
            Ok(sum.checked_add(p.checked_mul(amount(q)?)?)?)
        })
}

fn summarize(
    rounds: Vec<Quote>,
    probabilities: Vec<Ratio>,
    laws: Vec<DrawLaw>,
    policy: &RunPolicy,
) -> Result<RunQuote, RunPricingError> {
    let cost = weighted(&rounds, &probabilities, |q| {
        q.cost().ok_or(RunPricingError::UnpricedBook)
    })?;
    let expected_stake = weighted(&rounds, &probabilities, |q| Ok(q.terms.stake.ratio()))?;
    let expected_fees = weighted(&rounds, &probabilities, |q| Ok(q.terms.fees.ratio()))?;
    let profits: Vec<Cents> = laws
        .iter()
        .map(|law| {
            law.points
                .iter()
                .map(|p| p.net)
                .max()
                .unwrap_or(Cents::ZERO)
                .max(Cents::ZERO)
        })
        .collect();
    let sum_max_profit = total(profits.iter().copied())?;
    let largest_round_profit = profits
        .iter()
        .copied()
        .max()
        .ok_or(RunPricingError::InvalidPolicy)?;
    let debits: Vec<Cents> = rounds.iter().map(debit).collect::<Result<_, _>>()?;
    let largest_debit = debits
        .iter()
        .copied()
        .max()
        .ok_or(RunPricingError::InvalidPolicy)?;
    Ok(RunQuote {
        policy: policy.clone(),
        cost,
        expected_stake,
        expected_fees,
        rate_stake: cost.checked_div(expected_stake)?,
        rate_all_in: cost.checked_div(expected_stake.checked_add(expected_fees)?)?,
        max_liability: stopped_bound(sum_max_profit, policy.take_profit, largest_round_profit)?,
        sum_max_profit,
        largest_round_profit,
        worst_outlay: stopped_bound(total(debits.into_iter())?, policy.stop_loss, largest_debit)?,
        max_extra_stake: Cents::ZERO,
        play_probabilities: probabilities,
        rounds,
        round_laws: laws,
    })
}

fn gross_for(legs: &[&LegTerms], gross_unit: Ratio) -> Result<Cents, RunPricingError> {
    let mut gross = Cents::ZERO;
    for leg in legs {
        let floored = leg.stake.ratio().checked_mul(gross_unit)?.floor();
        let value = i64::try_from(floored).map_err(|_| RunPricingError::QuoteOverflow)?;
        gross = gross
            .checked_add(Cents(value))
            .ok_or(RunPricingError::QuoteOverflow)?;
    }
    Ok(gross)
}

fn dream_family(
    service: &QuoteService,
    quote: &Quote,
    id: &str,
    points: &mut BTreeMap<Cents, Ratio>,
) -> Result<Ratio, RunPricingError> {
    let row = service
        .registry()
        .row(id)
        .ok_or(RunPricingError::ExactLawUnavailable)?;
    let legs: Vec<&LegTerms> = quote
        .terms
        .legs
        .iter()
        .filter(|leg| leg.law == id)
        .collect();
    let mut mass = Ratio::ZERO;
    for &(probability, gross_unit) in &row.outcomes {
        if gross_unit.is_positive() {
            let net = gross_for(&legs, gross_unit)?
                .checked_sub(debit(quote)?)
                .ok_or(RunPricingError::QuoteOverflow)?;
            let slot = points.entry(net).or_insert(Ratio::ZERO);
            *slot = slot.checked_add(probability)?;
            mass = mass.checked_add(probability)?;
        }
    }
    Ok(mass)
}

fn dream_law(service: &QuoteService, quote: &Quote) -> Result<DrawLaw, RunPricingError> {
    let ids: std::collections::BTreeSet<&str> = quote
        .terms
        .legs
        .iter()
        .map(|leg| leg.law.as_str())
        .collect();
    let mut points = BTreeMap::new();
    let mut mass = Ratio::ZERO;
    for id in ids {
        mass = mass.checked_add(dream_family(service, quote, id, &mut points)?)?;
    }
    let remaining = Ratio::ONE.checked_sub(mass)?;
    if remaining < Ratio::ZERO {
        return Err(RunPricingError::ExactLawUnavailable);
    }
    if remaining.is_positive() {
        let loss = Cents(
            debit(quote)?
                .0
                .checked_neg()
                .ok_or(RunPricingError::QuoteOverflow)?,
        );
        let slot = points.entry(loss).or_insert(Ratio::ZERO);
        *slot = slot.checked_add(remaining)?;
    }
    Ok(DrawLaw {
        points: points
            .into_iter()
            .map(|(net, probability)| LawPoint { probability, net })
            .collect(),
    })
}

fn exact_law(service: &QuoteService, quote: &Quote) -> Result<DrawLaw, RunPricingError> {
    quote.cost().ok_or(RunPricingError::UnpricedBook)?;
    match &quote.terms.moments {
        Moments::Exact { law, .. } => Ok(law.clone()),
        Moments::Unavailable { .. } if quote.terms.game == GameId::DreamCatcher => {
            dream_law(service, quote)
        }
        Moments::Unavailable { .. } => Err(RunPricingError::ExactLawUnavailable),
    }
}

fn advance(
    states: &BTreeMap<Cents, Ratio>,
    law: &DrawLaw,
    policy: &RunPolicy,
    transitions: &mut usize,
) -> Result<BTreeMap<Cents, Ratio>, RunPricingError> {
    let mut next = BTreeMap::new();
    for (&net, &probability) in states {
        for point in &law.points {
            *transitions += 1;
            if *transitions > MAX_TRANSITIONS {
                return Err(RunPricingError::QuoteOverflow);
            }
            let updated = net
                .checked_add(point.net)
                .ok_or(RunPricingError::QuoteOverflow)?;
            if policy.continues(updated) {
                let slot = next.entry(updated).or_insert(Ratio::ZERO);
                *slot = slot.checked_add(probability.checked_mul(point.probability)?)?;
            }
            if next.len() > MAX_STATES {
                return Err(RunPricingError::QuoteOverflow);
            }
        }
    }
    Ok(next)
}

fn probabilities(laws: &[DrawLaw], policy: &RunPolicy) -> Result<Vec<Ratio>, RunPricingError> {
    if policy.stop_loss.is_none() && policy.take_profit.is_none() {
        return Ok(vec![Ratio::ONE; laws.len()]);
    }
    let mut states = BTreeMap::from([(Cents::ZERO, Ratio::ONE)]);
    let mut played = Vec::with_capacity(laws.len());
    let mut transitions = 0;
    for (index, law) in laws.iter().enumerate() {
        let probability = states
            .values()
            .try_fold(Ratio::ZERO, |sum, p| sum.checked_add(*p))?;
        played.push(probability);
        if index + 1 < laws.len() {
            states = advance(&states, law, policy, &mut transitions)?;
        }
    }
    Ok(played)
}

/// Prices the placed book under one independent-draw Run policy, without state mutation.
///
/// # Errors
/// Invalid policies/games, a length above the quote service's policy version's ceiling
/// (D130, [`RunCeilings`]; on the local ledger), unavailable exact costs or stopped-path laws,
/// quote failures, fixed computation-budget exhaustion or checked arithmetic overflow refuse
/// the Run.
pub fn price_run(
    service: &QuoteService,
    request: &QuoteRequest,
    policy: &RunPolicy,
) -> Result<RunQuote, RunPricingError> {
    availability(request.game).map_err(RunPricingError::Unavailable)?;
    let ceiling = RunCeilings::of(service.policy()).of_run(policy, RunLedger::Local);
    if !u32::try_from(policy.multiples.len()).is_ok_and(|length| length <= ceiling) {
        return Err(RunPricingError::LengthAboveCeiling { ceiling });
    }
    if request.legs.len() > MAX_BOOK_LEGS {
        return Err(RunPricingError::QuoteOverflow);
    }
    // Each distinct stake multiple is quoted once, in the order the rounds first play it, so
    // the first refusal is the first refused round's, as if every round were quoted.
    let distinct = distinct_multiples(policy);
    let quotes = distinct
        .iter()
        .map(|&(m, _)| scaled_quote(service, request, m))
        .collect::<Result<Vec<_>, _>>()?;
    let laws = quotes
        .iter()
        .map(|q| exact_law(service, q))
        .collect::<Result<Vec<_>, _>>()?;
    if laws.iter().any(|law| law.points.len() > MAX_LAW_POINTS) {
        return Err(RunPricingError::QuoteOverflow);
    }
    let priced: Vec<Priced> = distinct
        .into_iter()
        .zip(quotes.into_iter().zip(laws))
        .map(|((multiple, rounds), (quote, law))| Priced {
            multiple,
            rounds,
            quote,
            law,
        })
        .collect();
    within_budget(&priced)?;
    let of = |m: &StakeMultiple| {
        priced
            .iter()
            .find(|p| p.multiple == *m)
            .map(|p| (p.quote.clone(), p.law.clone()))
            .ok_or(RunPricingError::InvalidPolicy)
    };
    let (rounds, laws): (Vec<Quote>, Vec<DrawLaw>) = policy
        .multiples
        .iter()
        .map(of)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .unzip();
    let probabilities = probabilities(&laws, policy)?;
    summarize(rounds, probabilities, laws, policy)
}

/// One distinct stake multiple's exact quote and law, and how many rounds play it.
struct Priced {
    multiple: StakeMultiple,
    rounds: usize,
    quote: Quote,
    law: DrawLaw,
}

/// The policy's distinct stake multiples in the order the rounds first play them, each with
/// its number of rounds.
fn distinct_multiples(policy: &RunPolicy) -> Vec<(StakeMultiple, usize)> {
    let mut distinct: Vec<(StakeMultiple, usize)> = Vec::new();
    for &multiple in &policy.multiples {
        match distinct.iter_mut().find(|(m, _)| *m == multiple) {
            Some((_, rounds)) => *rounds += 1,
            None => distinct.push((multiple, 1)),
        }
    }
    distinct
}

/// Refuses a Run whose priced rounds would retain more legs or law points than the fixed
/// budgets, naming the longest Run of this book that fits.
fn within_budget(priced: &[Priced]) -> Result<(), RunPricingError> {
    fn legs(p: &Priced) -> usize {
        p.quote.terms.legs.len()
    }
    fn points(p: &Priced) -> usize {
        p.law.points.len()
    }
    let retained = |size: fn(&Priced) -> usize| {
        priced.iter().try_fold(0_usize, |sum, p| {
            size(p)
                .checked_mul(p.rounds)
                .and_then(|n| sum.checked_add(n))
        })
    };
    let fits = retained(legs).is_some_and(|n| n <= MAX_RUN_LEG_ROUNDS)
        && retained(points).is_some_and(|n| n <= MAX_RUN_LAW_POINT_ROUNDS);
    if fits {
        return Ok(());
    }
    let widest = |size: fn(&Priced) -> usize| priced.iter().map(size).max().unwrap_or(1).max(1);
    let longest =
        (MAX_RUN_LEG_ROUNDS / widest(legs)).min(MAX_RUN_LAW_POINT_ROUNDS / widest(points));
    Err(RunPricingError::RunStateOverBudget {
        longest: u32::try_from(longest).unwrap_or(u32::MAX),
    })
}
