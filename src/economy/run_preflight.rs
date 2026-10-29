//! Read-only D83 preflight over the ordinary native admission path.
//!
//! This creates neither a reservation nor payment authority. The owner supplies a trusted
//! clock and account-bound session reservations, catches up the Economy before calling,
//! and must recheck at commit. Draw identities are not authenticated future entropy here.
use super::run_pricing::{price_run, RunPricingError, RunQuote, UnavailableReason};
use crate::economy::{
    admission::{self, AdmissionError, Verdict},
    clock::{Timeline, UnixTime},
    journal::{
        events::{AdmissionRule, Margin, RefusalReason, RuleMargin},
        ledger::LedgerState,
    },
    owner::BookRequest,
    quote::{
        types::{GameId, Quote, QuoteRequest},
        validate::ValidateBook,
        QuoteService,
    },
    units::{AccountId, Cents, DrawKey},
};
use crate::{american_roulette, dream_catcher, mega_ball, xxxtreme_lightning_roulette};
use std::collections::BTreeSet;

/// Existing reservations supplied by the trusted session owner, not caller balances.
#[derive(Clone, Copy, Debug)]
pub struct SessionReserved {
    account: AccountId,
    amount: Cents,
}

impl SessionReserved {
    /// Names reservations already held by the root session for this account.
    /// # Errors
    /// Negative reservations are invalid.
    pub fn existing(account: AccountId, amount: Cents) -> Result<Self, RunPreflightError> {
        if amount.0 < 0 {
            return Err(RunPreflightError::InvalidReservation);
        }
        Ok(Self { account, amount })
    }
}

/// A requested policy and its actual distinct ordinary round identifiers.
pub struct RunPreflightRequest<'a> {
    pub account: AccountId,
    pub request: &'a QuoteRequest,
    pub priced: &'a RunQuote,
    pub draws: &'a [DrawKey],
    /// Trusted session bookkeeping; no reservation is created here.
    pub reserved: SessionReserved,
    /// Trusted owner clock; stale projections require catch-up outside this function.
    pub at: UnixTime,
}

/// Identifies the unit of a refusal's live limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunCheck {
    /// Available cents after existing session reservations.
    Funds,
    /// The ordinary book's native live stake limit; index starts at one.
    Round { index: usize },
    /// Remaining cents of ordinary A2 max profit, not a per-leg stake limit.
    HourProfit,
}

/// Why the supplied independent-round schedule is not usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    RoundCount,
    DuplicateDraw,
    CrossGameDraw,
    /// An already-used identity with no remaining open outcome space.
    UsedDraw,
}

/// A check could not approve the whole Run; no event or balance was written.
#[derive(Debug, thiserror::Error)]
pub enum RunPreflightError {
    #[error("invalid existing session reservation")]
    InvalidReservation,
    #[error("unknown account {0:?}")]
    UnknownAccount(AccountId),
    #[error("projection needs owner clock catch-up")]
    NeedsCatchUp,
    #[error("quote service policy is not the active ledger policy")]
    StalePolicy,
    #[error("Run terms differ from exact current repricing")]
    StaleRunQuote,
    #[error("invalid independent-round schedule: {0:?}")]
    InvalidSchedule(ScheduleError),
    #[error("exact pricing: {0}")]
    Pricing(#[from] RunPricingError),
    #[error("ordinary admission: {0}")]
    Admission(#[from] AdmissionError),
    #[error("policy encoding: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("ordinary acceptance supplied no cents A2 margin")]
    MissingHourMargin,
    #[error("Run refused at {check:?}: {reason:?}, live limit {live_limit:?}")]
    Refused {
        reason: RefusalReason,
        live_limit: Option<Cents>,
        check: RunCheck,
    },
}

/// Unclipped ordinary A2 profit in cents; summing 100 `Cents` values uses a wide intermediate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunMaxProfit(pub i128);

/// Snapshot-only result, never a funded reservation or acceptance.
#[derive(Debug)]
pub struct RunPreflight {
    account: AccountId,
    unreserved: Cents,
    worst_outlay: Cents,
    /// This can exceed the exact joined-law sum on `RunQuote` (mixed Dream Catcher).
    ordinary_hour_profit: RunMaxProfit,
    hour_profit_room: Cents,
}

impl RunPreflight {
    #[must_use]
    pub const fn account(&self) -> AccountId {
        self.account
    }

    #[must_use]
    pub const fn unreserved(&self) -> Cents {
        self.unreserved
    }

    #[must_use]
    pub const fn worst_outlay(&self) -> Cents {
        self.worst_outlay
    }

    /// Sum of the ordinary book max profits which native admission charges to A2.
    #[must_use]
    pub const fn ordinary_hour_profit(&self) -> RunMaxProfit {
        self.ordinary_hour_profit
    }

    #[must_use]
    pub const fn hour_profit_room(&self) -> Cents {
        self.hour_profit_room
    }
}

/// Checks the complete policy against the current projection without changing it.
///
/// The largest ordinary round is checked first, then every other scheduled round against
/// this same projection. No speculative event writes or simulated future winnings finance
/// the Run. A2 additionally checks the unclipped sum, even when SL/TP clips path liability.
/// # Errors
/// Refuses identity, clock, policy, exact quote, schedule, funds or native capacity failures.
pub fn preflight_run(
    state: &LedgerState,
    quotes: &QuoteService,
    input: &RunPreflightRequest<'_>,
) -> Result<RunPreflight, RunPreflightError> {
    let available = unreserved(state, input)?;
    current_projection(state, input.at)?;
    if quotes.policy().hash()? != state.active_policy() {
        return Err(RunPreflightError::StalePolicy);
    }
    let fresh = price_run(quotes, input.request, &input.priced.policy)?;
    if !same_quote(&fresh, input.priced) {
        return Err(RunPreflightError::StaleRunQuote);
    }
    schedule(state, input.request.game, input.draws, fresh.rounds.len())?;
    if fresh.worst_outlay > available {
        return Err(RunPreflightError::Refused {
            reason: RefusalReason::InsufficientBalance,
            live_limit: Some(available),
            check: RunCheck::Funds,
        });
    }
    let room = round_checks(state, quotes, input, &fresh.rounds)?;
    let total: i128 = fresh
        .rounds
        .iter()
        .map(|q| i128::from(q.terms.max_profit.0))
        .sum();
    if total > i128::from(room.0) {
        return Err(RunPreflightError::Refused {
            reason: RefusalReason::A2,
            live_limit: Some(room),
            check: RunCheck::HourProfit,
        });
    }
    Ok(RunPreflight {
        account: input.account,
        unreserved: available,
        worst_outlay: fresh.worst_outlay,
        ordinary_hour_profit: RunMaxProfit(total),
        hour_profit_room: room,
    })
}

fn unreserved(
    state: &LedgerState,
    input: &RunPreflightRequest<'_>,
) -> Result<Cents, RunPreflightError> {
    let account = state
        .accounts
        .get(&input.account)
        .ok_or(RunPreflightError::UnknownAccount(input.account))?;
    if input.reserved.account != input.account {
        return Err(RunPreflightError::InvalidReservation);
    }
    // Reservations larger than the available account exhaust its room; they do not mint
    // a negative balance or create authority to release another session's reservation.
    Ok(Cents(
        account
            .available
            .0
            .saturating_sub(input.reserved.amount.0)
            .max(0),
    ))
}

fn current_projection(state: &LedgerState, at: UnixTime) -> Result<(), RunPreflightError> {
    let genesis = state.clock.genesis.ok_or(RunPreflightError::NeedsCatchUp)?;
    let hour = Timeline { genesis }
        .hour_of(at)
        .ok_or(RunPreflightError::NeedsCatchUp)?;
    let expected_epoch = Timeline::epoch_of_hour(hour).ok_or(RunPreflightError::NeedsCatchUp)?;
    let current = [
        at >= genesis,
        hour == state.current_hour(),
        expected_epoch == state.clock.open_epoch,
    ];
    if current.into_iter().all(std::convert::identity) {
        Ok(())
    } else {
        Err(RunPreflightError::NeedsCatchUp)
    }
}

fn same_quote(a: &RunQuote, b: &RunQuote) -> bool {
    [
        a.policy == b.policy,
        a.cost == b.cost,
        a.expected_stake == b.expected_stake,
        a.expected_fees == b.expected_fees,
        a.rate_stake == b.rate_stake,
        a.rate_all_in == b.rate_all_in,
        a.max_liability == b.max_liability,
        a.sum_max_profit == b.sum_max_profit,
        a.largest_round_profit == b.largest_round_profit,
        a.worst_outlay == b.worst_outlay,
        a.max_extra_stake == b.max_extra_stake,
        a.play_probabilities == b.play_probabilities,
        a.rounds == b.rounds,
        a.round_laws == b.round_laws,
    ]
    .into_iter()
    .all(std::convert::identity)
}

fn schedule(
    state: &LedgerState,
    game: GameId,
    draws: &[DrawKey],
    rounds: usize,
) -> Result<(), RunPreflightError> {
    if draws.len() != rounds {
        return Err(RunPreflightError::InvalidSchedule(
            ScheduleError::RoundCount,
        ));
    }
    let mut seen = BTreeSet::new();
    for draw in draws {
        if !seen.insert(draw) {
            return Err(RunPreflightError::InvalidSchedule(
                ScheduleError::DuplicateDraw,
            ));
        }
        valid_draw(state, game, draw)?;
    }
    Ok(())
}

fn valid_draw(state: &LedgerState, game: GameId, draw: &DrawKey) -> Result<(), RunPreflightError> {
    if state
        .exposure
        .members(draw)
        .any(|member| member.table != game)
    {
        return Err(RunPreflightError::InvalidSchedule(
            ScheduleError::CrossGameDraw,
        ));
    }
    let no_open_members = state.exposure.members(draw).next().is_none();
    if no_open_members && state.exposure.used_draws.contains(draw) {
        return Err(RunPreflightError::InvalidSchedule(ScheduleError::UsedDraw));
    }
    Ok(())
}

pub(crate) fn rules(game: GameId) -> Result<Box<dyn ValidateBook>, RunPricingError> {
    match game {
        GameId::AmericanRoulette => Ok(Box::new(american_roulette::economy::rules())),
        GameId::XxxtremeLightningRoulette => {
            Ok(Box::new(xxxtreme_lightning_roulette::economy::rules()))
        }
        GameId::DreamCatcher => Ok(Box::new(dream_catcher::economy::rules())),
        GameId::MegaBall => Ok(Box::new(mega_ball::economy::bundle_rules())),
        GameId::Craps | GameId::LightningBlackjack => Err(RunPricingError::Unavailable(
            UnavailableReason::DecisionOrContract,
        )),
        GameId::Baccarat
        | GameId::LightningBaccarat
        | GameId::Blackjack
        | GameId::GoldenWealthBaccarat
        | GameId::DragonTiger => Err(RunPricingError::Unavailable(UnavailableReason::SharedShoe)),
    }
}

fn round_checks(
    state: &LedgerState,
    quotes: &QuoteService,
    input: &RunPreflightRequest<'_>,
    rounds: &[Quote],
) -> Result<Cents, RunPreflightError> {
    let largest = rounds
        .iter()
        .enumerate()
        .max_by_key(|(_, q)| q.terms.max_profit)
        .map(|(index, _)| index)
        .ok_or(RunPreflightError::MissingHourMargin)?;
    let validator = rules(input.request.game)?;
    let margins = round_check(
        state,
        quotes,
        input,
        &rounds[largest],
        largest,
        validator.as_ref(),
    )?;
    let room = hour_room(&margins, rounds[largest].terms.max_profit)?;
    for (index, quote) in rounds
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != largest)
    {
        round_check(state, quotes, input, quote, index, validator.as_ref())?;
    }
    Ok(room)
}

fn round_check(
    state: &LedgerState,
    quotes: &QuoteService,
    input: &RunPreflightRequest<'_>,
    quote: &Quote,
    index: usize,
    rules: &dyn ValidateBook,
) -> Result<Vec<RuleMargin>, RunPreflightError> {
    let request = QuoteRequest::from_terms(&quote.terms).map_err(AdmissionError::from)?;
    let book = BookRequest {
        account: input.account,
        request,
        quote: quote.clone(),
        draw_key: input.draws[index].clone(),
        run: None,
    };
    match admission::decide(state, quotes, &book, Some(rules))? {
        Verdict::Accept(margins) => Ok(margins),
        Verdict::Refuse { reason, live_limit } => Err(RunPreflightError::Refused {
            reason,
            live_limit,
            check: RunCheck::Round { index: index + 1 },
        }),
    }
}

fn hour_room(margins: &[RuleMargin], profit: Cents) -> Result<Cents, RunPreflightError> {
    let margin = margins
        .iter()
        .find(|margin| margin.rule == AdmissionRule::A2)
        .ok_or(RunPreflightError::MissingHourMargin)?;
    let room = match margin.margin {
        Margin::Cents(amount) => amount.checked_add(profit),
        Margin::Scaled(_) => None,
    };
    room.ok_or(RunPreflightError::MissingHourMargin)
}
