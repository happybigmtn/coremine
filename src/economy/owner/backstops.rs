//! The backstops, coupons and donations (ECONOMY §3.6, §3.8, §11 hour end step 4 and close
//! steps 1 and 4; D17, D18, D19, D50, D90).
//!
//! While a queue survives an hour end's harvest and costs, the queue fund lends, then the
//! treasury lends its spare above the runway, then the operator (the local note provider)
//! deposits a new recap note, each harvested into the head at once. At a daily close the
//! operator's standby lends what is still queued, up to its room. Every loan is a capital
//! event; its repayment is close step 3's ([`Economy::close_epoch`]). The close then issues
//! each note's coupon, and [`Economy::donate`] adds outside capital that repays the queue
//! before it raises the floor.
use crate::economy::{
    journal::events::{CapitalEvent, CapitalKind, EconomicEvent, FundingSource},
    owner::{Economy, EconomyError, OPERATOR},
    units::Cents,
};

/// One backstop layer: the capital event that lends and the source its harvest names.
#[derive(Clone, Copy, Debug)]
enum Layer {
    Fund,
    Treasury,
    Note,
}

impl Economy {
    /// Hour end step 4: while queued, the fund, the treasury spare and a new note lend in
    /// that order, each harvested before the next is sized.
    pub(super) fn lend_backstops(&mut self) -> Result<(), EconomyError> {
        for layer in [Layer::Fund, Layer::Treasury, Layer::Note] {
            let state = self.state();
            let queue = state.queue_debt()?;
            if queue.0 <= 0 {
                return Ok(());
            }
            if matches!(layer, Layer::Note) && state.note_facility_left()?.0 == 0 {
                continue;
            }
            let (kind, room, source) = match layer {
                Layer::Fund => (
                    CapitalKind::FundLend,
                    state.custody.queue_fund,
                    FundingSource::Fund,
                ),
                Layer::Treasury => (
                    CapitalKind::TreasuryAdvance,
                    state.treasury_spare()?,
                    FundingSource::Treasury,
                ),
                Layer::Note => (
                    CapitalKind::NoteDeposit {
                        note: state.next_note()?,
                    },
                    state.note_facility_left()?,
                    FundingSource::Note,
                ),
            };
            self.lend(kind, queue.min(room), source)?;
        }
        Ok(())
    }

    /// Close step 1: the standby lends min(queue, room) while queued (§3.6; locally inside
    /// the close, D50).
    pub(super) fn standby_lends(&mut self) -> Result<(), EconomyError> {
        let state = self.state();
        let amount = state.queue_debt()?.min(state.standby_room()?);
        self.lend(CapitalKind::StandbyLend, amount, FundingSource::Standby)
    }

    /// Close step 4: every note's accrued coupon, issued into the open epoch's bucket.
    pub(super) fn issue_coupons(&mut self) -> Result<(), EconomyError> {
        for coupon in self.state().coupons_due()? {
            self.emit(EconomicEvent::CouponIssued(coupon))?;
        }
        Ok(())
    }

    fn lend(
        &mut self,
        kind: CapitalKind,
        amount: Cents,
        source: FundingSource,
    ) -> Result<(), EconomyError> {
        if amount.0 <= 0 {
            return Ok(());
        }
        self.emit(EconomicEvent::CapitalEvent(CapitalEvent {
            kind,
            amount,
            counterparty: OPERATOR,
        }))?;
        self.harvest_as(source)
    }

    /// Donates `amount` of outside capital to the house (§3.8, D19): it is harvested, so it
    /// repays the queue first; then it raises equity toward the floor A + R, and only its
    /// excess above the floor joins R. It never repays an advance and it updates the funded
    /// floor.
    ///
    /// # Errors
    ///
    /// A non-positive amount (nothing is journaled), the clock behind a closed boundary, or a
    /// refused event.
    pub fn donate(&mut self, amount: Cents) -> Result<(), EconomyError> {
        self.catch_up()?;
        if amount.0 <= 0 {
            return Err(EconomyError::NonPositiveAmount("donation"));
        }
        self.emit(EconomicEvent::CapitalEvent(CapitalEvent {
            kind: CapitalKind::Donation,
            amount,
            counterparty: OPERATOR,
        }))?;
        self.harvest_as(FundingSource::Donation)
    }
}
