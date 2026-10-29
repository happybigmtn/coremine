//! The recap-note facility and its coupons (ECONOMY §3.6, §3.8; D17, D18, D90).
//!
//! Each deposit is its own note. The projection keeps, per note, its lender, deposit hour,
//! original principal, the principal it held at each hour end of the open epoch and the
//! coupon issued so far. At each hour end every outstanding note adds its principal to the
//! epoch's hour sum (after that hour's deposits, so a note counts from its deposit hour); a
//! close accrues `(0.05/365)·(hour sum)/24` EDGE per note, exactly, until the note's coupons
//! reach 0.10 × its original principal. A `coupon_issued` above that cap is refused.
use crate::economy::{
    journal::{
        events::{CapitalEvent, CapitalKind, CouponIssued},
        ledger::{add, DomainError, LedgerState},
    },
    ratio::Ratio,
    register::EDGE1_REGISTER,
    units::{AccountId, Cents, NoteId, SubAtomic, Tranche},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// EDGE-1's lifetime recap-note facility: 100,000 CHIP, never reopened once drawn (§3.6).
pub const NOTE_FACILITY: Cents = Cents(EDGE1_REGISTER.note_facility);
/// The coupon rate per cent of principal per hour end: (0.05/365)/24 = 1/175,200 atomic
/// EDGE units (§3.8).
const HOURLY_RATE_DENOMINATOR: i128 = 175_200;
/// The coupon cap: 0.10 EDGE per CHIP of original principal, i.e. 1/10 atomic unit per cent.
const CAP_DENOMINATOR: i128 = 10;

/// One recap note's terms and accrual.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteTerms {
    /// Who deposited it and receives its coupon.
    pub lender: AccountId,
    /// The hour whose end deposited it.
    pub hour: Tranche,
    /// The principal deposited; the coupon cap is a tenth of it.
    pub original: Cents,
    /// Σ of its principal outstanding over the open epoch's hour ends.
    pub principal_hours: Cents,
    /// Coupon issued so far, in atomic EDGE units (exact).
    pub coupon: Ratio,
}

impl NoteTerms {
    /// 0.10 EDGE per CHIP of original principal, in atomic units.
    ///
    /// # Errors
    ///
    /// Never in practice; the ratio constructor is fallible.
    pub fn cap(&self) -> Result<Ratio, DomainError> {
        Ok(Ratio::new(i128::from(self.original.0), CAP_DENOMINATOR)?)
    }

    /// The coupon this epoch's hour ends have accrued, capped at what the cap leaves.
    ///
    /// # Errors
    ///
    /// Overflow in the exact arithmetic.
    pub fn due(&self) -> Result<Ratio, DomainError> {
        let accrued = Ratio::new(i128::from(self.principal_hours.0), HOURLY_RATE_DENOMINATOR)?;
        let left = self.cap()?.checked_sub(self.coupon)?;
        Ok(accrued.min(left).max(Ratio::ZERO))
    }
}

/// Every note ever deposited, and the facility drawn so far.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recap {
    /// Everything ever deposited: the facility never reopens (§3.6).
    pub deposited: Cents,
    pub notes: BTreeMap<NoteId, NoteTerms>,
}

impl LedgerState {
    /// Principal leaves custody only for the provider who owns the note's claim.
    pub(crate) fn check_note_recipient(&self, event: &CapitalEvent) -> Result<(), DomainError> {
        if let CapitalKind::NoteRepay { note } = event.kind {
            let terms = self.recap.notes.get(&note).ok_or(DomainError::Note {
                note,
                detail: "unknown note",
            })?;
            if event.counterparty != terms.lender {
                return Err(DomainError::Note {
                    note,
                    detail: "principal is repaid to the note provider",
                });
            }
        }
        Ok(())
    }

    /// What the note facility can still deposit: 100,000 CHIP less everything ever deposited.
    ///
    /// # Errors
    ///
    /// Overflow in the declared-unit facility or remaining room.
    pub fn note_facility_left(&self) -> Result<Cents, DomainError> {
        self.note_facility()?
            .checked_sub(self.recap.deposited)
            .map(|room| room.max(Cents::ZERO))
            .ok_or(DomainError::Overflow)
    }

    /// The lifetime note facility, the register's (ECONOMY §3.8).
    ///
    /// # Errors
    ///
    /// Overflow in the declared-unit amount.
    pub fn note_facility(&self) -> Result<Cents, DomainError> {
        self.register_amount(self.register().note_facility)
    }

    /// The id the next deposit takes: one past the highest note, so ids follow deposit order.
    ///
    /// # Errors
    ///
    /// The highest note id has exhausted its integer range.
    pub fn next_note(&self) -> Result<NoteId, DomainError> {
        let last = self.notes.keys().next_back().map_or(0, |last| last.0);
        Ok(NoteId(last.checked_add(1).ok_or(DomainError::Overflow)?))
    }

    /// The coupons close step 4 issues: per note with positive sub-atomic credit, in note
    /// order. D90 floors each credit separately; a subquantum cap remainder issues nothing.
    ///
    /// # Errors
    ///
    /// Overflow in the exact arithmetic.
    pub fn coupons_due(&self) -> Result<Vec<CouponIssued>, DomainError> {
        let mut due = Vec::new();
        for (note, terms) in &self.recap.notes {
            let units = terms.due()?;
            if SubAtomic::floor_of(units)?.0 != SubAtomic::ZERO {
                due.push(CouponIssued {
                    note: *note,
                    lender: terms.lender,
                    units,
                });
            }
        }
        Ok(due)
    }

    /// The facility after a note deposit: its terms recorded beside the principal in
    /// [`LedgerState::notes`].
    pub(crate) fn with_deposit(
        &self,
        note: NoteId,
        lender: AccountId,
        amount: Cents,
    ) -> Result<Recap, DomainError> {
        let mut recap = self.recap.clone();
        recap.deposited = add(recap.deposited, amount)?;
        if recap.deposited > self.note_facility()? {
            return Err(DomainError::Note {
                note,
                detail: "the lifetime note facility is 100,000 CHIP",
            });
        }
        recap.notes.insert(
            note,
            NoteTerms {
                lender,
                hour: self.current_hour(),
                original: amount,
                principal_hours: Cents::ZERO,
                coupon: Ratio::ZERO,
            },
        );
        Ok(recap)
    }

    /// Every covered hour end samples the current principal, including empty skipped
    /// hours. Deposits since the last close belong to its next hour.
    pub(crate) fn sampled_notes(&self, hour: Tranche) -> Result<Recap, DomainError> {
        let hours = match self.clock.last_hour {
            Some(last) => hour.0.checked_sub(last.hour.0),
            None => hour.0.checked_add(1),
        }
        .ok_or(DomainError::Overflow)?;
        let mut recap = self.recap.clone();
        for (note, terms) in &mut recap.notes {
            let principal = self.notes.get(note).copied().unwrap_or_default();
            let sampled = i128::from(principal.0)
                .checked_mul(i128::from(hours))
                .ok_or(DomainError::Overflow)?;
            let sampled = Cents(i64::try_from(sampled).map_err(|_| DomainError::Overflow)?);
            terms.principal_hours = add(terms.principal_hours, sampled)?;
        }
        Ok(recap)
    }

    /// Close: the epoch's hour sums have been accrued.
    pub(crate) fn reset_note_hours(&mut self) {
        for terms in self.recap.notes.values_mut() {
            terms.principal_hours = Cents::ZERO;
        }
    }

    /// The facility after a coupon: the note's issued total, which never passes the cap
    /// (§12 invariant 9).
    pub(crate) fn with_coupon(&self, e: &CouponIssued) -> Result<Recap, DomainError> {
        let mut recap = self.recap.clone();
        let terms = recap.notes.get_mut(&e.note).ok_or(DomainError::Note {
            note: e.note,
            detail: "unknown note",
        })?;
        if terms.lender != e.lender {
            return Err(DomainError::Note {
                note: e.note,
                detail: "the coupon belongs to the note provider",
            });
        }
        let coupon = terms.coupon.checked_add(e.units)?;
        if coupon > terms.cap()? {
            return Err(DomainError::Note {
                note: e.note,
                detail: "coupons never pass 0.10 EDGE per CHIP of original principal",
            });
        }
        if !e.units.is_positive() || e.units != terms.due()? {
            return Err(DomainError::Note {
                note: e.note,
                detail: "the coupon must equal the unissued sampled accrual",
            });
        }
        terms.coupon = coupon;
        terms.principal_hours = Cents::ZERO;
        Ok(recap)
    }
}
