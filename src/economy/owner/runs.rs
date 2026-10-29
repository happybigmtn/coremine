//! Owner-issued Run capabilities and ephemeral exclusions from spendable cash.
use super::{BookRequest, Commitment, Economy};
use crate::economy::{
    admission,
    journal::events::{RefusalReason, RunRef},
    quote::{
        types::{GameId, QuoteRequest},
        validate::ValidateBook,
    },
    run_preflight::{
        preflight_run, RunCheck, RunPreflight, RunPreflightError, RunPreflightRequest,
        SessionReserved,
    },
    run_pricing::{price_run, RunPolicy, RunPricingError, RunQuote},
    run_session::{ActiveRun, RunError, RunRound, RunStop, RunStopReason, RunView},
    units::{AccountId, Cents, DrawKey, RunId},
};

impl Economy {
    /// Preserves ordinary rule precedence and then checks owner-held spendable cash.
    pub(crate) fn reservation_verdict(
        &self,
        book: &BookRequest,
        verdict: admission::Verdict,
        allowance: Cents,
    ) -> Result<admission::Verdict, super::EconomyError> {
        self.ensure_ready()?;
        let admission::Verdict::Accept(margins) = verdict else {
            return Ok(verdict);
        };
        let available = self
            .spendable(book.account)?
            .checked_add(allowance)
            .ok_or(crate::economy::journal::ledger::DomainError::Overflow)?;
        let debit = book
            .quote
            .terms
            .stake
            .checked_add(book.quote.terms.fees)
            .ok_or(crate::economy::journal::ledger::DomainError::Overflow)?;
        if debit > available {
            Ok(admission::Verdict::Refuse {
                reason: RefusalReason::InsufficientBalance,
                live_limit: Some(available),
            })
        } else {
            Ok(admission::Verdict::Accept(margins))
        }
    }

    /// Reserves the exact worst outlay after actual clock catch-up and whole-Run admission.
    /// No financial event is written by acceptance of this session policy itself.
    /// # Errors
    /// The policy, funds, ordinary admission or owner clock refuses preparation.
    pub fn start_run(
        &mut self,
        account: AccountId,
        request: &QuoteRequest,
        policy: &RunPolicy,
    ) -> Result<RunId, RunError> {
        self.ensure_native_unit()?;
        self.catch_up()?;
        let prepared = self.prepare_run(account, request, policy)?;
        let id = prepared.active.id;
        self.runs.insert(account, prepared.active)?;
        self.runs.last.remove(&account);
        Ok(id)
    }

    /// Projects whole-Run funds and capacity at the applied owner state without mutation.
    /// # Errors
    /// Returns the same preparation refusals as acceptance; stale clocks need catch-up.
    /// No boundary, reservation, Run ID allocation or financial event is performed.
    pub fn preview_run(
        &self,
        account: AccountId,
        request: &QuoteRequest,
        policy: &RunPolicy,
    ) -> Result<RunPreflight, RunError> {
        Ok(self.prepare_run(account, request, policy)?.checked)
    }

    fn prepare_run(
        &self,
        account: AccountId,
        request: &QuoteRequest,
        policy: &RunPolicy,
    ) -> Result<PreparedRun, RunError> {
        self.ensure_native_unit()?;
        if self.runs.active.contains_key(&account) {
            return Err(RunError::AlreadyActive);
        }
        let quote = price_run(&self.quotes, request, policy)?;
        let id = self.runs.next_id(self.state())?;
        let draws = planned_run_draws(request.game, id, quote.rounds.len())?;
        let checked = self.check_prepared_run(account, request, &quote, &draws)?;
        self.check_reserved_run_capacity(request, &checked)?;
        Ok(PreparedRun {
            active: ActiveRun {
                account,
                id,
                quote,
                draws,
                books: Vec::new(),
            },
            checked,
        })
    }

    fn check_prepared_run(
        &self,
        account: AccountId,
        request: &QuoteRequest,
        quote: &RunQuote,
        draws: &[DrawKey],
    ) -> Result<RunPreflight, RunError> {
        Ok(preflight_run(
            self.state(),
            &self.quotes,
            &RunPreflightRequest {
                account,
                request,
                priced: quote,
                draws,
                reserved: SessionReserved::existing(account, Cents::ZERO)?,
                at: self.clock.now(),
            },
        )?)
    }

    fn check_reserved_run_capacity(
        &self,
        request: &QuoteRequest,
        checked: &RunPreflight,
    ) -> Result<(), RunError> {
        let other = self
            .runs
            .active
            .values()
            .filter(|run| {
                run.quote
                    .rounds
                    .first()
                    .is_some_and(|q| q.terms.game == request.game)
            })
            .try_fold(0_i128, |total, run| {
                total
                    .checked_add(run.progress(self.state())?.future_profit.0)
                    .ok_or(crate::economy::journal::ledger::DomainError::Overflow)
            })?;
        let room = (i128::from(checked.hour_profit_room().0) - other).max(0);
        if checked.ordinary_hour_profit().0 > room {
            return Err(RunPreflightError::Refused {
                reason: RefusalReason::A2,
                live_limit: Some(Cents(i64::try_from(room).map_err(|_| RunError::Overflow)?)),
                check: RunCheck::HourProfit,
            }
            .into());
        }
        Ok(())
    }

    /// Reads the account's current reservation and journal-derived progress.
    /// # Errors
    /// Checked progress arithmetic fails; no clock or journal is advanced.
    pub fn run_view(&self, account: AccountId) -> Result<Option<RunView>, RunError> {
        self.ensure_ready()?;
        let Some(run) = self.runs.active.get(&account) else {
            return Ok(None);
        };
        let p = run.progress(self.state())?;
        Ok(Some(RunView {
            run: run.id,
            quote: run.quote.clone(),
            next_index: p.next_index,
            net: p.net,
            reserved: p.reserved,
            pending: p.pending,
            stop: p.reason,
        }))
    }

    /// The last ended session, retained until the account accepts another Run.
    #[must_use]
    pub fn last_run_stop(&self, account: AccountId) -> Option<RunStop> {
        self.runs.last.get(&account).copied()
    }

    /// Cancels future rounds only. Accepted books and their cash/credit rights survive.
    /// # Errors
    /// Progress cannot be represented; cancellation itself writes no financial event.
    pub fn stop_run(&mut self, account: AccountId) -> Result<Option<RunStop>, RunError> {
        self.ensure_ready()?;
        self.end_run(account, RunStopReason::Cancelled)
    }

    fn end_run(
        &mut self,
        account: AccountId,
        reason: RunStopReason,
    ) -> Result<Option<RunStop>, RunError> {
        let Some(run) = self.runs.active.get(&account) else {
            return Ok(None);
        };
        let progress = run.progress(self.state())?;
        let stopped = RunStop {
            run: run.id,
            before_round: progress.next_index,
            reason,
        };
        self.runs.active.remove(&account);
        self.runs.last.insert(account, stopped);
        Ok(Some(stopped))
    }

    /// Produces a private capability for one unplayed round on this owner instance.
    /// # Errors
    /// A preceding drawn book awaits settlement, or current terms/cash cannot carry it.
    pub fn next_run_round(&mut self, account: AccountId) -> Result<Option<RunRound>, RunError> {
        self.catch_up()?;
        let Some(run) = self.runs.active.get(&account) else {
            return Ok(None);
        };
        let progress = run.progress(self.state())?;
        if let Some(book) = progress.pending {
            return Err(RunError::AwaitingSettlement(book));
        }
        if let Some(reason) = progress.reason {
            self.end_run(account, reason)?;
            return Ok(None);
        }
        let cash = self
            .state()
            .accounts
            .get(&account)
            .ok_or(super::EconomyError::UnknownAccount(account))?
            .available;
        if progress.required > cash {
            self.end_run(account, RunStopReason::InsufficientLiquidFunds)?;
            return Ok(None);
        }
        let index = usize::try_from(
            progress
                .next_index
                .checked_sub(1)
                .ok_or(RunError::WrongToken)?,
        )
        .map_err(|_| RunError::Overflow)?;
        let quote = run
            .quote
            .rounds
            .get(index)
            .ok_or(RunError::WrongToken)?
            .clone();
        let request = QuoteRequest::from_terms(&quote.terms).map_err(RunPricingError::from)?;
        let fresh = self.quotes.quote(&request).map_err(RunPricingError::from)?;
        if fresh != quote {
            self.end_run(account, RunStopReason::PricingChanged)?;
            return Err(RunError::PricingChanged);
        }
        Ok(Some(RunRound {
            owner_instance: self.runs.instance()?,
            account,
            reference: RunRef {
                run: run.id,
                index: progress.next_index,
            },
            request,
            quote,
            draw_key: run.draws.get(index).ok_or(RunError::WrongToken)?.clone(),
        }))
    }

    /// Commits one owner-issued capability through ordinary native validation/admission.
    /// # Errors
    /// A stale/foreign capability, changed terms, pending round or ordinary owner failure.
    pub(crate) fn commit_run_round(
        &mut self,
        token: RunRound,
        rules: &dyn ValidateBook,
    ) -> Result<Commitment, RunError> {
        self.commit_run_planned(token, rules, None)
    }

    pub(crate) fn commit_native_run(
        &mut self,
        token: RunRound,
        inputs: crate::economy::run_draw::NativeInputs,
    ) -> Result<Commitment, RunError> {
        let rules =
            super::native::NativeRules(super::native::NativeContract::Legacy(inputs.clone()));
        self.commit_run_planned(token, &rules, Some(inputs))
    }

    fn commit_run_planned(
        &mut self,
        token: RunRound,
        rules: &dyn ValidateBook,
        inputs: Option<crate::economy::run_draw::NativeInputs>,
    ) -> Result<Commitment, RunError> {
        if token.owner_instance != self.runs.instance()? {
            return Err(RunError::WrongToken);
        }
        let Some(expected) = self.next_run_round(token.account)? else {
            return Err(RunError::WrongToken);
        };
        if token != expected {
            return Err(RunError::WrongToken);
        }
        let allowance = self.runs.reserved_for(self.state(), token.account)?;
        let book = BookRequest {
            account: token.account,
            request: token.request,
            quote: token.quote,
            draw_key: token.draw_key,
            run: Some(token.reference),
        };
        let result = self.commit_as_planned_funded(
            book,
            allowance,
            inputs.map(|inputs| {
                super::native::ChanceContract::Native(super::native::NativeContract::Legacy(inputs))
            }),
            |state, quotes, book| admission::decide(state, quotes, book, Some(rules)),
        );
        // An append error may follow RAM application. Reconcile the applied book even on
        // Err; never reinterpret that as a fresh unplayed capability or release principal.
        let applied = self.state().books.iter().find_map(|(id, record)| {
            (record.account == token.account && record.run == Some(token.reference)).then_some(*id)
        });
        if let Some(id) = applied {
            if let Some(run) = self.runs.active.get_mut(&token.account) {
                run.books.push(id);
            }
        }
        if let Ok(Commitment::Refused(reason)) = &result {
            self.end_run(token.account, RunStopReason::Refused(*reason))?;
        }
        Ok(result?)
    }
}

struct PreparedRun {
    active: ActiveRun,
    checked: RunPreflight,
}

fn planned_run_draws(game: GameId, id: RunId, count: usize) -> Result<Vec<DrawKey>, RunError> {
    Ok((1..=count)
        .map(|index| {
            DrawKey::new(format!("{game}:run:{}:round:{index}", id.0))
                .map_err(crate::economy::owner::EconomyError::from)
        })
        .collect::<Result<Vec<_>, _>>()?)
}
