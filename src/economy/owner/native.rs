//! Local native chance is frozen only after ordinary funded admission succeeds.
use super::{BookRequest, Commitment, Economy, EconomyError, Payout};
use crate::economy::{
    admission,
    quote::{
        types::QuoteRequest,
        validate::{InvalidBook, ValidateBook},
    },
    run_draw::{DemoSeed, DrawError, DrawPlan, NativeInputs, ResolvedDraw},
    units::{AccountId, AtomicPerChip, BookId, CarryMultiplier, Cents},
};
use rand::{rngs::OsRng, TryRngCore};

#[derive(Clone)]
pub(super) enum NativeContract {
    Legacy(NativeInputs),
    AmericanAtomic(AtomicPerChip),
}

impl NativeContract {
    pub(super) fn prepare(
        &self,
        request: &QuoteRequest,
        seed: DemoSeed,
    ) -> Result<DrawPlan, DrawError> {
        match self {
            Self::Legacy(inputs) => DrawPlan::prepare(request, seed, inputs.clone()),
            Self::AmericanAtomic(unit) => DrawPlan::prepare_american_on_unit(request, seed, *unit),
        }
    }

    pub(super) fn qualification_domain(&self) -> &'static str {
        match self {
            Self::Legacy(_) => super::qualification::NATIVE_QUALIFICATION_PROTOCOL,
            Self::AmericanAtomic(_) => "edge-native-american-atomic-qualification-v2",
        }
    }
}

pub(super) enum ChanceContract {
    Native(NativeContract),
    Dragon(Box<crate::dragon_tiger::rules::continuation::PreparedContinuation>),
    Baccarat(Box<crate::baccarat::rules::continuation::PreparedContinuation>),
    Boosted(Box<crate::boosted_baccarat::rules::continuation::PreparedContinuation>),
    Blackjack(Box<crate::blackjack::rules::continuation::PreparedDeal>),
}

impl ChanceContract {
    pub(super) fn check_unit(&self, owner: &Economy) -> Result<(), EconomyError> {
        match self {
            Self::Native(NativeContract::AmericanAtomic(unit)) => {
                owner.ensure_ready()?;
                Ok(owner.state().check_unit(unit.get())?)
            }
            Self::Native(NativeContract::Legacy(_))
            | Self::Dragon(_)
            | Self::Baccarat(_)
            | Self::Boosted(_)
            | Self::Blackjack(_) => owner.ensure_native_unit(),
        }
    }
}

pub(super) struct NativeRules(pub(super) NativeContract);

impl ValidateBook for NativeRules {
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook> {
        self.0
            .prepare(request, DemoSeed::new(0))
            .map(|_| ())
            .map_err(|error| {
                if let DrawError::Invalid(invalid) = error {
                    invalid
                } else {
                    InvalidBook::Rule(error.to_string())
                }
            })
    }
}

fn native_seed() -> Result<u64, EconomyError> {
    OsRng
        .try_next_u64()
        .map_err(|_| EconomyError::NativeEntropyUnavailable)
}

impl Economy {
    /// Legacy native rules and draw contracts are denominated in hundredths of CHIP.
    pub(super) fn ensure_native_unit(&self) -> Result<(), EconomyError> {
        self.ensure_ready()?;
        if self.state().atomic_per_chip != crate::economy::units::AtomicPerChip::CENTS.get() {
            return Err(EconomyError::NativeUnitUnavailable {
                atomic_per_chip: self.state().atomic_per_chip,
            });
        }
        Ok(())
    }

    /// A persisted plan already fixes chance, so no command may move it across a close.
    pub(super) fn recover_native_draws(&mut self) -> Result<(), EconomyError> {
        let pending: Vec<_> = self
            .state()
            .books
            .iter()
            .filter_map(|(book, record)| {
                if let crate::economy::journal::ledger::BookStatus::Accepted = record.status {
                    frozen_gross(record)
                        .map(|gross| gross.and_then(|gross| frozen_award(*book, record, gross)))
                } else {
                    None
                }
            })
            .collect();
        for result in pending {
            let (book, gross, earned) = result?;
            self.settle_at(book, gross, earned, self.state().current_hour())?;
        }
        Ok(())
    }

    pub(super) fn check_native_settlement(
        &self,
        book: BookId,
        gross: Cents,
        earned: Option<CarryMultiplier>,
    ) -> Result<(), EconomyError> {
        self.ensure_ready()?;
        let record = self.record(book)?;
        if let Some(plan) = &record.blackjack_continuation {
            if Some(gross) != plan.gross(&record.blackjack_actions)?
                || earned != plan.earned(&record.blackjack_actions)?
            {
                return Err(EconomyError::SettlementMismatch(book));
            }
            return Ok(());
        }
        check_fixed_settlement(record, book, gross, earned)
    }
}

fn check_fixed_settlement(
    record: &crate::economy::journal::ledger::BookRecord,
    book: BookId,
    gross: Cents,
    earned: Option<CarryMultiplier>,
) -> Result<(), EconomyError> {
    if record.boosted_continuation.is_some() {
        return check_boosted_settlement(record, book, gross, earned);
    }
    if record.baccarat_continuation.is_some() {
        return check_baccarat_settlement(record, book, gross, earned);
    }
    if record.dragon_continuation.is_some() {
        return check_dragon_settlement(record, book, gross, earned);
    }
    check_draw_settlement(record, book, gross, earned)
}

impl Economy {
    pub(super) fn check_native_mutation(&self, book: BookId) -> Result<(), EconomyError> {
        self.ensure_ready()?;
        if self.record(book)?.chance_is_frozen() {
            return Err(EconomyError::VoidAfterChance(book));
        }
        Ok(())
    }

    pub(crate) fn commit_native(
        &mut self,
        book: BookRequest,
        inputs: NativeInputs,
    ) -> Result<Commitment, EconomyError> {
        let contract = NativeContract::Legacy(inputs);
        self.commit_native_contract(book, contract)
    }

    pub(crate) fn commit_native_american(
        &mut self,
        book: BookRequest,
    ) -> Result<Commitment, EconomyError> {
        self.ensure_ready()?;
        let contract = NativeContract::AmericanAtomic(self.quotes.policy().atomic_per_chip);
        contract.prepare(&book.request, DemoSeed::new(0))?;
        self.commit_native_contract(book, contract)
    }

    /// Commits an American book at the owner's declared atomic denomination under the
    /// independent player/sequence admission of the onchain reference
    /// ([`admission::decide_independent`]) and the atomic American table rules. Like
    /// [`Economy::commit_independent_validated`], whose legacy cent rules refuse other units,
    /// it freezes no chance: the accepted book stays open, as an admitted obligation does on
    /// chain until its beacon round. It generates the six-decimal funded admission log
    /// (CM-82).
    ///
    /// # Errors
    /// [`EconomyError::UnownedRunReference`] for a Run's book, a state at another unit, or as
    /// [`Economy::commit`].
    pub fn commit_independent_american(
        &mut self,
        book: BookRequest,
    ) -> Result<Commitment, EconomyError> {
        if book.run.is_some() {
            return Err(EconomyError::UnownedRunReference);
        }
        self.ensure_ready()?;
        let unit = self.quotes.policy().atomic_per_chip;
        self.state().check_unit(unit.get())?;
        self.prepare_book(&book)?;
        let rules = NativeRules(NativeContract::AmericanAtomic(unit));
        self.commit_prepared(book, Cents::ZERO, None, |state, quotes, book| {
            admission::decide_independent(state, quotes, book, Some(&rules))
        })
    }

    fn commit_native_contract(
        &mut self,
        book: BookRequest,
        contract: NativeContract,
    ) -> Result<Commitment, EconomyError> {
        let rules = NativeRules(contract.clone());
        self.commit_as_planned_funded(
            book,
            Cents::ZERO,
            Some(ChanceContract::Native(contract)),
            |state, quotes, book| admission::decide(state, quotes, book, Some(&rules)),
        )
    }

    pub(super) fn fresh_native_plan(
        &self,
        book: &BookRequest,
        contract: &NativeContract,
    ) -> Result<DrawPlan, EconomyError> {
        let seed = self.new_native_seed(book, contract)?;
        let seed = DemoSeed::new(seed);
        if self.state().books.values().any(|record| {
            record
                .draw_plan
                .as_ref()
                .is_some_and(|plan| plan.seed() == seed)
        }) {
            return Err(EconomyError::NativeEntropyUnavailable);
        }
        Ok(contract.prepare(&book.request, seed)?)
    }

    fn new_native_seed(
        &self,
        book: &BookRequest,
        contract: &NativeContract,
    ) -> Result<u64, EconomyError> {
        if let Some(seed) = self.qualification_seed {
            return self.qualification_native_seed(seed, book, contract);
        }
        #[cfg(test)]
        if let Some(scripted) = self.native_entropy.take() {
            return scripted.map_err(|()| EconomyError::NativeEntropyUnavailable);
        }
        native_seed()
    }

    pub(crate) fn resume_native(
        &mut self,
        account: AccountId,
        book: BookId,
    ) -> Result<(ResolvedDraw, Payout), EconomyError> {
        let draw = self.native_draw(account, book)?;
        let payout = self.resume_settlement(book, draw.gross(), None)?;
        Ok((draw, payout))
    }

    /// Reads an already public native result without running boundaries or cleanup.
    pub(crate) fn finalized_native(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<(ResolvedDraw, Payout), EconomyError> {
        let draw = self.native_draw(account, book)?;
        match self.record(book)?.status {
            crate::economy::journal::ledger::BookStatus::Finalized { .. } => {}
            crate::economy::journal::ledger::BookStatus::Accepted
            | crate::economy::journal::ledger::BookStatus::Settled { .. }
            | crate::economy::journal::ledger::BookStatus::Voided { .. } => {
                return Err(EconomyError::SettlementMismatch(book));
            }
        }
        let payout = self.settlement_payout(book, draw.gross(), None)?;
        Ok((draw, payout))
    }

    /// Projects the balance immediately around the original settlement, at its scale.
    pub(crate) fn native_settlement_balances(
        &self,
        account: AccountId,
        book: BookId,
    ) -> Result<(Cents, Cents), EconomyError> {
        self.check_native_receipt(account, book)?;
        let mut replay =
            super::Journal::at_atomic_scale(self.state().genesis, self.state().atomic_per_chip)?;
        for envelope in self.history()? {
            let before = replay
                .state()
                .accounts
                .get(&account)
                .map(|seat| seat.available);
            replay_settlement_event(&mut replay, envelope.clone(), book)?;
            if let super::EconomicEvent::Settled(receipt) = envelope.event {
                if receipt.book != book {
                    continue;
                }
                let after = replay
                    .state()
                    .accounts
                    .get(&account)
                    .map(|seat| seat.available);
                return before
                    .zip(after)
                    .ok_or(EconomyError::SettlementMismatch(book));
            }
        }
        Err(EconomyError::SettlementMismatch(book))
    }

    fn check_native_receipt(&self, account: AccountId, book: BookId) -> Result<(), EconomyError> {
        let record = self.record(book)?;
        if let Some(result) = self.check_continuation_receipt(account, book, record) {
            result?;
        } else {
            self.native_draw(account, book)?;
        }
        Ok(())
    }

    fn check_continuation_receipt(
        &self,
        account: AccountId,
        book: BookId,
        record: &crate::economy::journal::ledger::BookRecord,
    ) -> Option<Result<(), EconomyError>> {
        if record.boosted_continuation.is_some() {
            return Some(self.boosted_plan(account, book).map(|_| ()));
        }
        if record.baccarat_continuation.is_some() {
            return Some(self.baccarat_plan(account, book).map(|_| ()));
        }
        if record.dragon_continuation.is_some() {
            return Some(self.dragon_plan(account, book).map(|_| ()));
        }
        None
    }
    fn native_draw(&self, account: AccountId, book: BookId) -> Result<ResolvedDraw, EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        let record = self
            .state()
            .books
            .get(&book)
            .ok_or(EconomyError::UnknownBook(book))?;
        if record.account != account {
            return Err(EconomyError::ForeignNativeBook(book));
        }
        let plan = record
            .draw_plan
            .clone()
            .ok_or(EconomyError::OpaqueNativeBook(book))?;
        Ok(plan.resolve(plan.request())?)
    }
}

fn check_baccarat_settlement(
    record: &crate::economy::journal::ledger::BookRecord,
    book: BookId,
    gross: Cents,
    earned: Option<CarryMultiplier>,
) -> Result<(), EconomyError> {
    if let Some(plan) = &record.baccarat_continuation {
        if gross != plan.gross()? || earned.is_some() {
            return Err(EconomyError::SettlementMismatch(book));
        }
    }
    Ok(())
}

fn check_dragon_settlement(
    record: &crate::economy::journal::ledger::BookRecord,
    book: BookId,
    gross: Cents,
    earned: Option<CarryMultiplier>,
) -> Result<(), EconomyError> {
    if let Some(plan) = &record.dragon_continuation {
        if gross != plan.gross()? || earned.is_some() {
            return Err(crate::economy::journal::ledger::DomainError::NativeDraw {
                book,
                detail: "settlement differs from accepted Dragon chance",
            }
            .into());
        }
    }
    Ok(())
}

fn check_draw_settlement(
    record: &crate::economy::journal::ledger::BookRecord,
    book: BookId,
    gross: Cents,
    earned: Option<CarryMultiplier>,
) -> Result<(), EconomyError> {
    let Some(plan) = &record.draw_plan else {
        return Ok(());
    };
    if gross != plan.resolve(plan.request())?.gross() || earned.is_some() {
        return Err(crate::economy::journal::ledger::DomainError::NativeDraw {
            book,
            detail: "settlement differs from the accepted native draw",
        }
        .into());
    }
    Ok(())
}

fn replay_settlement_event(
    replay: &mut super::Journal,
    envelope: crate::economy::journal::events::Envelope,
    book: BookId,
) -> Result<(), EconomyError> {
    match replay.apply(envelope) {
        super::ApplyOutcome::Applied { drained } => {
            if !drained.is_empty() {
                return Err(EconomyError::SettlementMismatch(book));
            }
        }
        super::ApplyOutcome::Duplicate
        | super::ApplyOutcome::Buffered
        | super::ApplyOutcome::Quarantined(_) => {
            return Err(EconomyError::SettlementMismatch(book));
        }
    }
    Ok(())
}

fn check_boosted_settlement(
    record: &crate::economy::journal::ledger::BookRecord,
    book: BookId,
    gross: Cents,
    earned: Option<CarryMultiplier>,
) -> Result<(), EconomyError> {
    if let Some(plan) = &record.boosted_continuation {
        if gross != plan.gross()? || earned.is_some() {
            return Err(EconomyError::SettlementMismatch(book));
        }
    }
    Ok(())
}

fn frozen_fixed_gross(
    record: &crate::economy::journal::ledger::BookRecord,
) -> Option<Result<Cents, EconomyError>> {
    record
        .draw_plan
        .as_ref()
        .map(|plan| {
            plan.resolve(plan.request())
                .map(|draw| draw.gross())
                .map_err(EconomyError::from)
        })
        .or_else(|| {
            record
                .dragon_continuation
                .as_ref()
                .map(|plan| plan.gross().map_err(EconomyError::from))
        })
        .or_else(|| {
            record
                .baccarat_continuation
                .as_ref()
                .map(|plan| plan.gross().map_err(EconomyError::from))
        })
        .or_else(|| {
            record
                .boosted_continuation
                .as_ref()
                .map(|plan| plan.gross().map_err(EconomyError::from))
        })
}

fn frozen_gross(
    record: &crate::economy::journal::ledger::BookRecord,
) -> Option<Result<Cents, EconomyError>> {
    if let Some(plan) = &record.blackjack_continuation {
        plan.gross(&record.blackjack_actions)
            .map_err(EconomyError::from)
            .transpose()
    } else {
        frozen_fixed_gross(record)
    }
}

fn frozen_award(
    book: BookId,
    record: &crate::economy::journal::ledger::BookRecord,
    gross: Cents,
) -> Result<(BookId, Cents, Option<CarryMultiplier>), EconomyError> {
    let earned = record
        .blackjack_continuation
        .as_ref()
        .map(|plan| plan.earned(&record.blackjack_actions))
        .transpose()?
        .flatten();
    Ok((book, gross, earned))
}
