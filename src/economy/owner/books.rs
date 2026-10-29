//! Book commands: commit, settle, advance, void and add stake (ECONOMY §3.1, §3.5 "Entry",
//! §11 "Settle at the draw").
use crate::economy::{
    admission::{self, AdmissionError, LiveLimit, Verdict, Wager},
    journal::{
        events::{
            Accepted, CarryBooked, ContractAdvanced, CrapsState, EconomicEvent, Finalized,
            RefusalReason, Refused, RuleMargin, RunRef, Settled, StakeAdded, StakeKind, Voided,
        },
        ledger::{BookRecord, BookStatus, DomainError, LedgerState},
    },
    owner::{Economy, EconomyError},
    quote::{
        carry::CarryModel,
        policy::Profile,
        types::{Carry, GameId, Quote, QuoteRequest},
        validate::ValidateBook,
        QuoteService,
    },
    ratio::Ratio,
    units::{AccountId, BookId, CarryMultiplier, Cents, DrawKey, Tranche},
};

/// A book submitted for funded acceptance: the request, the quote it was priced at and the
/// draw its outcome comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRequest {
    pub account: AccountId,
    pub request: QuoteRequest,
    pub quote: Quote,
    pub draw_key: DrawKey,
    pub run: Option<RunRef>,
}

/// What `commit` decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commitment {
    Accepted(BookId),
    Refused(RefusalReason),
}

/// The split of a settlement's gross (`credit(gross)` of §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Payout {
    pub paid_now: Cents,
    pub queued: Cents,
}

fn sum(a: Cents, b: Cents) -> Result<Cents, EconomyError> {
    Ok(a.checked_add(b).ok_or(DomainError::Overflow)?)
}

fn difference(a: Cents, b: Cents) -> Result<Cents, EconomyError> {
    Ok(a.checked_sub(b).ok_or(DomainError::Overflow)?)
}

impl Economy {
    pub(super) fn record(&self, book: BookId) -> Result<&BookRecord, EconomyError> {
        self.state()
            .books
            .get(&book)
            .ok_or(EconomyError::UnknownBook(book))
    }

    /// The book, which must be accepted and not yet settled.
    fn open_book(&self, book: BookId) -> Result<&BookRecord, EconomyError> {
        let record = self.record(book)?;
        match record.status {
            BookStatus::Accepted => Ok(record),
            BookStatus::Settled { .. }
            | BookStatus::Finalized { .. }
            | BookStatus::Voided { .. } => Err(EconomyError::BookClosed {
                book,
                stage: record.status.name(),
            }),
        }
    }

    /// Funded acceptance (ECONOMY §3.4, §11): runs admission against the live state
    /// ([`admission::decide`]) and writes `accepted` with the open epoch, the posted m, the
    /// draw key and the margins of A1–A6, or writes `refused` with the binding reason and its
    /// live limit and changes no balance. The game's own rules are not checked; see
    /// [`Economy::commit_validated`].
    ///
    /// # Errors
    ///
    /// An unknown account, a request that is not a well-formed book, the clock behind a
    /// closed boundary, or a refused event.
    pub fn commit(&mut self, book: BookRequest) -> Result<Commitment, EconomyError> {
        self.commit_with(book, None)
    }

    /// [`Economy::commit`] with the game's `validate_book` hook first (§11 "Validation before
    /// Accept"): a maximum it enforces refuses at A7, a minimum at `below_minimum_stake`, any
    /// other rule at `invalid_book`.
    ///
    /// # Errors
    ///
    /// As [`Economy::commit`].
    pub fn commit_validated(
        &mut self,
        book: BookRequest,
        rules: &dyn ValidateBook,
    ) -> Result<Commitment, EconomyError> {
        self.commit_with(book, Some(rules))
    }

    /// Reference-only commitment for onchain request logs whose player/sequence factors
    /// have independent outcomes on one beacon target. The terminal uses
    /// [`Economy::commit_validated`]. Replay the request envelope through
    /// [`admission::decide_independent`] to reproduce its admission margins.
    ///
    /// # Errors
    ///
    /// As [`Economy::commit`].
    pub fn commit_independent_validated(
        &mut self,
        book: BookRequest,
        rules: &dyn ValidateBook,
    ) -> Result<Commitment, EconomyError> {
        self.commit_as(book, |state, quotes, book| {
            admission::decide_independent(state, quotes, book, Some(rules))
        })
    }

    /// The conditioning device of the research simulator (`c2_forced_win`): commits a book
    /// that passes the quote, halt and balance checks but skips A1–A8, so tests and fixtures
    /// can reach states no admitted book reaches in one draw (a queue, a book admission
    /// refuses). Its `accepted` carries no margins, which the invariant-8 replay reports. Only
    /// the local and testnet profile allows it.
    ///
    /// # Errors
    ///
    /// [`EconomyError::ForcedOnMainnet`] on the mainnet profile, and as [`Economy::commit`].
    pub fn commit_forced(&mut self, book: BookRequest) -> Result<Commitment, EconomyError> {
        if self.quotes.policy().profile == Profile::Mainnet {
            return Err(EconomyError::ForcedOnMainnet);
        }
        self.commit_as(book, |state, quotes, book| {
            Ok(admission::precheck(state, quotes, book, None)?
                .unwrap_or(Verdict::Accept(Vec::new())))
        })
    }

    fn commit_with(
        &mut self,
        book: BookRequest,
        rules: Option<&dyn ValidateBook>,
    ) -> Result<Commitment, EconomyError> {
        self.commit_as(book, |state, quotes, book| {
            admission::decide(state, quotes, book, rules)
        })
    }

    fn commit_as(
        &mut self,
        book: BookRequest,
        verdict: impl FnOnce(
            &LedgerState,
            &QuoteService,
            &BookRequest,
        ) -> Result<Verdict, AdmissionError>,
    ) -> Result<Commitment, EconomyError> {
        if book.run.is_some() {
            return Err(EconomyError::UnownedRunReference);
        }
        self.commit_as_funded(book, Cents::ZERO, verdict)
    }

    pub(super) fn commit_as_funded(
        &mut self,
        book: BookRequest,
        reserved_allowance: Cents,
        verdict: impl FnOnce(
            &LedgerState,
            &QuoteService,
            &BookRequest,
        ) -> Result<Verdict, AdmissionError>,
    ) -> Result<Commitment, EconomyError> {
        self.commit_as_planned_funded(book, reserved_allowance, None, verdict)
    }

    pub(super) fn commit_as_planned_funded(
        &mut self,
        book: BookRequest,
        reserved_allowance: Cents,
        inputs: Option<super::native::ChanceContract>,
        verdict: impl FnOnce(
            &LedgerState,
            &QuoteService,
            &BookRequest,
        ) -> Result<Verdict, AdmissionError>,
    ) -> Result<Commitment, EconomyError> {
        self.prepare_commit(&book, inputs.as_ref())?;
        self.commit_prepared(book, reserved_allowance, inputs, verdict)
    }

    /// Decides and records a book whose denomination and state checks already passed.
    pub(super) fn commit_prepared(
        &mut self,
        book: BookRequest,
        reserved_allowance: Cents,
        inputs: Option<super::native::ChanceContract>,
        verdict: impl FnOnce(
            &LedgerState,
            &QuoteService,
            &BookRequest,
        ) -> Result<Verdict, AdmissionError>,
    ) -> Result<Commitment, EconomyError> {
        let decision = self.funded_commit_decision(&book, reserved_allowance, verdict)?;
        let margins = match decision {
            Verdict::Accept(margins) => margins,
            Verdict::Refuse { reason, live_limit } => {
                self.emit(EconomicEvent::Refused(Refused {
                    account: book.account,
                    model_id: book.quote.terms.model_id.clone(),
                    reason,
                    live_limit,
                }))?;
                return Ok(Commitment::Refused(reason));
            }
        };
        let accepted = self.prepared_acceptance(book, inputs, margins)?;
        let id = accepted.book;
        self.emit(EconomicEvent::Accepted(Box::new(accepted)))?;
        Ok(Commitment::Accepted(id))
    }

    fn prepare_commit(
        &mut self,
        book: &BookRequest,
        inputs: Option<&super::native::ChanceContract>,
    ) -> Result<(), EconomyError> {
        if let Some(contract) = inputs {
            contract.check_unit(self)?;
        } else {
            self.ensure_native_unit()?;
        }
        self.prepare_book(book)
    }

    /// The state checks of a commit after its denomination check.
    pub(super) fn prepare_book(&mut self, book: &BookRequest) -> Result<(), EconomyError> {
        self.catch_up()?;
        self.known(book.account)?;
        self.state()
            .check_lightning_round(book.account, book.quote.terms.game)?;
        self.state()
            .exposure
            .check_draw(book.quote.terms.game, &book.draw_key)?;
        Ok(())
    }

    fn funded_commit_decision(
        &self,
        book: &BookRequest,
        reserved_allowance: Cents,
        verdict: impl FnOnce(
            &LedgerState,
            &QuoteService,
            &BookRequest,
        ) -> Result<Verdict, AdmissionError>,
    ) -> Result<Verdict, EconomyError> {
        let decision = if self.notice_blocks(book) {
            Verdict::Refuse {
                reason: RefusalReason::AdmissionHalted,
                live_limit: None,
            }
        } else {
            verdict(self.state(), &self.quotes, book)?
        };
        self.reservation_verdict(book, decision, reserved_allowance)
    }

    fn prepared_acceptance(
        &self,
        book: BookRequest,
        inputs: Option<super::native::ChanceContract>,
        margins: Vec<RuleMargin>,
    ) -> Result<Accepted, EconomyError> {
        let draw_plan = match inputs.as_ref() {
            Some(super::native::ChanceContract::Native(contract)) => {
                Some(self.fresh_native_plan(&book, contract)?)
            }
            Some(
                super::native::ChanceContract::Dragon(_)
                | super::native::ChanceContract::Baccarat(_)
                | super::native::ChanceContract::Boosted(_)
                | super::native::ChanceContract::Blackjack(_),
            )
            | None => None,
        };
        let state = self.state();
        let id = BookId(
            state
                .books
                .last_key_value()
                .map_or(1, |(last, _)| last.0 + 1),
        );
        let mut accepted = Accepted {
            draw_plan,
            dragon_continuation: None,
            baccarat_continuation: None,
            boosted_continuation: None,
            blackjack_continuation: None,
            book: id,
            account: book.account,
            table: book.quote.terms.game,
            run: book.run,
            multiplier: state.clock.posted_multiplier,
            epoch: state.clock.open_epoch,
            draw_key: book.draw_key,
            margins,
            quote: book.quote,
        };
        self.bind_continuation(&mut accepted, inputs)?;
        Ok(accepted)
    }

    fn bind_continuation(
        &self,
        accepted: &mut Accepted,
        inputs: Option<super::native::ChanceContract>,
    ) -> Result<(), EconomyError> {
        if let Some(super::native::ChanceContract::Blackjack(prepared)) = inputs {
            accepted.blackjack_continuation = Some(
                crate::economy::blackjack_continuation::BlackjackContinuation::bind(
                    accepted,
                    *prepared,
                    crate::economy::blackjack_continuation::latest(
                        self.state(),
                        accepted.account,
                        accepted.table,
                    ),
                )?,
            );
            return Ok(());
        }
        self.bind_fixed_continuation(accepted, inputs)
    }

    fn bind_fixed_continuation(
        &self,
        accepted: &mut Accepted,
        inputs: Option<super::native::ChanceContract>,
    ) -> Result<(), EconomyError> {
        if let Some(super::native::ChanceContract::Boosted(transition)) = inputs {
            let prior = crate::economy::boosted_continuation::latest(
                self.state(),
                accepted.account,
                transition.before().variant(),
            );
            accepted.boosted_continuation = Some(
                crate::economy::boosted_continuation::BoostedContinuation::bind(
                    accepted,
                    *transition,
                    prior,
                )?,
            );
            return Ok(());
        }
        if let Some(super::native::ChanceContract::Dragon(ref transition)) = inputs {
            accepted.dragon_continuation = Some(
                crate::economy::dragon_continuation::DragonContinuation::bind(
                    accepted,
                    *transition.clone(),
                    crate::economy::dragon_continuation::latest(self.state(), accepted.account),
                )?,
            );
        }
        if let Some(super::native::ChanceContract::Baccarat(transition)) = inputs {
            let prior = crate::economy::baccarat_continuation::latest(
                self.state(),
                accepted.account,
                transition.before().seat(),
            );
            accepted.baccarat_continuation = Some(
                crate::economy::baccarat_continuation::BaccaratContinuation::bind(
                    accepted,
                    *transition,
                    prior,
                )?,
            );
        }
        Ok(())
    }

    /// Validation before Accept (§11; D31, D75): quotes `request` and commits it through
    /// [`Economy::commit_validated`] with the game's own settlement rules, so a book the game
    /// would fail to settle is written as `refused` and never accepted.
    ///
    /// # Errors
    ///
    /// An unknown account, a request the quote service cannot price (not a refusal of a
    /// well-formed book), the clock behind a closed boundary, or a refused event.
    pub fn submit(
        &mut self,
        account: AccountId,
        request: QuoteRequest,
        rules: &impl ValidateBook,
        draw_key: DrawKey,
    ) -> Result<Commitment, EconomyError> {
        let quote = self.quotes.quote(&request)?;
        self.commit_validated(
            BookRequest {
                account,
                request,
                quote,
                draw_key,
                run: None,
            },
            rules,
        )
    }

    /// The live single-bettor limit of `wager` on `draw` now (ECONOMY §3.4 "Published
    /// limits"), with the game's `validate_book` hook for A7 when given.
    ///
    /// # Errors
    ///
    /// A wager the quote service cannot price, or overflow in the state.
    pub fn live_limit(
        &self,
        wager: &Wager,
        draw: &DrawKey,
        rules: Option<&dyn ValidateBook>,
    ) -> Result<LiveLimit, EconomyError> {
        self.ensure_ready()?;
        Ok(admission::live_limit(
            self.state(),
            &self.quotes,
            wager,
            draw,
            rules,
        )?)
    }

    /// The live limit for an account, including its already-funded carry redemption.
    /// Game maxima still apply; another account's carry selector grants no paid right.
    ///
    /// # Errors
    ///
    /// A wager the quote service cannot price, or overflow in the state.
    pub fn live_limit_for(
        &self,
        account: AccountId,
        wager: &Wager,
        draw: &DrawKey,
        rules: Option<&dyn ValidateBook>,
    ) -> Result<LiveLimit, EconomyError> {
        self.ensure_ready()?;
        Ok(admission::live_limit_for(
            self.state(),
            &self.quotes,
            account,
            wager,
            draw,
            rules,
        )?)
    }

    /// The payout of `gross`: principal first, then profit from house cash while the queue
    /// is empty; any unpaid profit queues (§3.5 "Entry").
    fn payout(&self, record: &BookRecord, gross: Cents) -> Result<Payout, EconomyError> {
        let principal = record.principal()?;
        let profit = difference(gross, principal)?.max(Cents::ZERO);
        let returned = difference(gross, profit)?;
        let house = difference(
            sum(self.state().custody.house_cash, record.locked()?)?,
            returned,
        )?;
        let paid_profit = if self.state().is_queue_empty()? {
            profit.min(house)
        } else {
            Cents::ZERO
        };
        Ok(Payout {
            paid_now: sum(returned, paid_profit)?,
            queued: difference(profit, paid_profit)?,
        })
    }

    /// Settles the drawn outcome of a book at its terminal draw and finalizes it in the same
    /// call (§11 "Settle at the draw"); unpaid profit queues in the current hour's tranche,
    /// and the house cash it leaves, a losing stake included, is harvested at once.
    ///
    /// # Errors
    ///
    /// An unknown or closed book, a gross outside 0 ..= locked + max profit, the clock
    /// behind a closed boundary, or a refused event.
    pub fn settle(&mut self, book: BookId, gross: Cents) -> Result<Payout, EconomyError> {
        self.settle_carrying(book, gross, None)
    }

    /// [`Economy::settle`] for a Lightning Blackjack round that may earn a carry: with
    /// `earned`, the carry (m, L = the round's fee) is booked as a contract right after the
    /// round finalizes (`carry_booked`, ECONOMY §14), with its payable ⌈h(m)·L⌉ from the
    /// carry model and its life ending at the 7th close after this epoch.
    ///
    /// # Errors
    ///
    /// As [`Economy::settle`]; a carry on a book that is not a Lightning Blackjack round, or
    /// a multiplier the model does not offer. Nothing is journaled then.
    pub fn settle_carrying(
        &mut self,
        book: BookId,
        gross: Cents,
        earned: Option<CarryMultiplier>,
    ) -> Result<Payout, EconomyError> {
        self.check_native_settlement(book, gross, earned)?;
        let record = self.record(book)?;
        let native = record.chance_is_frozen();
        let tranche = self.catch_up()?;
        if native {
            return self.settlement_payout(book, gross, earned);
        }
        self.settle_at(book, gross, earned, tranche)
    }

    /// Finish a known draw in the current ledger window before advancing the clock.
    pub(super) fn settle_at(
        &mut self,
        book: BookId,
        gross: Cents,
        earned: Option<CarryMultiplier>,
        tranche: Tranche,
    ) -> Result<Payout, EconomyError> {
        let carry = self.earned_carry(book, earned)?;
        let record = self.open_book(book)?;
        let ceiling = sum(record.locked()?, record.max_profit)?;
        if gross.0 < 0 || gross > ceiling {
            self.fault_now(
                crate::economy::journal::halt::FaultKind::Settlement,
                "accepted book settlement exceeded its frozen gross bounds",
            )?;
            return Err(EconomyError::GrossOutOfBounds {
                book,
                gross,
                ceiling,
            });
        }
        let payout = self.payout(record, gross)?;
        let units = record.credit;
        self.emit(EconomicEvent::Settled(Settled {
            book,
            gross,
            paid_now: payout.paid_now,
            queued: payout.queued,
            tranche,
            earned_carry: carry,
        }))?;
        let epoch = self.state().clock.open_epoch;
        self.emit(EconomicEvent::Finalized(Finalized { book, epoch, units }))?;
        if let Some(carry) = carry {
            self.emit(EconomicEvent::CarryBooked(carry))?;
        }
        self.harvest()?;
        self.service_winddown()?;
        Ok(payout)
    }

    /// Finish a drawn award before any command or boundary can spend its reservation.
    pub(super) fn recover_carry_award(&mut self) -> Result<(), EconomyError> {
        let Some(award) = self
            .state()
            .exposure
            .pending_awards
            .values()
            .next()
            .copied()
        else {
            return Ok(());
        };
        let record = self.record(award.book)?;
        match record.status {
            BookStatus::Settled { .. } => {
                let event = Finalized {
                    book: award.book,
                    epoch: self.state().clock.open_epoch,
                    units: record.credit,
                };
                self.emit(EconomicEvent::Finalized(event))?;
            }
            BookStatus::Finalized { .. } => {}
            BookStatus::Accepted | BookStatus::Voided { .. } => {
                return Err(DomainError::Carry {
                    book: award.book,
                    detail: "a pending award must come from a settled round",
                }
                .into());
            }
        }
        self.emit(EconomicEvent::CarryBooked(award.into()))?;
        self.harvest()
    }

    /// The `carry_booked` a settlement of `book` writes when it earned `earned`.
    fn earned_carry(
        &self,
        book: BookId,
        earned: Option<CarryMultiplier>,
    ) -> Result<Option<CarryBooked>, EconomyError> {
        let Some(multiplier) = earned else {
            return Ok(None);
        };
        let record = self.open_book(book)?;
        let model = self.quotes.registry().lightning_carry();
        if record.table != GameId::LightningBlackjack || !model.offers(multiplier) {
            return Err(EconomyError::InvalidCarry { book, multiplier });
        }
        let carry = Carry {
            multiplier,
            limit: record.fees,
        };
        Ok(Some(CarryBooked {
            book,
            account: record.account,
            carry,
            payable: model.payable(carry)?,
            exposure: CarryModel::exposure(carry)?,
            forfeit_at: self.state().carry_forfeit_epoch()?,
        }))
    }

    /// Moves a Craps contract on between rolls (`contract_advanced`, no cash effect).
    ///
    /// # Errors
    ///
    /// An unknown, closed or non-Craps book, the clock behind a closed boundary, or a
    /// refused event.
    pub fn advance(&mut self, book: BookId, state: CrapsState) -> Result<(), EconomyError> {
        self.check_native_mutation(book)?;
        self.catch_up()?;
        if self.open_book(book)?.table != GameId::Craps {
            return Err(EconomyError::NotACrapsContract(book));
        }
        self.emit(EconomicEvent::ContractAdvanced(ContractAdvanced {
            book,
            state,
        }))
    }

    /// Voids a book before chance: refunds principal and fees and issues nothing. Chance is
    /// consumed once the book has advanced, taken a contingent stake or settled.
    ///
    /// # Errors
    ///
    /// An unknown book, a book past chance, the clock behind a closed boundary, or a
    /// refused event.
    pub fn void(&mut self, book: BookId) -> Result<Cents, EconomyError> {
        self.check_native_mutation(book)?;
        self.catch_up()?;
        let record = self.record(book)?;
        let drawn = match record.status {
            BookStatus::Accepted => {
                record.run.is_some() || record.contract.is_some() || record.added_stake.0 > 0
            }
            BookStatus::Settled { .. } | BookStatus::Finalized { .. } => true,
            BookStatus::Voided { .. } => {
                return Err(EconomyError::BookClosed {
                    book,
                    stage: record.status.name(),
                });
            }
        };
        if drawn {
            return Err(EconomyError::VoidAfterChance(book));
        }
        let refund = record.locked()?;
        let epoch = self.state().clock.open_epoch;
        self.emit(EconomicEvent::Voided(Voided {
            book,
            epoch,
            units: Ratio::ZERO,
            refund,
        }))?;
        Ok(refund)
    }

    /// Adds a contingent stake the quote priced (split, double, insurance).
    ///
    /// # Errors
    ///
    /// An unknown or closed book, a non-positive amount, an amount above the available
    /// balance or the priced contingent stake, the clock behind a closed boundary, or a
    /// refused event.
    pub fn add_stake(
        &mut self,
        book: BookId,
        amount: Cents,
        kind: StakeKind,
    ) -> Result<(), EconomyError> {
        self.check_native_mutation(book)?;
        self.catch_up()?;
        if amount.0 <= 0 {
            return Err(EconomyError::NonPositiveAmount("added stake"));
        }
        let record = self.open_book(book)?;
        let limit = record.max_contingent_stake;
        if sum(record.added_stake, amount)? > limit {
            return Err(EconomyError::ContingentStakeExceeded { book, limit });
        }
        let account = record.account;
        let available = self.available(account)?;
        if amount > available {
            return Err(EconomyError::InsufficientBalance {
                account,
                needed: amount,
                available,
            });
        }
        self.emit(EconomicEvent::StakeAdded(StakeAdded { book, amount, kind }))
    }
}
