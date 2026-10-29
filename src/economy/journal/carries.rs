//! Lightning Blackjack carry contracts (ECONOMY §14 "Lightning Blackjack fix"; ticket 34):
//! booked at the fee round, redeemed by the account's next Main (see `exposure.rs`), or
//! forfeited at the close of their last epoch, which releases the payable exactly once.
use crate::economy::{
    clock::Timeline,
    journal::{
        events::{CarryBooked, CarryForfeited, EconomicEvent},
        exposure::OpenCarry,
        ledger::{BookStatus, DomainError, LedgerState},
    },
    quote::{
        carry::{CarryModel, CARRY_LIFE_EPOCHS},
        types::{GameId, QuoteTerms},
    },
    units::{AccountId, BookId, Cents, Epoch},
};

fn fault(book: BookId, detail: &'static str) -> DomainError {
    DomainError::Carry { book, detail }
}

impl LedgerState {
    /// A live, account-owned paid carry reserves redemption with a positive Main up to L.
    /// Governance admission closure cannot cancel that right; all other checks still apply.
    #[must_use]
    pub fn redeems_reserved_carry(&self, account: AccountId, terms: &QuoteTerms) -> bool {
        terms.redeemed_carry().is_some_and(|carry| {
            carry.is_held()
                && self.exposure.carries.get(&account).is_some_and(|open| {
                    open.carry == carry && self.clock.open_epoch <= open.forfeit_at
                })
                && terms.stake > Cents::ZERO
                && terms.stake <= carry.limit
        })
    }

    /// The last epoch of a carry booked now: the close of `open + 6` is the 7th close after
    /// its fee round.
    ///
    /// # Errors
    ///
    /// Overflow of the epoch counter.
    pub fn carry_forfeit_epoch(&self) -> Result<Epoch, DomainError> {
        self.clock
            .open_epoch
            .0
            .checked_add(CARRY_LIFE_EPOCHS - 1)
            .map(Epoch)
            .ok_or(DomainError::Overflow)
    }

    /// The fee round's record, which must be a finalized Lightning Blackjack round of the
    /// account that has not booked a carry yet, with no later Lightning Blackjack Main.
    fn check_fee_round(&self, e: &CarryBooked) -> Result<(), DomainError> {
        let record = self.book(e.book)?;
        let finalized = matches!(record.status, BookStatus::Finalized { .. });
        if record.table != GameId::LightningBlackjack || !finalized {
            return Err(fault(
                e.book,
                "only a finalized Lightning Blackjack round books one",
            ));
        }
        if record.account != e.account || record.carry_booked {
            return Err(fault(e.book, "the round's account books its carry once"));
        }
        let later = self
            .books
            .range((
                std::ops::Bound::Excluded(e.book),
                std::ops::Bound::Unbounded,
            ))
            .any(|(_, other)| {
                other.account == e.account && other.table == GameId::LightningBlackjack
            });
        if later {
            return Err(fault(e.book, "a later Main has been played"));
        }
        if e.carry.limit != record.fees {
            return Err(fault(
                e.book,
                "the limit is the fee of the round that earned it",
            ));
        }
        Ok(())
    }

    /// Validate a newly earned right while its fee round is still accepted. The journal
    /// retains this exact payload with settlement, so a restart cannot choose a new life.
    pub(crate) fn check_earned_carry(&self, e: &CarryBooked) -> Result<(), DomainError> {
        let record = self.book(e.book)?;
        if record.table != GameId::LightningBlackjack || record.account != e.account {
            return Err(fault(
                e.book,
                "an award belongs to its Lightning Blackjack account",
            ));
        }
        if record.carry_booked || e.carry.limit != record.fees {
            return Err(fault(e.book, "the round awards its own fee limit once"));
        }
        self.check_carry_value(e)
    }

    fn check_carry_value(&self, e: &CarryBooked) -> Result<(), DomainError> {
        let exposure_ok = e
            .carry
            .limit
            .0
            .checked_mul(2 * i64::from(e.carry.multiplier.0))
            .is_some_and(|exposure| exposure == e.exposure.0);
        if !e.carry.is_held() || !exposure_ok {
            return Err(fault(e.book, "the exposure is 2·m·L of a held carry"));
        }
        if e.payable.0 < 0 || e.payable > e.exposure {
            return Err(fault(e.book, "the payable lies in 0..=2·m·L"));
        }
        let model = CarryModel::embedded().ok_or(fault(e.book, "carry model is unavailable"))?;
        if !model.offers(e.carry.multiplier) || model.payable(e.carry).ok() != Some(e.payable) {
            return Err(fault(
                e.book,
                "the payable must equal the carry model's h(m)·L",
            ));
        }
        if e.forfeit_at != self.carry_forfeit_epoch()? {
            return Err(fault(
                e.book,
                "the life ends at the 7th close after the fee round",
            ));
        }
        Ok(())
    }

    pub(crate) fn book_carry(&mut self, e: &CarryBooked) -> Result<(), DomainError> {
        self.check_fee_round(e)?;
        self.check_carry_value(e)?;
        let exposure = self.exposure.booked(OpenCarry::from(*e))?;
        let mut record = self.book(e.book)?.clone();
        record.carry_booked = true;
        self.books.insert(e.book, record);
        self.exposure = exposure;
        Ok(())
    }

    /// An interrupted drawn award must complete before admission, cash movement or time
    /// advancement. In particular a close cannot omit it from X or extend its deadline.
    pub(crate) fn check_pending_award(&self, event: &EconomicEvent) -> Result<(), DomainError> {
        let Some(pending) = self.exposure.pending_awards.values().next() else {
            return Ok(());
        };
        let allowed = match event {
            EconomicEvent::Finalized(e) => e.book == pending.book,
            EconomicEvent::CarryBooked(e) => OpenCarry::from(*e) == *pending,
            EconomicEvent::Deposited(_)
            | EconomicEvent::Withdrawn(_)
            | EconomicEvent::Accepted(_)
            | EconomicEvent::Refused(_)
            | EconomicEvent::CrapsStarted(_)
            | EconomicEvent::CrapsFinished(_)
            | EconomicEvent::BlackjackDecision(_)
            | EconomicEvent::StakeAdded(_)
            | EconomicEvent::ContractAdvanced(_)
            | EconomicEvent::Settled(_)
            | EconomicEvent::Voided(_)
            | EconomicEvent::CarryForfeited(_)
            | EconomicEvent::QueuePaid(_)
            | EconomicEvent::CapitalEvent(_)
            | EconomicEvent::CouponIssued(_)
            | EconomicEvent::HourClosed(_)
            | EconomicEvent::EpochClosed(_)
            | EconomicEvent::CostPaid(_)
            | EconomicEvent::Claimed(_)
            | EconomicEvent::Swept(_)
            | EconomicEvent::SolDonated(_)
            | EconomicEvent::PolicyActivated(_)
            | EconomicEvent::PolicyPublished(_)
            | EconomicEvent::FaultReported(_)
            | EconomicEvent::WindDownAnnounced(_)
            | EconomicEvent::WindDownStarted(_)
            | EconomicEvent::WindDownPaid(_)
            | EconomicEvent::WindDownCompleted(_)
            | EconomicEvent::AdmissionHalted(_)
            | EconomicEvent::AdmissionResumed(_) => false,
        };
        if allowed {
            Ok(())
        } else {
            Err(fault(
                pending.book,
                "the durable earned award must finish before another event",
            ))
        }
    }

    /// Whether the open epoch's last hour has ended: the daily close is under way.
    fn closing(&self) -> bool {
        self.clock.last_hour.is_some_and(|closed| {
            Timeline::ends_epoch(closed.hour)
                && Timeline::epoch_of_hour(closed.hour) == Some(self.clock.open_epoch)
        })
    }

    pub(crate) fn forfeit_carry(&mut self, e: &CarryForfeited) -> Result<(), DomainError> {
        let (exposure, open) = self.exposure.forfeited(e.account, e.book)?;
        if open.forfeit_at != self.clock.open_epoch || !self.closing() {
            return Err(fault(
                e.book,
                "a carry is forfeited at the close of its last epoch",
            ));
        }
        if open.payable != e.payable {
            return Err(fault(e.book, "the released payable is the carry's own"));
        }
        self.exposure = exposure;
        Ok(())
    }
}
