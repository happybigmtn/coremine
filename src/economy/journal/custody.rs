//! The house-side custody buckets of ECONOMY §2 and every event that moves cash between
//! them, the accounts and the outside world. The operator account and the outside world
//! are external; conservation (invariant 1) reads
//! `external_in − external_out = available + locked + house cash + treasury + queue fund +
//! unclaimed credits + holder carry + holder dust`, where the last three are the holder pool.
use crate::economy::{
    journal::{
        events::{
            Admission, CapitalEvent, CapitalKind, ClaimSource, Claimed, CostPaid, CouponIssued,
            Currency, EpochClosed, HourClosed, Payer, Transfer,
        },
        ledger::{add, non_negative, take, DomainError, LedgerState},
        model::ModelState,
    },
    ratio::Ratio,
    units::{Cents, Epoch, Lamports, NoteId, SubAtomic, SubCents},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Outstanding interest-free advances per lender class (ECONOMY §3.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advances {
    pub fund: Cents,
    pub treasury: Cents,
    pub standby: Cents,
    pub operator_queue: Cents,
}

/// House-side buckets. Queue debt is a claim on house cash, not custody, and is derived
/// from the tranches ([`LedgerState::queue_debt`]); advances and note principal are claims
/// too, recorded beside the cash they brought in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Custody {
    /// CHIPS that entered custody from outside (deposits, genesis and capital events).
    pub external_in: Cents,
    /// CHIPS that left custody (withdrawals, repayments, sweeps, costs paid out).
    pub external_out: Cents,
    /// The bankroll.
    pub house_cash: Cents,
    /// Retained capital R: the permanent part of house cash, inside the floor A + R.
    pub retained: Cents,
    pub queue_fund: Cents,
    /// Treasury CHIPS (runway and spare).
    pub treasury: Cents,
    pub advances: Advances,
    /// The holder pool: every holder part a close paid in, less the distribution claims.
    /// It holds the accounts' claimable credits, the holder carry and the holder dust
    /// ([`LedgerState::holder_pool`]).
    pub distribution_credits: Cents,
    /// The index remainder carried to the next close's holder pay, in 10⁻¹⁸ cents; part of
    /// the holder pool.
    pub holder_carry: SubCents,
}

/// One queue tranche: `T_w` owed, `P_w` paid, and the part of `P_w` already pulled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrancheRecord {
    pub owed: Cents,
    pub paid: Cents,
    pub claimed: Cents,
}

impl TrancheRecord {
    /// `T_w − P_w`.
    ///
    /// # Errors
    ///
    /// Overflow if more was paid than owed (impossible after validation).
    pub fn unpaid(self) -> Result<Cents, DomainError> {
        self.owed
            .checked_sub(self.paid)
            .ok_or(DomainError::Overflow)
    }

    /// Paid but not yet pulled: `P_w − claimed`.
    ///
    /// # Errors
    ///
    /// Overflow if more was pulled than paid (impossible after validation).
    pub fn unpulled(self) -> Result<Cents, DomainError> {
        self.paid
            .checked_sub(self.claimed)
            .ok_or(DomainError::Overflow)
    }
}

/// Where a capital event takes cash from or puts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pot {
    External,
    HouseCash,
    QueueFund,
    Treasury,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lender {
    Fund,
    Treasury,
    Standby,
    OperatorQueue,
}

fn route(kind: CapitalKind) -> (Pot, Pot) {
    match kind {
        CapitalKind::GenesisFloor
        | CapitalKind::Donation
        | CapitalKind::NoteDeposit { .. }
        | CapitalKind::StandbyLend
        | CapitalKind::OperatorQueueAdvance => (Pot::External, Pot::HouseCash),
        CapitalKind::FundPrefund => (Pot::External, Pot::QueueFund),
        CapitalKind::FundRefill => (Pot::Treasury, Pot::QueueFund),
        CapitalKind::FundLend => (Pot::QueueFund, Pot::HouseCash),
        CapitalKind::FundRepay => (Pot::HouseCash, Pot::QueueFund),
        CapitalKind::TreasuryPrefund => (Pot::External, Pot::Treasury),
        CapitalKind::TreasuryAdvance => (Pot::Treasury, Pot::HouseCash),
        CapitalKind::TreasuryRepay => (Pot::HouseCash, Pot::Treasury),
        CapitalKind::NoteRepay { .. }
        | CapitalKind::StandbyRepay
        | CapitalKind::OperatorQueueRepay => (Pot::HouseCash, Pot::External),
        CapitalKind::OperatorCostSubsidy => (Pot::External, Pot::External),
    }
}

/// The advance a capital event opens (`true`) or repays (`false`).
fn advance(kind: CapitalKind) -> Option<(Lender, bool)> {
    match kind {
        CapitalKind::FundLend => Some((Lender::Fund, true)),
        CapitalKind::FundRepay => Some((Lender::Fund, false)),
        CapitalKind::TreasuryAdvance => Some((Lender::Treasury, true)),
        CapitalKind::TreasuryRepay => Some((Lender::Treasury, false)),
        CapitalKind::StandbyLend => Some((Lender::Standby, true)),
        CapitalKind::StandbyRepay => Some((Lender::Standby, false)),
        CapitalKind::OperatorQueueAdvance => Some((Lender::OperatorQueue, true)),
        CapitalKind::OperatorQueueRepay => Some((Lender::OperatorQueue, false)),
        CapitalKind::GenesisFloor
        | CapitalKind::Donation
        | CapitalKind::FundPrefund
        | CapitalKind::FundRefill
        | CapitalKind::TreasuryPrefund
        | CapitalKind::NoteDeposit { .. }
        | CapitalKind::NoteRepay { .. }
        | CapitalKind::OperatorCostSubsidy => None,
    }
}

impl Advances {
    /// Records the principal an advance adds or repays alongside its cash transfer.
    fn apply_capital(&mut self, kind: CapitalKind, amount: Cents) -> Result<(), DomainError> {
        if let Some((lender, lend)) = advance(kind) {
            let (what, outstanding) = self.slot(lender);
            *outstanding = if lend {
                add(*outstanding, amount)?
            } else {
                take(what, *outstanding, amount)?
            };
        }
        Ok(())
    }

    fn slot(&mut self, lender: Lender) -> (&'static str, &mut Cents) {
        match lender {
            Lender::Fund => ("queue-fund advance", &mut self.fund),
            Lender::Treasury => ("treasury advance", &mut self.treasury),
            Lender::Standby => ("standby advance", &mut self.standby),
            Lender::OperatorQueue => ("operator queue advance", &mut self.operator_queue),
        }
    }
}

impl Custody {
    fn pot(&mut self, pot: Pot) -> Option<(&'static str, &mut Cents)> {
        match pot {
            Pot::External => None,
            Pot::HouseCash => Some(("house cash", &mut self.house_cash)),
            Pot::QueueFund => Some(("queue fund", &mut self.queue_fund)),
            Pot::Treasury => Some(("treasury", &mut self.treasury)),
        }
    }

    /// Moves `amount` between pots on this (scratch) copy.
    fn transfer(&mut self, from: Pot, to: Pot, amount: Cents) -> Result<(), DomainError> {
        if from == Pot::External && to == Pot::External {
            return Ok(());
        }
        match self.pot(from) {
            Some((what, held)) => *held = take(what, *held, amount)?,
            None => self.external_in = add(self.external_in, amount)?,
        }
        match self.pot(to) {
            Some((_, held)) => *held = add(*held, amount)?,
            None => self.external_out = add(self.external_out, amount)?,
        }
        Ok(())
    }
}

/// The new principal of a note after a deposit or a repayment.
fn note_principal(
    notes: &BTreeMap<NoteId, Cents>,
    kind: CapitalKind,
    amount: Cents,
) -> Result<Option<(NoteId, Cents)>, DomainError> {
    match kind {
        CapitalKind::NoteDeposit { note } if notes.contains_key(&note) => Err(DomainError::Note {
            note,
            detail: "each deposit is a new note",
        }),
        CapitalKind::NoteDeposit { note } => Ok(Some((note, amount))),
        CapitalKind::NoteRepay { note } => {
            let held = notes.get(&note).copied().ok_or(DomainError::Note {
                note,
                detail: "unknown note",
            })?;
            Ok(Some((note, take("note principal", held, amount)?)))
        }
        CapitalKind::GenesisFloor
        | CapitalKind::Donation
        | CapitalKind::FundPrefund
        | CapitalKind::FundRefill
        | CapitalKind::FundLend
        | CapitalKind::FundRepay
        | CapitalKind::TreasuryPrefund
        | CapitalKind::TreasuryAdvance
        | CapitalKind::TreasuryRepay
        | CapitalKind::StandbyLend
        | CapitalKind::StandbyRepay
        | CapitalKind::OperatorQueueAdvance
        | CapitalKind::OperatorQueueRepay
        | CapitalKind::OperatorCostSubsidy => Ok(None),
    }
}

/// The part of a donation that joins R (§3.8, D19, D90): after the harvest the donation has
/// repaid the queue and raised equity toward the floor; only its excess above the floor,
/// `min(donation, max(0, E − (A + R)))`, is new permanent capital. Equity E is house cash
/// less queue debt, which the harvest does not change, so it is read straight after the
/// donation arrives.
fn donated_excess(
    model: &ModelState,
    custody: &Custody,
    donation: Cents,
    equity: Cents,
) -> Result<Cents, DomainError> {
    let floor = add(model.achieved, custody.retained)?;
    let above = equity.checked_sub(floor).ok_or(DomainError::Overflow)?;
    Ok(donation.min(above.max(Cents::ZERO)))
}

/// D81: every field of an hour end must be the one the ledger derives.
fn check_derived_hour(got: &HourClosed, expected: &HourClosed) -> Result<(), DomainError> {
    let fields = [
        (
            "band",
            format!("{:?}", expected.band),
            format!("{:?}", got.band),
        ),
        (
            "buffer",
            expected.buffer.to_string(),
            got.buffer.to_string(),
        ),
        (
            "mu_hat",
            expected.mu_hat.0.to_string(),
            got.mu_hat.0.to_string(),
        ),
        (
            "mu_slow",
            expected.mu_slow.0.to_string(),
            got.mu_slow.0.to_string(),
        ),
        (
            "v_hat",
            expected.v_hat.0.to_string(),
            got.v_hat.0.to_string(),
        ),
    ];
    for (field, expected, got) in fields {
        if expected != got {
            return Err(DomainError::DerivedMismatch {
                event: "hour_closed",
                field,
                expected,
                got,
            });
        }
    }
    Ok(())
}

/// D81: every field of a daily close must be the one the ledger derives, so a tampered close
/// can never be replayed into a balance.
fn check_derived_close(got: &EpochClosed, expected: &EpochClosed) -> Result<(), DomainError> {
    let (e, g) = (expected, got);
    let fields = [
        ("epoch", format!("{:?}", e.epoch), format!("{:?}", g.epoch)),
        (
            "buffer_target",
            format!("{:?}", e.buffer_target),
            format!("{:?}", g.buffer_target),
        ),
        (
            "buffer_achieved",
            format!("{:?}", e.buffer_achieved),
            format!("{:?}", g.buffer_achieved),
        ),
        ("floor", format!("{:?}", e.floor), format!("{:?}", g.floor)),
        (
            "distributable",
            format!("{:?}", e.distributable),
            format!("{:?}", g.distributable),
        ),
        (
            "treasury_part",
            format!("{:?}", e.treasury_part),
            format!("{:?}", g.treasury_part),
        ),
        (
            "holder_part",
            format!("{:?}", e.holder_part),
            format!("{:?}", g.holder_part),
        ),
        (
            "retained",
            format!("{:?}", e.retained),
            format!("{:?}", g.retained),
        ),
        ("index", format!("{:?}", e.index), format!("{:?}", g.index)),
        ("carry", format!("{:?}", e.carry), format!("{:?}", g.carry)),
        (
            "underwater",
            format!("{:?}", e.underwater),
            format!("{:?}", g.underwater),
        ),
        (
            "next_multiplier",
            format!("{:?}", e.next_multiplier),
            format!("{:?}", g.next_multiplier),
        ),
        (
            "unit_value",
            format!("{:?}", e.unit_value),
            format!("{:?}", g.unit_value),
        ),
        (
            "budget_room",
            format!("{:?}", e.budget_room),
            format!("{:?}", g.budget_room),
        ),
        (
            "pro_rata",
            format!("{:?}", e.pro_rata),
            format!("{:?}", g.pro_rata),
        ),
    ];
    for (field, expected, got) in fields {
        if expected != got {
            return Err(DomainError::DerivedMismatch {
                event: "epoch_closed",
                field,
                expected,
                got,
            });
        }
    }
    Ok(())
}

impl LedgerState {
    pub(crate) fn deposit(&mut self, e: &Transfer) -> Result<(), DomainError> {
        non_negative("deposited", e.amount)?;
        let external_in = add(self.custody.external_in, e.amount)?;
        let mut view = self.account(e.account);
        view.available = add(view.available, e.amount)?;
        self.custody.external_in = external_in;
        self.accounts.insert(e.account, view);
        Ok(())
    }

    pub(crate) fn withdraw(&mut self, e: &Transfer) -> Result<(), DomainError> {
        non_negative("withdrawn", e.amount)?;
        let external_out = add(self.custody.external_out, e.amount)?;
        let mut view = self.account(e.account);
        view.available = take("available balance", view.available, e.amount)?;
        self.custody.external_out = external_out;
        self.accounts.insert(e.account, view);
        Ok(())
    }

    pub(crate) fn capital(&mut self, e: &CapitalEvent) -> Result<(), DomainError> {
        non_negative("capital_event", e.amount)?;
        self.check_winddown_capital(e)?;
        self.check_note_recipient(e)?;
        let mut custody = self.custody;
        let (from, to) = route(e.kind);
        custody.transfer(from, to, e.amount)?;
        custody.advances.apply_capital(e.kind, e.amount)?;
        let note = note_principal(&self.notes, e.kind, e.amount)?;
        let recap = if let CapitalKind::NoteDeposit { note } = e.kind {
            Some(self.with_deposit(note, e.counterparty, e.amount)?)
        } else {
            None
        };
        let mut subsidies = self.treasury.subsidies;
        if let CapitalKind::OperatorCostSubsidy = e.kind {
            subsidies = add(subsidies, e.amount)?;
        }
        let mut model = self.model;
        if let CapitalKind::GenesisFloor = e.kind {
            let capacity = self.capacity_with(custody.house_cash, self.model.mu_slow)?;
            model = model.fund_genesis(e.amount)?;
            self.exposure.start_hour(capacity);
        }
        let equity = custody
            .house_cash
            .checked_sub(self.queue_debt()?)
            .ok_or(DomainError::Overflow)?;
        if let CapitalKind::Donation = e.kind {
            custody.retained = add(
                custody.retained,
                donated_excess(&model, &custody, e.amount, equity)?,
            )?;
        }
        self.model = model.with_funded_floor(add(model.achieved, custody.retained)?, equity);
        self.custody = custody;
        self.treasury.subsidies = subsidies;
        if let Some((note, principal)) = note {
            self.notes.insert(note, principal);
        }
        if let Some(recap) = recap {
            self.recap = recap;
        }
        Ok(())
    }

    pub(crate) fn claim(&mut self, e: &Claimed) -> Result<(), DomainError> {
        non_negative("claimed", e.amount)?;
        let mut view = self.account(e.account);
        self.settle_account(&mut view)?;
        view.available = add(view.available, e.amount)?;
        match e.source {
            ClaimSource::Distribution => {
                let claimable = view.holding.claimable()?;
                take("claimable distribution credits", claimable, e.amount)?;
                view.holding.claimed = add(view.holding.claimed, e.amount)?;
                let credits = self.custody.distribution_credits;
                let credits = take("distribution credits", credits, e.amount)?;
                self.custody.distribution_credits = credits;
            }
            ClaimSource::Tranche { tranche: w } => {
                let mut tranche = self.tranches.get(&w).copied().unwrap_or_default();
                take(
                    "tranche paid-but-unpulled credits",
                    tranche.unpulled()?,
                    e.amount,
                )?;
                view.queued
                    .insert(w, self.pulled_entry(e.account, w, e.amount)?);
                tranche.claimed = add(tranche.claimed, e.amount)?;
                self.tranches.insert(w, tranche);
            }
        }
        self.accounts.insert(e.account, view);
        Ok(())
    }

    /// A CHIPS cost the treasury pays leaves custody and a SOL cost it pays leaves its SOL;
    /// the operator pays from outside, and SOL never touches CHIPS. Every cost joins the
    /// treasury's trailing cost in its own currency and the cumulative costs.
    pub(crate) fn pay_cost(&mut self, e: &CostPaid) -> Result<(), DomainError> {
        if e.modelled && self.winddown.completed.is_some() {
            return Err(DomainError::Policy(
                "modeled costs ended at wind-down completion",
            ));
        }
        if e.amount < 0 {
            return Err(DomainError::NegativeAmount("cost_paid"));
        }
        let mut custody = self.custody;
        match (e.currency, e.payer) {
            (Currency::Chips, Payer::Treasury) => {
                custody.transfer(Pot::Treasury, Pot::External, Cents(e.amount))?;
            }
            (Currency::Chips, Payer::Operator)
            | (Currency::Sol, Payer::Treasury | Payer::Operator) => {}
        }
        let mut treasury = self.treasury.with_cost(e)?;
        if (e.currency, e.payer) == (Currency::Sol, Payer::Treasury) {
            treasury.sol.pay(Lamports(e.amount))?;
        }
        self.custody = custody;
        self.treasury = treasury;
        Ok(())
    }

    /// Treasury CHIPS swept out to the operator.
    pub(crate) fn sweep(&mut self, amount: Cents) -> Result<(), DomainError> {
        if self.winddown.active
            && (self.winddown.completed.is_none() || amount != self.custody.treasury)
        {
            return Err(DomainError::Policy(
                "wind-down sweeps only its final residual",
            ));
        }
        non_negative("swept", amount)?;
        let mut custody = self.custody;
        custody.transfer(Pot::Treasury, Pot::External, amount)?;
        let sweeps = add(self.treasury.sweeps, amount)?;
        self.custody = custody;
        self.treasury.sweeps = sweeps;
        Ok(())
    }

    /// Checks a close's shape and that every field is the one the ledger derives; the
    /// owner journals close step 3's repayments before the close itself.
    fn check_close(&self, e: &EpochClosed) -> Result<(), DomainError> {
        super::native_draw::boundary(self)?;
        self.check_epoch("epoch_closed", e.epoch)?;
        if !e.next_multiplier.is_postable() {
            return Err(DomainError::MultiplierOutOfRange(e.next_multiplier));
        }
        for amount in [e.distributable, e.treasury_part, e.holder_part, e.retained] {
            non_negative("epoch_closed", amount)?;
        }
        let parts = add(add(e.treasury_part, e.holder_part)?, e.retained)?;
        if parts != e.distributable {
            return Err(DomainError::CloseBounds(
                "treasury + holders + retained must equal X",
            ));
        }
        if e.index < self.clock.index {
            return Err(DomainError::CloseBounds("the index never decreases"));
        }
        if !self.daily_split()?.repayments.is_empty() {
            return Err(DomainError::CloseBounds(
                "the lenders are repaid before the split",
            ));
        }
        let expired = self.exposure.carries.values();
        if expired.into_iter().any(|carry| carry.forfeit_at <= e.epoch) {
            return Err(DomainError::CloseBounds(
                "a carry whose life ends at this close is forfeited before it",
            ));
        }
        if !self.coupons_due()?.is_empty() {
            return Err(DomainError::CloseBounds(
                "the note coupons are issued before the close",
            ));
        }
        check_derived_close(e, &self.epoch_closed()?)
    }

    /// Applies a daily close (§11 close steps 2, 3, 5, 6, 7): activation, A from the half
    /// rule; the treasury part to the treasury and the holder part to the holder pool, out of
    /// house cash; the retained part stays in house cash as R (ECONOMY §3.2 "R is permanent
    /// house capital"); the index and carry; then the healthy test, which re-anchors `F_anc`;
    /// the boost's episode, budgets and boost base; and the funded floor.
    pub(crate) fn close_epoch(&mut self, e: &EpochClosed) -> Result<(), DomainError> {
        self.check_close(e)?;
        let mut custody = self.custody;
        let paid_out = add(e.treasury_part, e.holder_part)?;
        let boost = self.boost_close(paid_out)?;
        custody.house_cash = take("house cash", custody.house_cash, paid_out)?;
        custody.treasury = add(custody.treasury, e.treasury_part)?;
        custody.retained = add(custody.retained, e.retained)?;
        custody.distribution_credits = add(custody.distribution_credits, e.holder_part)?;
        custody.holder_carry = e.carry;
        let model = self.closed_model(e, &custody)?;
        let next = e.epoch.0.checked_add(1).ok_or(DomainError::Overflow)?;
        let mut supply = self.closed_supply(e)?;
        let boost = self.boost_after(&boost, &mut supply)?;
        let capacity = self.capacity_with(custody.house_cash, self.model.mu_slow)?;
        self.custody = custody;
        self.model = model;
        self.supply = supply;
        self.boost = boost;
        self.exposure.start_hour(capacity);
        self.reset_note_hours();
        self.clock.open_epoch = Epoch(next);
        self.clock.posted_multiplier = e.next_multiplier;
        self.clock.index = e.index;
        Ok(())
    }

    /// The model after close `e` moved custody to `custody`: A from the half rule; at a
    /// healthy close (empty queue, nothing owed, E ≥ A + R) `F_anc` := A + R (D15); then the
    /// funded floor (D11).
    fn closed_model(&self, e: &EpochClosed, custody: &Custody) -> Result<ModelState, DomainError> {
        let queue = self.queue_debt()?;
        let floor = add(e.buffer_achieved, custody.retained)?;
        let equity = custody
            .house_cash
            .checked_sub(queue)
            .ok_or(DomainError::Overflow)?;
        let healthy = self.is_queue_empty()? && !self.owes_capital() && equity >= floor;
        let model = ModelState {
            achieved: e.buffer_achieved,
            anchor: if healthy { floor } else { self.model.anchor },
            ..self.model
        };
        Ok(model.with_funded_floor(floor, equity))
    }

    pub(crate) fn issue_coupon(&mut self, e: &CouponIssued) -> Result<(), DomainError> {
        if !self.notes.contains_key(&e.note) {
            return Err(DomainError::Note {
                note: e.note,
                detail: "unknown note",
            });
        }
        if e.units < Ratio::ZERO {
            return Err(DomainError::NegativeAmount("coupon_issued"));
        }
        let (units, _) = SubAtomic::floor_of(e.units)?;
        let recap = self.with_coupon(e)?;
        let mut view = self.account(e.lender);
        view.coupons = view
            .coupons
            .checked_add(units)
            .ok_or(DomainError::Overflow)?;
        let issuing = self.issue(&mut view, units, SubAtomic::ZERO)?;
        self.supply.issuing.insert(self.clock.open_epoch, issuing);
        self.accounts.insert(e.lender, view);
        self.recap = recap;
        Ok(())
    }

    pub(crate) fn close_hour(&mut self, e: &HourClosed) -> Result<(), DomainError> {
        super::native_draw::boundary(self)?;
        let last = self.clock.last_hour.map(|hour| hour.hour);
        if last.is_some_and(|last| e.hour <= last) {
            return Err(DomainError::HourOutOfOrder { last, got: e.hour });
        }
        // ModelMoney decoding already rejects negative values. Recompute the full-width
        // derived buffer below, before any projection write.
        let expected = self.queue_state()?;
        if e.queue != expected {
            return Err(DomainError::QueueMismatch {
                expected,
                got: e.queue,
            });
        }
        let recap = self.sampled_notes(e.hour)?;
        let (model, inputs) = self.model_after_hour(e.hour)?;
        check_derived_hour(e, &self.hour_record(e.hour, &model, &inputs)?)?;
        let capacity = self.capacity_with(self.custody.house_cash, model.mu_slow)?;
        self.recap = recap;
        self.treasury = self.treasury.closed_through(last, e.hour);
        self.model = model;
        self.exposure.start_hour(capacity);
        self.inputs = inputs;
        self.clock.last_hour = Some(*e);
        self.prune_inflow(e.hour);
        Ok(())
    }

    pub(crate) fn halt_admission(&mut self, e: Admission) -> Result<(), DomainError> {
        if self.halt.is_some() {
            return Err(DomainError::Admission("admission is already halted"));
        }
        self.halt = Some(e);
        Ok(())
    }

    pub(crate) fn resume_admission(&mut self, e: Admission) -> Result<(), DomainError> {
        match self.halt {
            None => Err(DomainError::Admission("admission is not halted")),
            Some(halt) if halt.reason != e.reason => Err(DomainError::Admission(
                "a resume must name the reason of the halt in force",
            )),
            Some(_) => {
                self.halt = None;
                Ok(())
            }
        }
    }
}
