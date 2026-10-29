//! Book lifecycle handlers: accept, add stake, advance a contract, settle, finalize, void
//! (ECONOMY §3.1, §3.5 "Entry", §11; invariants 2, 7 and 14).
use crate::economy::{
    journal::{
        boost::scale_by,
        events::{Accepted, ContractAdvanced, Finalized, Settled, StakeAdded, Voided},
        exposure::OpenBook,
        ledger::{
            add, non_negative, take, BookRecord, BookStatus, DomainError, LedgerState, QuoteFault,
        },
    },
    quote::{
        policy::Profile,
        types::{Eligibility, GameId, QuoteTerms},
    },
    ratio::Ratio,
    units::{AccountId, BookId, Cents, SignedSubAtomic, SubAtomic},
};

const CRAPS_POINTS: [u8; 6] = [4, 5, 6, 8, 9, 10];

fn invalid(book: BookId, record: &BookRecord, event: &'static str) -> DomainError {
    DomainError::InvalidTransition {
        book,
        from: record.status.name(),
        event,
    }
}

/// The book, which must still be accepted and unsettled.
fn open_book<'a>(
    state: &'a LedgerState,
    book: BookId,
    event: &'static str,
) -> Result<&'a BookRecord, DomainError> {
    let record = state.book(book)?;
    match record.status {
        BookStatus::Accepted => Ok(record),
        BookStatus::Settled { .. } | BookStatus::Finalized { .. } | BookStatus::Voided { .. } => {
            Err(invalid(book, record, event))
        }
    }
}

/// Settlement bounds: amounts, the frozen ceiling (added stake counted) and D67.
fn check_settlement(e: &Settled, record: &BookRecord) -> Result<(), DomainError> {
    let bounds = |detail| DomainError::SettlementBounds {
        book: e.book,
        detail,
    };
    if e.gross.0 < 0 || e.paid_now.0 < 0 || e.queued.0 < 0 {
        return Err(bounds("negative amount"));
    }
    if add(e.paid_now, e.queued)? != e.gross {
        return Err(bounds("paid now + queued must equal gross"));
    }
    if e.gross > add(record.locked()?, record.max_profit)? {
        return Err(bounds("profit above the max profit frozen at acceptance"));
    }
    let profit = e.gross.checked_sub(record.principal()?);
    let profit = profit.ok_or(DomainError::Overflow)?.max(Cents::ZERO);
    if e.queued > profit {
        return Err(bounds("principal must be paid before profit queues"));
    }
    Ok(())
}

impl LedgerState {
    /// D64: the sealed terms must agree with the ledger's κ, profile and active policy.
    fn check_terms(&self, terms: &QuoteTerms) -> Result<(), DomainError> {
        let inconsistent = DomainError::QuoteInconsistent;
        let expected = match (terms.eligibility, terms.pricing.cost()) {
            (Eligibility::Earns, Some(cost)) if cost.is_positive() => {
                cost.checked_mul(Ratio::integer(i128::from(self.genesis.kappa)))?
            }
            _ => Ratio::ZERO,
        };
        if terms.credit != expected {
            return Err(inconsistent(QuoteFault::Credit));
        }
        if let (Eligibility::TestnetOnly(_), Profile::Mainnet) =
            (terms.eligibility, self.genesis.profile)
        {
            return Err(inconsistent(QuoteFault::Eligibility));
        }
        if terms.policy_hash != self.active_policy() {
            return Err(inconsistent(QuoteFault::PolicyHash));
        }
        Ok(())
    }

    fn check_quote(&self, e: &Accepted) -> Result<(), DomainError> {
        if self.books.contains_key(&e.book) {
            return Err(DomainError::DuplicateBook(e.book));
        }
        if !e.quote.is_sealed() {
            return Err(DomainError::UnsealedQuote);
        }
        let terms = &e.quote.terms;
        if let Eligibility::NotOfferedForValue(_) = terms.eligibility {
            return Err(DomainError::NotOfferedForValue);
        }
        self.check_terms(terms)?;
        if e.table != terms.game {
            return Err(DomainError::TableMismatch {
                table: e.table,
                quoted: terms.game,
            });
        }
        Ok(())
    }

    fn check_admission(&self, e: &Accepted) -> Result<(), DomainError> {
        if self.admission_blocked(e.account, &e.quote.terms) {
            return Err(DomainError::Admission("admission is halted"));
        }
        self.check_epoch("accepted", e.epoch)?;
        if !e.multiplier.is_postable() {
            return Err(DomainError::MultiplierOutOfRange(e.multiplier));
        }
        let posted = self.clock.posted_multiplier;
        if e.multiplier != posted {
            return Err(DomainError::MultiplierNotPosted {
                posted,
                got: e.multiplier,
            });
        }
        Ok(())
    }

    /// One-account carries require sequential rounds; a pending redemption cannot
    /// coexist with a newer round whose carry a void could otherwise overwrite.
    pub(crate) fn check_lightning_round(
        &self,
        account: AccountId,
        game: GameId,
    ) -> Result<(), DomainError> {
        let pending = || {
            self.books.values().any(|book| {
                book.account == account
                    && book.table == GameId::LightningBlackjack
                    && book.status == BookStatus::Accepted
            })
        };
        if game == GameId::LightningBlackjack && pending() {
            return Err(DomainError::ConcurrentLightningRound(account));
        }
        Ok(())
    }

    pub(crate) fn accept(&mut self, e: &Accepted) -> Result<(), DomainError> {
        self.check_quote(e)?;
        super::native_draw::accept(self, e)?;
        self.check_admission(e)?;
        self.check_lightning_round(e.account, e.table)?;
        let terms = &e.quote.terms;
        non_negative("max contingent stake", terms.max_contingent_stake)?;
        let (credit_floor, credit_dust) = SubAtomic::floor_of(terms.credit)?;
        let inputs = self.inputs.on_accept(e.book, &e.draw_key, terms)?;
        let exposure = self
            .exposure
            .accepted(
                e.book,
                OpenBook {
                    table: e.table,
                    draw: e.draw_key.clone(),
                    max_profit: terms.max_profit,
                    after_hour: self.clock.last_hour.map(|closed| closed.hour),
                    terms: terms.clone(),
                },
            )?
            .redeemed(e.account, e.book, terms)?;
        let cost = add(terms.stake, terms.fees)?;
        let mut view = self.account(e.account);
        view.available = take("available balance", view.available, cost)?;
        view.locked = add(view.locked, cost)?;
        view.debited = add(view.debited, cost)?;
        view.pending_credit = view
            .pending_credit
            .checked_add(credit_floor)
            .ok_or(DomainError::Overflow)?;
        let record = BookRecord {
            account: e.account,
            table: e.table,
            run: e.run,
            quote_id: e.quote.id,
            stake: terms.stake,
            added_stake: Cents::ZERO,
            max_contingent_stake: terms.max_contingent_stake,
            fees: terms.fees,
            max_profit: terms.max_profit,
            raw_cost: terms.pricing.cost(),
            credit: terms.credit,
            credit_floor,
            credit_dust,
            multiplier: e.multiplier,
            epoch: e.epoch,
            contract: None,
            carry_booked: false,
            status: BookStatus::Accepted,
            draw_plan: e.draw_plan.clone(),
            dragon_continuation: e.dragon_continuation.clone(),
            baccarat_continuation: e.baccarat_continuation.clone(),
            boosted_continuation: e.boosted_continuation.clone(),
            blackjack_continuation: e.blackjack_continuation.clone(),
            blackjack_actions: Vec::new(),
        };
        let requested = self
            .boost
            .requested
            .checked_add(record.boost_base()?)
            .ok_or(DomainError::Overflow)?;
        self.accounts.insert(e.account, view);
        self.books.insert(e.book, record);
        self.inputs.apply(inputs);
        self.exposure = exposure;
        self.boost.requested = requested;
        Ok(())
    }

    pub(crate) fn add_stake(&mut self, e: &StakeAdded) -> Result<(), DomainError> {
        non_negative("stake_added", e.amount)?;
        let record = open_book(self, e.book, "stake_added")?;
        super::native_draw::immutable(e.book, record)?;
        let added = add(record.added_stake, e.amount)?;
        if added > record.max_contingent_stake {
            return Err(DomainError::ContingentStakeExceeded {
                book: e.book,
                limit: record.max_contingent_stake,
            });
        }
        let mut view = self.account(record.account);
        view.available = take("available balance", view.available, e.amount)?;
        view.locked = add(view.locked, e.amount)?;
        view.debited = add(view.debited, e.amount)?;
        let account = record.account;
        let mut record = record.clone();
        record.added_stake = added;
        self.accounts.insert(account, view);
        self.books.insert(e.book, record);
        Ok(())
    }

    pub(crate) fn advance(&mut self, e: &ContractAdvanced) -> Result<(), DomainError> {
        let record = open_book(self, e.book, "contract_advanced")?;
        super::native_draw::immutable(e.book, record)?;
        let detail = |detail| DomainError::ContractState {
            book: e.book,
            detail,
        };
        if record.table != GameId::Craps {
            return Err(detail("only a Craps contract advances"));
        }
        if e.state
            .point
            .is_some_and(|point| !CRAPS_POINTS.contains(&point))
        {
            return Err(detail("the point must be 4, 5, 6, 8, 9 or 10"));
        }
        let mut record = record.clone();
        record.contract = Some(e.state);
        self.books.insert(e.book, record);
        Ok(())
    }

    /// Returns the locked principal first; fees and a losing stake become house cash;
    /// `paid_now` beyond the principal comes from house cash; `queued` becomes queue debt.
    pub(crate) fn settle(&mut self, e: &Settled) -> Result<(), DomainError> {
        let record = open_book(self, e.book, "settled")?;
        super::native_draw::settle(e, record)?;
        check_settlement(e, record)?;
        self.check_entry(e.tranche, e.queued, e.paid_now > record.principal()?)?;
        let inputs = self.inputs.on_draw(e.book)?;
        let mut exposure = self.exposure.settled(e.book);
        if let Some(award) = e.earned_carry {
            if award.book != e.book {
                return Err(DomainError::Carry {
                    book: e.book,
                    detail: "award names another round",
                });
            }
            self.check_earned_carry(&award)?;
            exposure.pending_awards.insert(e.book, award.into());
        }
        let locked = record.locked()?;
        let house = add(self.custody.house_cash, locked)?;
        let house = take("house cash", house, e.paid_now)?;
        let mut tranche = self.tranches.get(&e.tranche).copied().unwrap_or_default();
        tranche.owed = add(tranche.owed, e.queued)?;
        let mut view = self.account(record.account);
        view.locked = take("locked principal", view.locked, locked)?;
        view.available = add(view.available, e.paid_now)?;
        view.returned = add(view.returned, e.paid_now)?;
        if e.queued.0 > 0 {
            let mut entry = view.queued.get(&e.tranche).copied().unwrap_or_default();
            entry.owed = add(entry.owed, e.queued)?;
            view.queued.insert(e.tranche, entry);
        }
        let account = record.account;
        let mut record = record.clone();
        record.status = BookStatus::Settled {
            gross: e.gross,
            queued: e.queued,
        };
        self.custody.house_cash = house;
        if e.queued.0 > 0 {
            self.tranches.insert(e.tranche, tranche);
        }
        self.accounts.insert(account, view);
        self.books.insert(e.book, record);
        self.inputs.apply(inputs);
        self.exposure = exposure;
        Ok(())
    }

    pub(crate) fn finalize(&mut self, e: &Finalized) -> Result<(), DomainError> {
        self.check_epoch("finalized", e.epoch)?;
        let record = self.book(e.book)?;
        let BookStatus::Settled { gross, .. } = record.status else {
            return Err(invalid(e.book, record, "finalized"));
        };
        if e.units != record.credit {
            return Err(DomainError::CreditMismatch {
                expected: record.credit,
                got: e.units,
            });
        }
        let raw_cost = SignedSubAtomic::floor_of(record.raw_cost.unwrap_or(Ratio::ZERO))?;
        let mut view = self.account(record.account);
        view.pending_credit = view
            .pending_credit
            .checked_sub(record.credit_floor)
            .ok_or(DomainError::Overflow)?;
        view.raw_cost = view
            .raw_cost
            .checked_add(raw_cost)
            .ok_or(DomainError::Overflow)?;
        let (boost, base) = self.finalized_boost(record)?;
        view.boost = view.boost.checked_add(boost).ok_or(DomainError::Overflow)?;
        let credit = record
            .credit_floor
            .checked_add(boost)
            .ok_or(DomainError::Overflow)?;
        let issuing = self.issue(&mut view, credit, base)?;
        let base = self
            .boost
            .base
            .checked_add(base)
            .ok_or(DomainError::Overflow)?;
        let account = record.account;
        let mut record = record.clone();
        record.status = BookStatus::Finalized {
            gross,
            units: e.units,
        };
        self.supply.issuing.insert(e.epoch, issuing);
        self.accounts.insert(account, view);
        self.books.insert(e.book, record);
        self.boost.base = base;
        Ok(())
    }

    /// A finalized book's boost (ECONOMY §3.10, D07): `⌊f_a·b⌋` issued now when the close of
    /// its acceptance epoch a has passed, else b joins the bucket's boost base.
    fn finalized_boost(&self, record: &BookRecord) -> Result<(SubAtomic, SubAtomic), DomainError> {
        let base = record.boost_base()?;
        if record.epoch == self.clock.open_epoch {
            return Ok((SubAtomic::ZERO, base));
        }
        let close = self
            .supply
            .closes
            .get(&record.epoch)
            .ok_or(DomainError::MissingClose(record.epoch))?;
        Ok((scale_by(close.pro_rata, base)?, SubAtomic::ZERO))
    }

    pub(crate) fn void(&mut self, e: &Voided) -> Result<(), DomainError> {
        self.check_epoch("voided", e.epoch)?;
        if e.units != Ratio::ZERO {
            return Err(DomainError::VoidUnits(e.units));
        }
        let record = open_book(self, e.book, "voided")?;
        super::native_draw::immutable(e.book, record)?;
        let expected = record.locked()?;
        if e.refund != expected {
            return Err(DomainError::RefundMismatch {
                expected,
                got: e.refund,
            });
        }
        let inputs = self.inputs.on_void(e.book, record.raw_cost)?;
        let last_hour = self.clock.last_hour.map(|closed| closed.hour);
        let exposure = self
            .exposure
            .voided(e.book, last_hour, self.clock.open_epoch)?;
        let mut view = self.account(record.account);
        view.locked = take("locked principal", view.locked, e.refund)?;
        view.available = add(view.available, e.refund)?;
        view.returned = add(view.returned, e.refund)?;
        view.pending_credit = view
            .pending_credit
            .checked_sub(record.credit_floor)
            .ok_or(DomainError::Overflow)?;
        let requested = if record.epoch == self.clock.open_epoch {
            self.boost
                .requested
                .checked_sub(record.boost_base()?)
                .ok_or(DomainError::Overflow)?
        } else {
            self.boost.requested
        };
        let account = record.account;
        let mut record = record.clone();
        record.status = BookStatus::Voided { refund: e.refund };
        self.accounts.insert(account, view);
        self.books.insert(e.book, record);
        self.inputs.apply(inputs);
        self.exposure = exposure;
        self.boost.requested = requested;
        Ok(())
    }
}
#[cfg(kani)]
mod fv_principal_first {
    use super::*;
    use crate::economy::{
        hash::Digest,
        units::{Epoch, Multiplier, Tranche},
    };

    fn record(stake: i64, added: i64, fees: i64, max_profit: i64) -> BookRecord {
        BookRecord {
            account: AccountId(7),
            table: GameId::AmericanRoulette,
            run: None,
            quote_id: unsafe { std::mem::zeroed::<Digest>() },
            stake: Cents(stake),
            added_stake: Cents(added),
            max_contingent_stake: Cents(100),
            fees: Cents(fees),
            max_profit: Cents(max_profit),
            raw_cost: Some(Ratio::ZERO),
            credit: Ratio::ZERO,
            credit_floor: SubAtomic::ZERO,
            credit_dust: Ratio::ZERO,
            multiplier: Multiplier::ONE,
            epoch: Epoch(0),
            contract: None,
            carry_booked: false,
            status: BookStatus::Accepted,
            draw_plan: None,
            dragon_continuation: None,
            baccarat_continuation: None,
            boosted_continuation: None,
            blackjack_continuation: None,
            blackjack_actions: vec![],
        }
    }

    fn event(gross: i64, paid: i64, queued: i64) -> Settled {
        Settled {
            book: BookId(1),
            gross: Cents(gross),
            paid_now: Cents(paid),
            queued: Cents(queued),
            tranche: Tranche(0),
            earned_carry: None,
        }
    }

    #[kani::proof]
    fn accepted_settlement_pays_principal_first() {
        assert!(
            check_settlement(&event(230, 130, 100), &record(100, 20, 10, 100)).is_ok(),
            "principal-first positive-queue witness accepted"
        );
        let stake: u8 = kani::any();
        let added: u8 = kani::any();
        let fees: u8 = kani::any();
        let maximum: u8 = kani::any();
        let gross: u16 = kani::any();
        let paid: u16 = kani::any();
        let queued: u16 = kani::any();
        kani::assume(stake > 0 && stake <= 100 && added <= 100 && fees <= 100 && maximum <= 100);
        kani::assume(gross <= 400 && paid <= 400 && queued <= 400);
        let record = record(
            i64::from(stake),
            i64::from(added),
            i64::from(fees),
            i64::from(maximum),
        );
        let event = event(i64::from(gross), i64::from(paid), i64::from(queued));
        if check_settlement(&event, &record).is_ok() {
            let principal = u32::from(stake) + u32::from(added);
            assert!(
                u32::from(paid) >= u32::from(gross).min(principal),
                "accepted settlement pays available principal before queueing profit"
            );
        }
    }
}

#[cfg(kani)]
include!("../../../verification/edge/settlement_ceiling_conservation.rs");

#[cfg(test)]
include!("../../../verification/edge/settlement_ceiling_tests.rs");

#[cfg(kani)]
mod fv_queue_entry_order {
    use super::*;
    use crate::economy::{hash::Digest, journal::{custody::TrancheRecord, ledger::Genesis}, quote::policy::{Policy, Profile}, units::Tranche};

    fn state(owed: i64, paid: i64, claimed: i64) -> LedgerState {
        let policy = Policy::edge1(Profile::Mainnet);
        let digest: Digest = unsafe { std::mem::zeroed() };
        let mut s = LedgerState::new(Genesis { profile: Profile::Mainnet, kappa: policy.kappa,
            policy_hash: digest, atomic_per_chip: policy.atomic_per_chip, register: policy.register().amounts });
        s.tranches.insert(Tranche(0), TrancheRecord { owed: Cents(owed), paid: Cents(paid), claimed: Cents(claimed) });
        s
    }

    #[kani::proof]
    fn settlement_queue_entry_order_partition() {
        let witness = state(80,20,10);
        assert!(witness.check_entry(Tranche(0), Cents(30), false).is_ok(),
                "valid existing-debt queued-entry witness accepted");
        let owed: u8 = kani::any(); let paid: u8 = kani::any(); let claimed: u8 = kani::any();
        let queued: u8 = kani::any(); let hour: u8 = kani::any(); let profit_now: bool = kani::any();
        kani::assume(owed >= 1 && owed <= 100 && paid <= owed && claimed <= paid);
        kani::assume(queued >= 1 && queued <= 100 && hour <= 2);
        let s = state(i64::from(owed),i64::from(paid),i64::from(claimed));
        if s.check_entry(Tranche(u64::from(hour)), Cents(i64::from(queued)), profit_now).is_ok() {
            assert!(!profit_now, "existing open tranche forbids immediate profit");
            assert!(hour == 0, "positive queue enters current hour only");
        }
    }
}
