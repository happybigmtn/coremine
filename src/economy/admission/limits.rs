//! Live stake limits (ECONOMY §3.4 "Published limits"): for one target in the current state,
//! the largest stake each of A1, A2, A5, A6 and A7 admits for a one-leg book on a draw, the
//! smallest of them and its binding rule, and "unavailable at current house capacity" when
//! that is below the game's minimum stake (D22).
//!
//! Each rule admits an interval of stakes from the minimum, so the limit is found by doubling
//! and then bisecting on whole cents, quoting the book once per stake exactly as a commit
//! would and checking every rule on that quote.
use crate::economy::{
    admission::{
        carry,
        draw::{draw_risk, independent_risk, DrawRisk},
        kelly, size_rooms, AdmissionError, Dependence, Live, MEGA_BALL_ROUND_STAKE,
    },
    journal::{events::AdmissionRule, ledger::LedgerState},
    quote::{
        types::{GameId, Leg, QuoteRequest, QuoteTerms, TableState, Target},
        validate::{InvalidBook, ValidateBook},
        QuoteError, QuoteService,
    },
    units::{AccountId, Cents, DrawKey},
};

/// The largest stake the search tries: 10¹² cents (10 billion CHIP). A rule that admits it
/// has no limit in practice.
pub const LIMIT_CEILING: Cents = Cents(1_000_000_000_000);

/// One target of a game on a table state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wager {
    pub game: GameId,
    pub family: String,
    pub target: Target,
    pub table: TableState,
}

impl Wager {
    fn at(&self, stake: Cents) -> QuoteRequest {
        QuoteRequest {
            game: self.game,
            legs: vec![Leg::new(self.family.clone(), self.target, stake)],
            table: self.table.clone(),
        }
    }
}

/// The largest admissible stake on a target now, and the rule that binds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveLimit {
    Available {
        stake: Cents,
        rule: AdmissionRule,
    },
    /// "Unavailable at current house capacity": the limit is below the minimum stake.
    Unavailable {
        stake: Cents,
        rule: AdmissionRule,
        minimum: Cents,
    },
}

/// The smallest stake a player can place (D22): 1 CHIP on the boosted Baccarat tables
/// (whole CHIP), 0.10 on Dream Catcher, one cent otherwise.
#[must_use]
pub fn minimum_stake(game: GameId) -> Cents {
    match game {
        GameId::LightningBaccarat | GameId::GoldenWealthBaccarat => Cents(100),
        GameId::DreamCatcher => Cents(10),
        GameId::Craps
        | GameId::Baccarat
        | GameId::AmericanRoulette
        | GameId::XxxtremeLightningRoulette
        | GameId::Blackjack
        | GameId::LightningBlackjack
        | GameId::DragonTiger
        | GameId::MegaBall => Cents(1),
    }
}

/// The rules of a live limit, in the order that breaks a tie.
const LIMIT_RULES: [AdmissionRule; 5] = [
    AdmissionRule::A1,
    AdmissionRule::A2,
    AdmissionRule::A5,
    AdmissionRule::A6,
    AdmissionRule::A7,
];

/// Whether A7 admits the one-leg book: the Mega Ball round stake and the game's maxima. A
/// stake off the game's quantum is judged at the quantum multiple below it, so the quantum
/// cannot hide a maximum.
fn table_maxima(request: &QuoteRequest, rules: Option<&dyn ValidateBook>) -> bool {
    let stake = request.legs.iter().map(|leg| leg.stake.0).sum::<i64>();
    if request.game == GameId::MegaBall && stake > MEGA_BALL_ROUND_STAKE.0 {
        return false;
    }
    let Some(rules) = rules else {
        return true;
    };
    let verdict = match rules.validate_book(request) {
        Err(InvalidBook::StakeQuantum { stake, quantum, .. }) if quantum.0 > 0 => {
            let mut on_quantum = request.clone();
            for leg in &mut on_quantum.legs {
                leg.stake = Cents(stake.0 - stake.0 % quantum.0);
            }
            rules.validate_book(&on_quantum)
        }
        other => other,
    };
    match verdict {
        Err(InvalidBook::AboveMaximum { .. } | InvalidBook::AboveTableMaximum { .. }) => false,
        Ok(())
        | Err(
            InvalidBook::StakeQuantum { .. }
            | InvalidBook::BelowMinimum { .. }
            | InvalidBook::PriceNotOffered { .. }
            | InvalidBook::Rule(_),
        ) => true,
    }
}

/// One stake probed against a set of rules, quoted once.
struct Probe<'a> {
    state: &'a LedgerState,
    quotes: &'a QuoteService,
    wager: &'a Wager,
    draw: &'a DrawKey,
    rules: Option<&'a dyn ValidateBook>,
    live: Live,
    dependence: Dependence,
    account: Option<AccountId>,
}

impl Probe<'_> {
    /// The first of `checked` that refuses the one-leg book at `stake`, if any.
    fn first_failing(
        &self,
        stake: i64,
        checked: &[AdmissionRule],
    ) -> Result<Option<AdmissionRule>, AdmissionError> {
        let request = self.wager.at(Cents(stake));
        let quote = match self.quotes.quote(&request) {
            Ok(quote) => quote,
            Err(QuoteError::Overflow) => return Ok(checked.first().copied()),
            Err(error) => return Err(error.into()),
        };
        let terms = &quote.terms;
        if self
            .account
            .is_some_and(|account| carry::pre_admitted_terms(self.state, account, terms))
        {
            let refused =
                checked.contains(&AdmissionRule::A7) && !table_maxima(&request, self.rules);
            return Ok(refused.then_some(AdmissionRule::A7));
        }
        let rooms = size_rooms(self.state, &self.live, terms)?;
        let needs_risk =
            checked.contains(&AdmissionRule::A5) || checked.contains(&AdmissionRule::A6);
        let risk = needs_risk.then(|| self.risk(terms)).flatten();
        for &rule in checked {
            if !self.admits_rule(rule, &request, &rooms, risk)? {
                return Ok(Some(rule));
            }
        }
        Ok(None)
    }

    fn risk(&self, terms: &QuoteTerms) -> Option<DrawRisk> {
        match self.dependence {
            Dependence::Shared => {
                draw_risk(self.state, self.quotes, terms, self.draw, self.live.rate)
            }
            Dependence::Independent => {
                independent_risk(self.state, self.quotes, terms, self.draw, self.live.rate)
            }
        }
    }

    fn admits_rule(
        &self,
        rule: AdmissionRule,
        request: &QuoteRequest,
        rooms: &[(AdmissionRule, Cents)],
        risk: Option<DrawRisk>,
    ) -> Result<bool, AdmissionError> {
        Ok(match rule {
            AdmissionRule::A1 | AdmissionRule::A2 | AdmissionRule::A3 | AdmissionRule::A4 => {
                rooms.iter().any(|(r, room)| *r == rule && room.0 >= 0)
            }
            AdmissionRule::A5 => match risk {
                Some(risk) => kelly(risk.variance, self.live.capacity, risk.mean)?.0,
                None => false,
            },
            AdmissionRule::A6 => risk.is_some_and(|risk| risk.cumulant.raw() <= 0),
            AdmissionRule::A7 => table_maxima(request, self.rules),
            AdmissionRule::A8 => true,
        })
    }

    /// The largest stake from the game's minimum that every rule of `checked` admits, and
    /// the rule that binds it; `None` when they admit [`LIMIT_CEILING`]. A minimum the rules
    /// refuse gives a limit of 0.
    fn limit(
        &self,
        checked: &[AdmissionRule],
    ) -> Result<Option<(Cents, AdmissionRule)>, AdmissionError> {
        let minimum = minimum_stake(self.wager.game).0;
        if let Some(rule) = self.first_failing(minimum, checked)? {
            return Ok(Some((Cents::ZERO, rule)));
        }
        let mut high = minimum;
        let (mut low, mut binding) = loop {
            if high >= LIMIT_CEILING.0 {
                return Ok(None);
            }
            let passed = high;
            high = high.saturating_mul(2).min(LIMIT_CEILING.0);
            if let Some(rule) = self.first_failing(high, checked)? {
                break (passed, rule);
            }
        };
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            match self.first_failing(middle, checked)? {
                None => low = middle,
                Some(rule) => {
                    high = middle;
                    binding = rule;
                }
            }
        }
        Ok(Some((Cents(low), binding)))
    }
}

/// The largest stake that `rule` admits for `wager` on `draw`, or `None` when it admits
/// [`LIMIT_CEILING`].
///
/// # Errors
///
/// A wager the quote service cannot price, or overflow in the state.
pub(super) fn rule_limit(
    state: &LedgerState,
    quotes: &QuoteService,
    wager: &Wager,
    draw: &DrawKey,
    rule: AdmissionRule,
    dependence: Dependence,
) -> Result<Option<Cents>, AdmissionError> {
    let probe = Probe {
        state,
        quotes,
        wager,
        draw,
        rules: None,
        live: Live::of(state)?,
        dependence,
        account: None,
    };
    Ok(probe.limit(&[rule])?.map(|(stake, _)| stake))
}

/// The live single-bettor limit of `wager` on `draw` now: the largest stake that A1, A2, A5,
/// A6 and A7 all admit (A7 through `rules`, the game's `validate_book` hook, and the Mega Ball
/// round stake), and the rule that binds it; the earlier rule wins a tie. Each rule admits an
/// interval of stakes, so the search doubles and then bisects on whole cents from the game's
/// minimum stake; with a hook the limit is rounded down to the game's stake quantum.
///
/// # Errors
///
/// A wager the quote service cannot price, or overflow in the state.
pub fn live_limit(
    state: &LedgerState,
    quotes: &QuoteService,
    wager: &Wager,
    draw: &DrawKey,
    rules: Option<&dyn ValidateBook>,
) -> Result<LiveLimit, AdmissionError> {
    project_limit(state, quotes, wager, draw, rules, None)
}

/// The account's live limit, including its already-funded Lightning carry. A carry
/// selector without a matching open carry on this account grants no paid admission right.
///
/// # Errors
///
/// A wager the quote service cannot price, or overflow in the state.
pub fn live_limit_for(
    state: &LedgerState,
    quotes: &QuoteService,
    account: AccountId,
    wager: &Wager,
    draw: &DrawKey,
    rules: Option<&dyn ValidateBook>,
) -> Result<LiveLimit, AdmissionError> {
    project_limit(state, quotes, wager, draw, rules, Some(account))
}

fn project_limit(
    state: &LedgerState,
    quotes: &QuoteService,
    wager: &Wager,
    draw: &DrawKey,
    rules: Option<&dyn ValidateBook>,
    account: Option<AccountId>,
) -> Result<LiveLimit, AdmissionError> {
    let probe = Probe {
        state,
        quotes,
        wager,
        draw,
        rules,
        live: Live::of(state)?,
        dependence: Dependence::Shared,
        account,
    };
    let (largest, binding) = probe
        .limit(&LIMIT_RULES)?
        .unwrap_or((LIMIT_CEILING, AdmissionRule::A7));
    let off_quantum = rules.map(|rules| rules.validate_book(&wager.at(largest)));
    let largest = if let Some(Err(InvalidBook::StakeQuantum { quantum, .. })) = off_quantum {
        Cents(largest.0 - largest.0 % quantum.0.max(1))
    } else {
        largest
    };
    let minimum = minimum_stake(wager.game);
    Ok(if largest < minimum {
        LiveLimit::Unavailable {
            stake: largest,
            rule: binding,
            minimum,
        }
    } else {
        LiveLimit::Available {
            stake: largest,
            rule: binding,
        }
    })
}
