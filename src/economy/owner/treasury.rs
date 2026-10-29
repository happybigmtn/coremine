//! The treasury's hour-end steps (ECONOMY §3.12 "Order of use", §11 hour end steps 2 and 6;
//! D12, D15, D26): the treasury pays the hour's costs, the operator pays any shortfall as a
//! cost subsidy, and at a healthy hour the treasury refills the queue fund and sweeps its
//! surplus to the operator. House cash never pays a cost (§12 invariant 10).
use crate::economy::{
    journal::{
        events::{CapitalEvent, CapitalKind, CostPaid, Currency, EconomicEvent, Payer, Swept},
        ledger::DomainError,
    },
    owner::{Economy, EconomyError, OPERATOR},
    register::EDGE1_REGISTER,
    units::{Cents, Tranche},
};

/// EDGE-1's modelled cost: the forecast 1.5 CHIP an hour (36 CHIP a day, §13). An instance
/// pays its own register's forecast cost.
pub const MODELLED_COST_PER_HOUR: Cents = Cents(EDGE1_REGISTER.forecast_cost_per_hour);
/// The component name of the local profile's cost stream.
pub const MODELLED_COMPONENT: &str = "modelled";

/// The CHIPS cost of each hour, in declared atomics: the modelled stream, or any stream
/// a test or agent run injects with [`Economy::with_costs`].
pub(super) type CostStream = Box<dyn Fn(Tranche) -> Cents + Send>;

/// The checked denomination-specific default cost every hour.
pub(super) fn modelled_stream(hourly_cost: Cents) -> CostStream {
    Box::new(move |_| hourly_cost)
}

fn modelled_cost(amount: Cents, payer: Payer) -> EconomicEvent {
    EconomicEvent::CostPaid(CostPaid {
        component: MODELLED_COMPONENT.to_owned(),
        amount: amount.0,
        currency: Currency::Chips,
        payer,
        modelled: true,
    })
}

fn modelled_payment(event: &EconomicEvent) -> Option<&CostPaid> {
    let EconomicEvent::CostPaid(cost) = event else {
        return None;
    };
    (cost.modelled && cost.currency == Currency::Chips && cost.component == MODELLED_COMPONENT)
        .then_some(cost)
}

impl Economy {
    /// Already recorded steps of the unfinished hour's modelled cost payment.
    /// Subsidy capital and its cost receipt are separate durable events.
    fn modelled_cost_progress(&self) -> Result<(Cents, Cents), EconomyError> {
        let mut paid = Cents::ZERO;
        let mut operator_paid = Cents::ZERO;
        let mut subsidized = Cents::ZERO;
        for envelope in self.history()?.iter().rev() {
            if matches!(envelope.event, EconomicEvent::HourClosed(_)) {
                break;
            }
            if let Some(cost) = modelled_payment(&envelope.event) {
                let amount = Cents(cost.amount);
                paid = paid.checked_add(amount).ok_or(DomainError::Overflow)?;
                if cost.payer == Payer::Operator {
                    operator_paid = operator_paid
                        .checked_add(amount)
                        .ok_or(DomainError::Overflow)?;
                }
            }
            if let EconomicEvent::CapitalEvent(CapitalEvent {
                kind: CapitalKind::OperatorCostSubsidy,
                amount,
                ..
            }) = envelope.event
            {
                subsidized = subsidized
                    .checked_add(amount)
                    .ok_or(DomainError::Overflow)?;
            }
        }
        let unspent = subsidized
            .checked_sub(operator_paid)
            .filter(|amount| amount.0 >= 0)
            .ok_or(DomainError::Policy(
                "modelled operator cost lacks its subsidy",
            ))?;
        Ok((paid, unspent))
    }

    /// Replaces the hour-end cost stream (D26): `stream(h)` is the CHIPS cost of hour h, in
    /// declared atomic units, which may be zero. The stream is never rescaled.
    /// Boundaries already journaled are not recharged.
    #[must_use]
    pub fn with_costs(mut self, stream: impl Fn(Tranche) -> Cents + Send + 'static) -> Self {
        self.costs = Box::new(stream);
        self
    }

    /// Hour end step 2: the treasury pays what it can of the hour's cost; the operator pays
    /// the shortfall under its cost commitment, recorded as a cost subsidy (§3.12).
    pub(super) fn pay_costs(&mut self, hour: Tranche) -> Result<(), EconomyError> {
        if self.state().winddown.completed.is_some() {
            return Ok(());
        }
        let cost = (self.costs)(hour);
        if cost.0 < 0 {
            return Err(EconomyError::NegativeCost { hour, cost });
        }
        let (paid, unspent_subsidy) = self.modelled_cost_progress()?;
        let remaining = cost
            .checked_sub(paid)
            .filter(|amount| amount.0 >= 0)
            .ok_or(DomainError::Policy(
                "recorded hour costs exceed the modelled stream",
            ))?;
        let treasury_need = remaining
            .checked_sub(unspent_subsidy)
            .filter(|amount| amount.0 >= 0)
            .ok_or(DomainError::Policy(
                "recorded operator subsidy exceeds the modelled stream",
            ))?;
        let from_treasury = treasury_need.min(self.state().custody.treasury);
        let shortfall = remaining
            .checked_sub(from_treasury)
            .ok_or(DomainError::Overflow)?;
        if from_treasury.0 > 0 {
            self.emit(modelled_cost(from_treasury, Payer::Treasury))?;
        }
        if shortfall.0 > 0 {
            let new_subsidy = shortfall
                .checked_sub(unspent_subsidy)
                .ok_or(DomainError::Overflow)?;
            if new_subsidy.0 > 0 {
                self.emit(EconomicEvent::CapitalEvent(CapitalEvent {
                    kind: CapitalKind::OperatorCostSubsidy,
                    amount: new_subsidy,
                    counterparty: OPERATOR,
                }))?;
            }
            self.emit(modelled_cost(shortfall, Payer::Operator))?;
        }
        Ok(())
    }

    /// Hour end step 6: at a healthy hour, refill the queue fund from the treasury spare,
    /// then sweep the treasury above runway + ⌈B/2⌉ to the operator (§3.12).
    pub(super) fn refill_and_sweep(&mut self, hour: Tranche) -> Result<(), EconomyError> {
        let moves = self.state().treasury_moves(hour)?;
        if moves.refill.0 > 0 {
            self.emit(EconomicEvent::CapitalEvent(CapitalEvent {
                kind: CapitalKind::FundRefill,
                amount: moves.refill,
                counterparty: OPERATOR,
            }))?;
        }
        if moves.sweep.0 > 0 {
            self.emit(EconomicEvent::Swept(Swept {
                amount: moves.sweep,
            }))?;
        }
        Ok(())
    }
}
