//! The daily close's split (ECONOMY §3.2, §3.3 "The half rule", §11 close step 3; decisions
//! D04, D05, D07, D09, D104).
//!
//! [`daily_split`] is the whole of close step 3 as one pure function of the pre-close state:
//! with an empty queue it raises the achieved buffer A by the half rule, repays the lenders
//! in seniority order from the cash above the floor, splits the rest X 50/50, shares the
//! holder half with the genesis stake `S_v` until the sunset, and steps the reward index.
//! [`LedgerState::daily_split`] reads its inputs from the projection.
//!
//! Both rounding remainders are kept exactly (D104): the carry is the index division's
//! remainder in 10⁻¹⁸ cents, and each account accrues `units·(I − checkpoint)` exactly and
//! claims the whole cents of it, so lazy settlement equals an eager checkpoint at every close
//! and the accounts can never claim more than the holder pay committed to the index.
use crate::economy::{
    journal::{
        custody::Advances,
        events::CapitalKind,
        ledger::{add, DomainError, LedgerState},
    },
    register::EDGE1_REGISTER,
    units::{Cents, Edge, Epoch, NoteId, SubCents},
    wide::ModelMoney,
};

/// EDGE-1's genesis stake `S_v`: 306,250.00 EDGE (ECONOMY §3.2). A ledger applies its own
/// register's ([`LedgerState::genesis_stake`]).
pub const GENESIS_STAKE: Edge = Edge(EDGE1_REGISTER.genesis_stake_edge);
/// The first epoch whose close pays holders the whole holder half (ECONOMY §3.2, D10).
pub const SUNSET: Epoch = Epoch(1_825);

/// What the house owes its lenders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    /// Outstanding recap-note principal, oldest deposit first.
    pub notes: Vec<(NoteId, Cents)>,
    pub advances: Advances,
}

/// The state close step 3 reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseInputs {
    /// The epoch being closed.
    pub epoch: Epoch,
    pub house_cash: Cents,
    /// Queue debt after the close's standby step.
    pub queue: Cents,
    /// No unpaid debt, open tranche or unclaimed credit remains (D90).
    /// This lifetime condition is distinct from the monetary debt above.
    pub queue_empty: bool,
    /// Profit of books drawn and not yet credited.
    pub payables: Cents,
    /// A before this close.
    pub achieved: Cents,
    /// Retained capital R before this close.
    pub retained: Cents,
    /// The buffer target T = max(K0, B).
    pub target: ModelMoney,
    pub owed: Owed,
    /// Activated eligible supply S after this close's activation.
    pub supply: Edge,
    /// The carry from the previous close.
    pub carry: SubCents,
    /// The reward index before this close's step, scaled by 10¹⁸.
    pub index: u128,
}

/// One repayment of close step 3, as the capital event that records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repayment {
    pub kind: CapitalKind,
    pub amount: Cents,
}

/// What close step 3 decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split {
    /// A after the half rule.
    pub achieved: Cents,
    /// The floor A + R the surplus is measured against.
    pub floor: Cents,
    /// Repayments in seniority order.
    pub repayments: Vec<Repayment>,
    /// X, the split.
    pub distributable: Cents,
    /// X − ⌊X/2⌋.
    pub treasury_part: Cents,
    /// The holders' share of the holder half H = ⌊X/2⌋.
    pub holder_part: Cents,
    /// H minus the holders' share: added to R.
    pub retained: Cents,
    /// The index after this close's step.
    pub index: u128,
    /// `carry_out`: the holder pay the index step left over, paid at the next close.
    pub carry: SubCents,
}

fn wide(value: i64) -> i128 {
    i128::from(value)
}

fn narrow(value: i128) -> Result<Cents, DomainError> {
    i64::try_from(value)
        .map(Cents)
        .map_err(|_| DomainError::Overflow)
}

fn non_negative_u128(value: i64) -> Result<u128, DomainError> {
    u128::try_from(value).map_err(|_| DomainError::Overflow)
}

impl Owed {
    fn total(&self) -> Result<Cents, DomainError> {
        let a = self.advances;
        let advances = [a.fund, a.treasury, a.standby, a.operator_queue];
        self.notes
            .iter()
            .map(|(_, principal)| *principal)
            .chain(advances)
            .try_fold(Cents::ZERO, add)
    }

    /// Every class in repayment order: notes (oldest first) → fund → treasury → standby →
    /// operator queue advance (ECONOMY §3.2, D05).
    fn classes(&self) -> Vec<(CapitalKind, Cents)> {
        let a = self.advances;
        let notes = self
            .notes
            .iter()
            .map(|(note, principal)| (CapitalKind::NoteRepay { note: *note }, *principal));
        notes
            .chain([
                (CapitalKind::FundRepay, a.fund),
                (CapitalKind::TreasuryRepay, a.treasury),
                (CapitalKind::StandbyRepay, a.standby),
                (CapitalKind::OperatorQueueRepay, a.operator_queue),
            ])
            .collect()
    }
}

/// `A_t` by the half rule (ECONOMY §3.3, D04): T if T ≤ A, else
/// `A + min(T − A, ⌊max(0, s_t)/2⌋)`.
fn half_rule(inputs: &CloseInputs) -> Result<Cents, DomainError> {
    let achieved = ModelMoney::try_from(inputs.achieved)?;
    if inputs.target <= achieved {
        return Ok(inputs.target.try_cents()?);
    }
    let spare = wide(inputs.house_cash.0)
        - wide(inputs.queue.0)
        - wide(inputs.payables.0)
        - (wide(inputs.achieved.0) + wide(inputs.retained.0))
        - wide(inputs.owed.total()?.0);
    let half = ModelMoney::from_nonnegative_i128(spare.max(0) / 2)?;
    let rise = inputs.target.checked_sub(achieved)?.min(half);
    Ok(achieved.checked_add(rise)?.try_cents()?)
}

/// Pays each class `min(avail, outstanding)` in order; returns the repayments and what is
/// left, X.
pub(crate) fn repay(mut avail: Cents, owed: &Owed) -> Result<(Vec<Repayment>, Cents), DomainError> {
    let mut repayments = Vec::new();
    for (kind, outstanding) in owed.classes() {
        let amount = avail.min(outstanding);
        if amount.0 > 0 {
            repayments.push(Repayment { kind, amount });
            avail = avail.checked_sub(amount).ok_or(DomainError::Overflow)?;
        }
    }
    Ok((repayments, avail))
}

/// The holders' share of H: `⌊H·S/(S + S_v)⌋` before the sunset, H from it, 0 when S = 0.
fn holders_share(
    epoch: Epoch,
    half: Cents,
    supply: Edge,
    genesis_stake: Edge,
) -> Result<Cents, DomainError> {
    if supply.0 == 0 {
        return Ok(Cents::ZERO);
    }
    if epoch >= SUNSET {
        return Ok(half);
    }
    let supply = non_negative_u128(supply.0)?;
    let diluted = supply
        .checked_add(non_negative_u128(genesis_stake.0)?)
        .ok_or(DomainError::Overflow)?;
    let share = edge_math::mul_div_floor(non_negative_u128(half.0)?, supply, diluted)
        .map_err(|_| DomainError::Overflow)?;
    i64::try_from(share)
        .map(Cents)
        .map_err(|_| DomainError::Overflow)
}

/// The index step: `pay = holders + carry_in`, `step = ⌊pay/S⌋` (pay in 10⁻¹⁸ cents),
/// `carry_out = pay − step·S`. `None` when the index would overflow `u128`.
pub(crate) fn step_index(
    holders: Cents,
    carry: SubCents,
    supply: Edge,
    index: u128,
) -> Result<Option<(u128, SubCents)>, DomainError> {
    let pay = SubCents::of(holders)?
        .checked_add(carry)
        .ok_or(DomainError::Overflow)?;
    if supply.0 == 0 {
        return Ok(Some((index, pay)));
    }
    let supply = non_negative_u128(supply.0)?;
    let step = pay.0 / supply;
    let carry_out = pay.0 - step * supply;
    Ok(index
        .checked_add(step)
        .map(|index| (index, SubCents(carry_out))))
}

/// Close step 3 (ECONOMY §3.2, §3.3, §11): with an empty queue, the half rule, the
/// repayments, the split, R and the index step; with a queue, nothing moves.
///
/// # Errors
///
/// Overflow in the cent arithmetic.
pub fn daily_split(inputs: &CloseInputs) -> Result<Split, DomainError> {
    daily_split_with_genesis_stake(inputs, GENESIS_STAKE)
}

/// Computes the split using a virtual stake expressed in the inputs' atomic units.
/// # Errors
/// A negative virtual stake or overflow in the accounting arithmetic.
pub fn daily_split_with_genesis_stake(
    inputs: &CloseInputs,
    genesis_stake: Edge,
) -> Result<Split, DomainError> {
    non_negative_u128(genesis_stake.0)?;
    let unchanged = Split {
        achieved: inputs.achieved,
        floor: add(inputs.achieved, inputs.retained)?,
        repayments: Vec::new(),
        distributable: Cents::ZERO,
        treasury_part: Cents::ZERO,
        holder_part: Cents::ZERO,
        retained: Cents::ZERO,
        index: inputs.index,
        carry: inputs.carry,
    };
    if inputs.queue.0 > 0 || !inputs.queue_empty {
        return Ok(unchanged);
    }
    let achieved = half_rule(inputs)?;
    let floor = add(achieved, inputs.retained)?;
    let surplus = wide(inputs.house_cash.0) - wide(floor.0) - wide(inputs.payables.0);
    let (repayments, distributable) = repay(narrow(surplus.max(0))?, &inputs.owed)?;
    let half = Cents(distributable.0 / 2);
    let holders = holders_share(inputs.epoch, half, inputs.supply, genesis_stake)?;
    let paid = Split {
        achieved,
        floor,
        repayments,
        ..unchanged
    };
    let Some((index, carry)) = step_index(holders, inputs.carry, inputs.supply, inputs.index)?
    else {
        return Ok(paid);
    };
    Ok(Split {
        distributable,
        treasury_part: Cents(distributable.0 - half.0),
        holder_part: holders,
        retained: Cents(half.0 - holders.0),
        index,
        carry,
        ..paid
    })
}

impl LedgerState {
    /// The inputs of close step 3 at this state. Books settle at the draw locally (ECONOMY
    /// §11 "Settle at the draw"), so no drawn book is uncredited; the payables are the open
    /// and pending-redemption Lightning Blackjack carries' h(m)·L (ECONOMY §14).
    ///
    /// # Errors
    ///
    /// Overflow in the queue debt or the supply.
    pub fn close_inputs(&self) -> Result<CloseInputs, DomainError> {
        let mut notes: Vec<_> = self
            .notes
            .iter()
            .filter(|(_, principal)| principal.0 > 0)
            .map(|(note, principal)| (*note, *principal))
            .collect();
        notes.sort_by_key(|(note, _)| {
            self.recap
                .notes
                .get(note)
                .map(|terms| (terms.hour, terms.lender))
        });
        Ok(CloseInputs {
            epoch: self.clock.open_epoch,
            house_cash: self.custody.house_cash,
            queue: self.queue_debt()?,
            queue_empty: self.is_queue_empty()?,
            payables: self.exposure.carry_payables()?,
            achieved: self.model.achieved,
            retained: self.custody.retained,
            target: self.model.target()?,
            owed: Owed {
                notes,
                advances: self.custody.advances,
            },
            supply: self.supply_at_close()?.eligible()?,
            carry: self.custody.holder_carry,
            index: self.clock.index,
        })
    }

    /// Close step 3 of the open epoch at this state. The owner journals its repayments as
    /// capital events before `epoch_closed`; repaying moves cash and debt one for one, so
    /// the half rule and X are the same before and after them.
    ///
    /// # Errors
    ///
    /// Overflow in the inputs or the split.
    pub fn daily_split(&self) -> Result<Split, DomainError> {
        if self.winddown.active {
            return self.winddown_split();
        }
        daily_split_with_genesis_stake(&self.close_inputs()?, self.genesis_stake()?)
    }
}
