//! The EDGE ledger (ECONOMY §3.10 "Epochs and activation", "Lazy activation", "What joins a
//! bucket"; ONCHAIN §5.3; decisions D07, D08; ticket 09).
//!
//! - **Issuance.** Every atomic unit an account issues (`⌊accumulator / 10¹⁸⌋ − issued`)
//!   joins the account's pending bucket of the open epoch, and the floored sub-atomic credit
//!   joins that epoch's global total.
//! - **Activation.** The close of epoch e activates epoch e − 1's total before its split:
//!   supply S is `⌊Σ activated credit / 10¹⁸⌋`. No close visits an account.
//! - **Lazy settlement.** On an account's first touch after the close of f + 1, its bucket
//!   of epoch f is credited `⌊units·(I − index_at_close(f)) / 10¹⁸⌋` and joins the eligible
//!   holding with the current index as checkpoint. Touches are issuance, a claim, and a
//!   read through [`LedgerState::edge_view`], which settles a copy. A touch first issues the
//!   boost of every bucket whose acceptance close has passed (ticket 16, `boost.rs`).
//! - **Distributions.** Each settlement adds `units·(I − checkpoint)` exactly, in 10⁻¹⁸ cents,
//!   to the account's accrual; the account can claim the whole cents of it (D104). Being
//!   exact, lazy settlement equals an eager checkpoint at every close, and the sub-cent
//!   remainders are the holder dust.
//!
//! Each account's issued units telescope, so its eligible units are `⌊its activated credit /
//! 10¹⁸⌋` and S exceeds their sum by less than one atomic unit per account: supply dust
//! (invariant 6).
use crate::economy::{
    journal::{
        events::EpochClosed,
        ledger::{add, AccountView, DomainError, LedgerState},
    },
    ratio::Ratio,
    units::{AccountId, Cents, Edge, Epoch, Seq, SubAtomic, SubCents},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Units issued in one epoch and not yet eligible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bucket {
    /// The issuance epoch.
    pub epoch: Epoch,
    pub units: Edge,
    /// `Σ (m − 1)·max(0, C)` of the books finalized in their own acceptance epoch, which the
    /// close of that epoch resolves with `f_e` (ticket 16; zero until then).
    pub boost_base: SubAtomic,
}

/// One account's EDGE: at most two pending buckets and the eligible holding.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holding {
    /// Pending buckets, oldest first; never more than two after a touch.
    pub buckets: Vec<Bucket>,
    /// Activated units, sharing in distributions.
    pub eligible: Edge,
    /// The reward index at the eligible holding's last settlement, scaled by 10¹⁸.
    #[serde(deserialize_with = "crate::economy::units::wide::deserialize")]
    pub checkpoint: u128,
    /// Distributions credited by the index, exact, in 10⁻¹⁸ cents.
    pub accrued: SubCents,
    /// Distributions claimed so far.
    pub claimed: Cents,
}

impl Holding {
    /// What the account can claim now: `⌊accrued / 10¹⁸⌋ − claimed`.
    ///
    /// # Errors
    ///
    /// Overflow if the accrual does not fit in `i64` cents.
    pub fn claimable(&self) -> Result<Cents, DomainError> {
        self.accrued
            .whole()?
            .checked_sub(self.claimed)
            .ok_or(DomainError::Overflow)
    }
}

/// The holder pool split into its three parts (ECONOMY §12 invariant 1): what the accounts
/// can claim, the carry, and the dust, the accounts' sub-cent remainders and the share of the
/// supply dust, which no one can claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HolderPool {
    pub claimable: Cents,
    pub carry: SubCents,
    pub dust: SubCents,
}

/// What one daily close froze for lazy settlement (ECONOMY §3.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseRecord {
    /// The index after this close's step, scaled by 10¹⁸.
    #[serde(deserialize_with = "crate::economy::units::wide::deserialize")]
    pub index_at_close: u128,
    /// `f_e`, the boost fraction of the books accepted in this epoch.
    pub pro_rata: Ratio,
    /// Eligible supply S after this close's activation.
    pub supply: Edge,
    /// The genesis stake's share of the holder half (the retained part).
    pub genesis_stake_share: Cents,
    /// Holder pay carried to the next close, in 10⁻¹⁸ cents.
    pub carry: SubCents,
}

/// Global supply: activated credit, the per-epoch totals still pending and the close records.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Supply {
    /// Σ activated credit, in 10⁻¹⁸ atomic units.
    pub activated: SubAtomic,
    /// Credit issued per epoch and not yet activated (the open epoch and the one before).
    pub issuing: BTreeMap<Epoch, SubAtomic>,
    /// One record per daily close.
    pub closes: BTreeMap<Epoch, CloseRecord>,
}

impl Supply {
    /// Eligible supply S, `⌊activated / 10¹⁸⌋`.
    ///
    /// # Errors
    ///
    /// Overflow if S does not fit in `i64` atomic units.
    pub fn eligible(&self) -> Result<Edge, DomainError> {
        Ok(self.activated.whole()?)
    }
}

/// Ownership in hundredths of a basis point (1,000,000 is the whole supply), rounded down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Ownership(pub u64);

/// A pending bucket as the player sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingBucket {
    pub epoch: Epoch,
    pub units: Edge,
    pub boost_base: SubAtomic,
    /// The close at which the units join S: the close of `epoch + 1`.
    pub activates_at: Epoch,
}

/// One account's EDGE projection, every figure at one journal sequence (ECONOMY §10
/// "Holdings and share"; CLIENT §5.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeView {
    /// The journal sequence the figures are read at.
    pub seq: Option<Seq>,
    pub open_epoch: Epoch,
    /// Floored κ·C of accepted books not yet finalized (sub-atomic).
    pub unfinalized: SubAtomic,
    /// Issued units not yet eligible, by bucket.
    pub pending: Vec<PendingBucket>,
    /// Lifetime issued units.
    pub earned: Edge,
    /// Underwater boost credit issued so far (part of `earned`), in 10⁻¹⁸ atomic units.
    pub boost: SubAtomic,
    pub eligible: Edge,
    /// Distributions credited and not yet claimed, in cents.
    pub claimable: Cents,
    /// Eligible supply S.
    pub supply: Edge,
    /// `eligible ÷ S`; `None` when S = 0.
    pub ownership: Option<Ownership>,
}

fn atomic(value: Edge) -> Result<u128, DomainError> {
    u128::try_from(value.0).map_err(|_| DomainError::Overflow)
}

/// `units·(index − checkpoint)`, exact, in 10⁻¹⁸ cents. It never exceeds the holder pay
/// committed to the index, which fits in `i64` cents, so it fits in `u128`.
fn credit(units: Edge, index: u128, checkpoint: u128) -> Result<SubCents, DomainError> {
    let step = index.checked_sub(checkpoint).ok_or(DomainError::Overflow)?;
    atomic(units)?
        .checked_mul(step)
        .map(SubCents)
        .ok_or(DomainError::Overflow)
}

fn accrue(accrued: SubCents, credit: SubCents) -> Result<SubCents, DomainError> {
    accrued.checked_add(credit).ok_or(DomainError::Overflow)
}

fn ownership(eligible: Edge, supply: Edge) -> Result<Option<Ownership>, DomainError> {
    if supply.0 == 0 {
        return Ok(None);
    }
    let share = edge_math::mul_div_floor(atomic(eligible)?, 1_000_000, atomic(supply)?)
        .map_err(|_| DomainError::Overflow)?;
    u64::try_from(share)
        .map(|share| Some(Ownership(share)))
        .map_err(|_| DomainError::Overflow)
}

impl LedgerState {
    /// Whether the close of `epoch + 1` has happened.
    fn activated(&self, epoch: Epoch) -> bool {
        u64::from(epoch.0) + 2 <= u64::from(self.clock.open_epoch.0)
    }

    /// Settles the holding at the current index: accrues the eligible units first, then
    /// moves every bucket whose activation close has passed into the eligible holding.
    pub(crate) fn settle_holding(&self, holding: &mut Holding) -> Result<(), DomainError> {
        let index = self.clock.index;
        let mut accrued = accrue(
            holding.accrued,
            credit(holding.eligible, index, holding.checkpoint)?,
        )?;
        let mut eligible = holding.eligible;
        let mut pending = Vec::with_capacity(holding.buckets.len());
        for bucket in &holding.buckets {
            if !self.activated(bucket.epoch) {
                pending.push(*bucket);
                continue;
            }
            let close = self
                .supply
                .closes
                .get(&bucket.epoch)
                .ok_or(DomainError::MissingClose(bucket.epoch))?;
            accrued = accrue(accrued, credit(bucket.units, index, close.index_at_close)?)?;
            eligible = Edge(
                eligible
                    .0
                    .checked_add(bucket.units.0)
                    .ok_or(DomainError::Overflow)?,
            );
        }
        *holding = Holding {
            buckets: pending,
            eligible,
            checkpoint: index,
            accrued,
            claimed: holding.claimed,
        };
        Ok(())
    }

    /// A touch (ECONOMY §3.10): issues the boost of every bucket whose acceptance close has
    /// passed, then settles the holding at the current index.
    pub(crate) fn settle_account(&self, view: &mut AccountView) -> Result<(), DomainError> {
        self.resolve_boost(view)?;
        self.settle_holding(&mut view.holding)
    }

    /// Touches the account, then adds `credit` to its accumulator; the atomic units it
    /// completes join the open epoch's bucket, and `boost_base` (a book finalized in its own
    /// acceptance epoch) joins that bucket's boost base. Returns the open epoch's new global
    /// total, which the caller writes once every other check has passed.
    pub(crate) fn issue(
        &self,
        view: &mut AccountView,
        credit: SubAtomic,
        boost_base: SubAtomic,
    ) -> Result<SubAtomic, DomainError> {
        self.settle_account(view)?;
        let units = view.accrue(credit)?;
        let epoch = self.clock.open_epoch;
        if units.0 > 0 || boost_base.0 > 0 {
            let buckets = &mut view.holding.buckets;
            match buckets.last_mut() {
                Some(bucket) if bucket.epoch == epoch => {
                    bucket.units = Edge(
                        bucket
                            .units
                            .0
                            .checked_add(units.0)
                            .ok_or(DomainError::Overflow)?,
                    );
                    bucket.boost_base = bucket
                        .boost_base
                        .checked_add(boost_base)
                        .ok_or(DomainError::Overflow)?;
                }
                Some(_) | None => buckets.push(Bucket {
                    epoch,
                    units,
                    boost_base,
                }),
            }
        }
        let total = self.supply.issuing.get(&epoch).copied().unwrap_or_default();
        total.checked_add(credit).ok_or(DomainError::Overflow)
    }

    /// The supply after the close of the open epoch activates the epoch before it (close
    /// step 2): what that close's split divides by.
    ///
    /// # Errors
    ///
    /// Overflow if the activated credit does not fit.
    pub fn supply_at_close(&self) -> Result<Supply, DomainError> {
        let mut supply = self.supply.clone();
        if let Some(previous) = self.clock.open_epoch.0.checked_sub(1) {
            if let Some(credit) = supply.issuing.remove(&Epoch(previous)) {
                supply.activated = supply
                    .activated
                    .checked_add(credit)
                    .ok_or(DomainError::Overflow)?;
            }
        }
        Ok(supply)
    }

    /// The supply after `e`: activation of the epoch before, then the close's record.
    pub(crate) fn closed_supply(&self, e: &EpochClosed) -> Result<Supply, DomainError> {
        let mut supply = self.supply_at_close()?;
        let record = CloseRecord {
            index_at_close: e.index,
            pro_rata: e.pro_rata,
            supply: supply.eligible()?,
            genesis_stake_share: e.retained,
            carry: e.carry,
        };
        supply.closes.insert(e.epoch, record);
        Ok(supply)
    }

    /// The account's EDGE at this state, settled on a copy (a read never writes).
    ///
    /// # Errors
    ///
    /// Overflow in the settlement or the share.
    pub fn edge_view(&self, account: AccountId, seq: Option<Seq>) -> Result<EdgeView, DomainError> {
        let mut view = self.account(account);
        self.settle_account(&mut view)?;
        let holding = &view.holding;
        let supply = self.supply.eligible()?;
        let pending = holding
            .buckets
            .iter()
            .map(|bucket| {
                let next = bucket.epoch.0.checked_add(1).ok_or(DomainError::Overflow)?;
                Ok(PendingBucket {
                    epoch: bucket.epoch,
                    units: bucket.units,
                    boost_base: bucket.boost_base,
                    activates_at: Epoch(next),
                })
            })
            .collect::<Result<_, DomainError>>()?;
        Ok(EdgeView {
            seq,
            open_epoch: self.clock.open_epoch,
            unfinalized: view.pending_credit,
            pending,
            earned: view.issued,
            boost: view.boost,
            eligible: holding.eligible,
            claimable: holding.claimable()?,
            supply,
            ownership: ownership(holding.eligible, supply)?,
        })
    }
}

impl LedgerState {
    /// The holder pool's parts at this state, every account settled on a copy:
    /// `claimable + carry + dust = distribution credits` (ECONOMY §3.2 "Rounding remainders").
    ///
    /// # Errors
    ///
    /// Overflow, or the accounts' credits exceeding the pool (a broken ledger).
    pub fn holder_pool(&self) -> Result<HolderPool, DomainError> {
        let mut claimable = Cents::ZERO;
        for view in self.accounts.values() {
            let mut view = view.clone();
            self.settle_account(&mut view)?;
            claimable = add(claimable, view.holding.claimable()?)?;
        }
        let carry = self.custody.holder_carry;
        let dust = SubCents::of(self.custody.distribution_credits)?
            .checked_sub(SubCents::of(claimable)?)
            .and_then(|rest| rest.checked_sub(carry))
            .ok_or(DomainError::CloseBounds(
                "the accounts' credits exceed the holder pool",
            ))?;
        Ok(HolderPool {
            claimable,
            carry,
            dust,
        })
    }
}
