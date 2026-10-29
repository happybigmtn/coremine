//! The treasury's projection (ECONOMY §3.12, §3.6 "How the standby room grows", §3.4 healthy
//! hour, §10 "Treasury and backstops"; D15, D26): the trailing cost behind the 540-day
//! runway, the healthy-hour test, the refill and sweep an hour end owes, the standby room,
//! and the treasury figures the house page publishes.
//!
//! The trailing window is the open hour and the 719 closed hours before it, so at hour end
//! step 6 it is exactly the 720 hours ending with the hour being closed (its cost was paid at
//! step 2), and between hour ends it is the 720 hours ending with the open one.
use crate::economy::{
    journal::{
        events::{CostPaid, Currency, Payer},
        ledger::{add, DomainError, LedgerState},
    },
    ratio::Ratio,
    register::EDGE1_REGISTER,
    units::{Cents, Lamports, Tranche},
    wide::ModelMoney,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Hours in the trailing cost window: 30 days.
pub const TRAILING_HOURS: usize = 720;
/// Days of cost the runway reserves.
pub const RUNWAY_DAYS: i64 = 540;
/// Days in the trailing cost window.
pub const TRAILING_DAYS: i64 = 30;
/// EDGE-1's forecast cost: 36 CHIP a day (the ×1 cost vector, §13). A ledger reads its own
/// register's.
pub const FORECAST_COST_PER_DAY: Cents = Cents(EDGE1_REGISTER.forecast_cost_per_hour * 24);
/// EDGE-1's queue fund full balance: 60,000 CHIP.
pub const QUEUE_FUND_TARGET: Cents = Cents(EDGE1_REGISTER.queue_fund);
/// EDGE-1's operator standby committed at launch: 25,000 CHIP.
pub const STANDBY_COMMITMENT: Cents = Cents(EDGE1_REGISTER.standby_commitment);
/// 10¹⁸: C is kept at this scale per cent.
const C_SCALE: i128 = 1_000_000_000_000_000_000;

/// Cumulative costs of one component, currency and payer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostLine {
    pub component: String,
    pub currency: Currency,
    pub payer: Payer,
    /// In the currency's atomic unit.
    pub amount: i64,
}

/// What the ledger keeps for the treasury.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreasuryLedger {
    /// CHIPS costs of the open hour, whoever paid them.
    open: Cents,
    /// CHIPS costs of each of the last 719 closed hours, oldest first.
    closed: VecDeque<Cents>,
    /// Every cost paid, by component, currency and payer, in order of first payment.
    pub costs: Vec<CostLine>,
    /// Cumulative sweeps to the operator.
    pub sweeps: Cents,
    /// Cumulative operator cost subsidies.
    pub subsidies: Cents,
    /// The treasury's SOL, kept apart from every COREMINE figure. Omitted while untouched,
    /// so a ledger that never saw SOL keeps its earlier state digest.
    #[serde(default, skip_serializing_if = "SolTreasury::is_untouched")]
    pub sol: SolTreasury,
}

/// What the ledger keeps for the treasury's SOL runway, in lamports.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SolTreasury {
    /// Treasury SOL.
    pub balance: Lamports,
    /// SOL costs of the open hour, whoever paid them.
    open: Lamports,
    /// SOL costs of each of the last 719 closed hours, oldest first, from the first hour
    /// with a SOL cost (earlier hours cost nothing).
    closed: VecDeque<Lamports>,
}

impl SolTreasury {
    fn is_untouched(&self) -> bool {
        *self == Self::default()
    }

    /// Closes the open hour after `skipped` cost-free hours. Before the first SOL cost
    /// the window stays empty, which sums the same as a window of zeros.
    fn close_through(&mut self, skipped: usize) {
        if self.open == Lamports::ZERO && self.closed.is_empty() {
            return;
        }
        self.closed
            .extend(std::iter::repeat_n(Lamports::ZERO, skipped));
        self.closed.push_back(std::mem::take(&mut self.open));
        while self.closed.len() >= TRAILING_HOURS {
            self.closed.pop_front();
        }
    }

    /// SOL costs over the trailing 720 hours, the open hour included.
    fn trailing_cost(&self) -> Result<Lamports, DomainError> {
        self.closed
            .iter()
            .try_fold(self.open, |total, cost| overflow(total.checked_add(*cost)))
    }

    /// The treasury pays a SOL cost from its own SOL, never from COREMINE.
    pub(crate) fn pay(&mut self, amount: Lamports) -> Result<(), DomainError> {
        self.balance = self
            .balance
            .checked_sub(amount)
            .filter(|left| left.0 >= 0)
            .ok_or(DomainError::Policy(
                "the treasury's SOL does not cover the SOL cost",
            ))?;
        Ok(())
    }

    /// The SOL runway: 540 days of the trailing SOL cost, and the whole days the balance
    /// lasts at it.
    fn runway(&self) -> Result<SolRunway, DomainError> {
        let trailing_cost = self.trailing_cost()?;
        let days_of = |numerator: i64, days: i64, denominator: i64| {
            i64::try_from(i128::from(numerator) * i128::from(days) / i128::from(denominator))
                .map_err(|_| DomainError::Overflow)
        };
        let (runway, runway_days) = if trailing_cost.0 == 0 {
            (Lamports::ZERO, None)
        } else {
            (
                Lamports(days_of(trailing_cost.0, RUNWAY_DAYS, TRAILING_DAYS)?),
                Some(days_of(self.balance.0, TRAILING_DAYS, trailing_cost.0)?),
            )
        };
        Ok(SolRunway {
            balance: self.balance,
            trailing_cost,
            runway,
            runway_days,
        })
    }
}

impl TreasuryLedger {
    /// The ledger after a cost is paid.
    pub(crate) fn with_cost(&self, cost: &CostPaid) -> Result<Self, DomainError> {
        let mut next = self.clone();
        let line = next.costs.iter_mut().find(|line| {
            line.component == cost.component
                && line.currency == cost.currency
                && line.payer == cost.payer
        });
        match line {
            Some(line) => {
                line.amount = line
                    .amount
                    .checked_add(cost.amount)
                    .ok_or(DomainError::Overflow)?;
            }
            None => next.costs.push(CostLine {
                component: cost.component.clone(),
                currency: cost.currency,
                payer: cost.payer,
                amount: cost.amount,
            }),
        }
        match cost.currency {
            Currency::Chips => next.open = add(next.open, Cents(cost.amount))?,
            Currency::Sol => {
                next.sol.open = overflow(next.sol.open.checked_add(Lamports(cost.amount)))?;
            }
        }
        Ok(next)
    }

    /// The ledger after the hours from `last` (exclusive) to `hour` end: skipped hours cost
    /// nothing, and the open hour's costs belong to `hour`.
    #[must_use]
    pub(crate) fn closed_through(&self, last: Option<Tranche>, hour: Tranche) -> Self {
        let mut next = self.clone();
        let skipped = last.map_or(0, |last| hour.0.saturating_sub(last.0).saturating_sub(1));
        let skipped = usize::try_from(skipped)
            .unwrap_or(usize::MAX)
            .min(TRAILING_HOURS);
        next.closed
            .extend(std::iter::repeat_n(Cents::ZERO, skipped));
        next.closed.push_back(std::mem::take(&mut next.open));
        while next.closed.len() >= TRAILING_HOURS {
            next.closed.pop_front();
        }
        next.sol.close_through(skipped);
        next
    }

    /// CHIPS costs over the trailing 720 hours, the open hour included.
    ///
    /// # Errors
    ///
    /// Overflow if the sum does not fit in `i64` cents.
    pub fn trailing_cost(&self) -> Result<Cents, DomainError> {
        self.closed.iter().copied().try_fold(self.open, add)
    }
}

/// The refill and the sweep hour end step 6 owes; zero when there is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreasuryMoves {
    /// Treasury → queue fund.
    pub refill: Cents,
    /// Treasury → the operator.
    pub sweep: Cents,
}

/// The treasury figures of ECONOMY §10 "Treasury and backstops".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreasuryView {
    /// Treasury CHIPS.
    pub balance: Cents,
    /// The CHIPS runway reserved before any lending or sweep.
    pub runway: Cents,
    /// Whole days the balance lasts at max(trailing daily cost, forecast).
    pub runway_days: i64,
    /// CHIPS costs over the trailing 30 days, whoever paid them.
    pub trailing_cost: Cents,
    /// Cumulative costs by component, currency and payer.
    pub costs: Vec<CostLine>,
    /// (C/2)/cost over the trailing 30 days; `None` while that cost is zero.
    pub income_to_cost: Option<Ratio>,
    /// The ratio is below 1.5: the treasury discloses that the operator funds costs.
    pub operator_funds_costs: bool,
    pub subsidies: Cents,
    pub sweeps: Cents,
    /// max(25,000, sweeps − subsidies) − standby outstanding.
    pub standby_room: Cents,
    /// The SOL runway, stated in SOL and never added to or compared with the COREMINE one.
    pub sol: SolRunway,
}

/// The treasury's SOL runway (ECONOMY §3.12 "Two currencies"): its SOL balance and costs, in
/// lamports. No field is in COREMINE and none is derived from a COREMINE figure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SolRunway {
    /// Treasury SOL.
    pub balance: Lamports,
    /// SOL costs over the trailing 30 days, whoever paid them.
    pub trailing_cost: Lamports,
    /// 540 days of the trailing SOL cost.
    pub runway: Lamports,
    /// Whole days the SOL balance lasts at the trailing SOL cost; `None` while that cost is
    /// zero (no SOL forecast exists to stand in for it).
    pub runway_days: Option<i64>,
}

fn overflow<T>(value: Option<T>) -> Result<T, DomainError> {
    value.ok_or(DomainError::Overflow)
}

impl LedgerState {
    /// The daily cost the runway is sized on: max(trailing 30-day cost, 30 days of forecast),
    /// over 30 days.
    fn runway_basis(&self) -> Result<Cents, DomainError> {
        // The register's forecast cost per hour is in hundredths: a u64 unit times 30 days of
        // it fits i128 before narrowing, and genesis checked it divides by 100.
        let forecast = i128::from(self.atomic_per_chip)
            * i128::from(self.register().forecast_cost_per_hour)
            * 24
            * i128::from(TRAILING_DAYS)
            / 100;
        let forecast = i64::try_from(forecast).map_err(|_| DomainError::Overflow)?;
        Ok(self.treasury.trailing_cost()?.max(Cents(forecast)))
    }

    /// The runway: 540 days of max(trailing 30-day cost, the register's forecast), at least
    /// the register's prefund (ECONOMY §3.12).
    ///
    /// # Errors
    ///
    /// Overflow in the trailing sum or the final runway amount.
    pub fn runway(&self) -> Result<Cents, DomainError> {
        // Multiply before dividing to preserve the floor without an i64 intermediate.
        let basis = i128::from(self.runway_basis()?.0);
        let runway = basis * i128::from(RUNWAY_DAYS) / i128::from(TRAILING_DAYS);
        i64::try_from(runway)
            .map(Cents)
            .map_err(|_| DomainError::Overflow)
    }

    /// The treasury CHIPS above the runway, or zero.
    ///
    /// # Errors
    ///
    /// Overflow in the runway.
    pub fn treasury_spare(&self) -> Result<Cents, DomainError> {
        let spare = overflow(self.custody.treasury.checked_sub(self.runway()?))?;
        Ok(spare.max(Cents::ZERO))
    }

    /// A healthy hour or close (D15): queue = 0, no note, fund, treasury, standby or operator
    /// advance outstanding, and equity E ≥ A + R.
    ///
    /// # Errors
    ///
    /// Overflow in the queue debt, equity or floor.
    pub fn is_healthy(&self) -> Result<bool, DomainError> {
        Ok(self.is_queue_empty()? && !self.owes_capital() && self.equity()? >= self.floor()?)
    }

    /// The queue fund's full balance, the register's queue fund (ECONOMY §3.6).
    ///
    /// # Errors
    ///
    /// Overflow in the declared-unit amount.
    pub fn queue_fund_target(&self) -> Result<Cents, DomainError> {
        self.register_amount(self.register().queue_fund)
    }

    /// Hour end step 6 of `hour` (ECONOMY §3.12, §11): only at a healthy hour, refill the
    /// queue fund to its full balance (60,000 under EDGE-1) from the spare above the runway,
    /// then sweep the treasury above runway + ⌈B/2⌉, B being this hour's buffer. A refill
    /// that leaves the fund short has taken the whole spare, so nothing is swept while the
    /// fund is below its full balance.
    ///
    /// # Errors
    ///
    /// Overflow, or a failure in the hour's model inputs.
    pub fn treasury_moves(&self, hour: Tranche) -> Result<TreasuryMoves, DomainError> {
        if !self.is_healthy()? {
            return Ok(TreasuryMoves::default());
        }
        let runway = self.runway()?;
        let target = self.queue_fund_target()?;
        let missing = overflow(target.checked_sub(self.custody.queue_fund))?;
        let refill = self.treasury_spare()?.min(missing.max(Cents::ZERO));
        let treasury = overflow(self.custody.treasury.checked_sub(refill))?;
        if treasury <= runway {
            return Ok(TreasuryMoves {
                refill,
                sweep: Cents::ZERO,
            });
        }
        let (model, _) = self.model_after_hour(hour)?;
        let kept =
            ModelMoney::try_from(runway)?.checked_add(model.buffer.mul_div_u128_ceil(1, 2)?)?;
        let available = ModelMoney::try_from(treasury)?;
        let sweep = if kept >= available {
            Cents::ZERO
        } else {
            available.checked_sub(kept)?.try_cents()?
        };
        Ok(TreasuryMoves { refill, sweep })
    }

    /// SOL donated to the treasury: it funds the SOL runway and nothing else.
    pub(crate) fn receive_sol(&mut self, amount: Lamports) -> Result<(), DomainError> {
        if amount.0 < 0 {
            return Err(DomainError::NegativeAmount("sol_donated"));
        }
        self.treasury.sol.balance = overflow(self.treasury.sol.balance.checked_add(amount))?;
        Ok(())
    }

    /// The standby room: max(25,000, cumulative sweeps − cumulative cost subsidies) − standby
    /// outstanding, never below zero (ECONOMY §3.6).
    ///
    /// # Errors
    ///
    /// Overflow in the difference.
    pub fn standby_room(&self) -> Result<Cents, DomainError> {
        let commitment = self.register_amount(self.register().standby_commitment)?;
        let net = overflow(self.treasury.sweeps.checked_sub(self.treasury.subsidies))?;
        let room = overflow(
            commitment
                .max(net)
                .checked_sub(self.custody.advances.standby),
        )?;
        Ok(room.max(Cents::ZERO))
    }

    /// The treasury figures of ECONOMY §10 at the journal head.
    ///
    /// # Errors
    ///
    /// Overflow in a sum, the runway or the ratio.
    pub fn treasury_view(&self) -> Result<TreasuryView, DomainError> {
        let trailing_cost = self.treasury.trailing_cost()?;
        let balance = self.custody.treasury;
        let days =
            i128::from(balance.0) * i128::from(TRAILING_DAYS) / i128::from(self.runway_basis()?.0);
        let days = i64::try_from(days).map_err(|_| DomainError::Overflow)?;
        let income_to_cost = self.income_to_cost(trailing_cost)?;
        let operator_funds_costs = match income_to_cost {
            Some(ratio) => ratio.checked_mul(Ratio::integer(2))? < Ratio::integer(3),
            None => false,
        };
        Ok(TreasuryView {
            balance,
            runway: self.runway()?,
            runway_days: days,
            trailing_cost,
            costs: self.treasury.costs.clone(),
            income_to_cost,
            operator_funds_costs,
            subsidies: self.treasury.subsidies,
            sweeps: self.treasury.sweeps,
            standby_room: self.standby_room()?,
            sol: self.treasury.sol.runway()?,
        })
    }

    /// (C/2)/cost over the trailing window, C at scale 10¹⁸ per cent.
    fn income_to_cost(&self, cost: Cents) -> Result<Option<Ratio>, DomainError> {
        if cost.0 == 0 {
            return Ok(None);
        }
        let accepted = self.inputs.accepted_c(TRAILING_HOURS - 1)?;
        let denominator = overflow((2 * C_SCALE).checked_mul(i128::from(cost.0)))?;
        Ok(Some(Ratio::new(accepted, denominator)?))
    }
}
