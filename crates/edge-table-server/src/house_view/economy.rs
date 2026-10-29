//! The economy adapter: the house view of the local ledger's projected state, read through
//! the ledger's own projections (band, equity, floor, capacity, queue debt, backstop rooms),
//! never recomputed here, `K_min` included (the instance's register, ECONOMY §3.13).
use super::{
    Advances, Band, Buffer, Capacity, CoremineRunway, Custody, HouseView, Limits, PolicyFigures,
    SolRunway, TableLimits, Treasury,
};
use craps_terminal::economy::{
    journal::{events::HouseBand, ledger::LedgerState},
    owner::Economy,
    quote::types::GameId,
    units::Cents,
};
use std::fmt::Display;

/// A figure the ledger could not project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HouseViewError {
    pub figure: &'static str,
    pub reason: String,
}

impl Display for HouseViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "house view {} unavailable: {}", self.figure, self.reason)
    }
}

impl std::error::Error for HouseViewError {}

fn read<T, E: Display>(figure: &'static str, value: Result<T, E>) -> Result<T, HouseViewError> {
    value.map_err(|error| HouseViewError {
        figure,
        reason: error.to_string(),
    })
}

fn cents<E: Display>(figure: &'static str, value: Result<Cents, E>) -> Result<i64, HouseViewError> {
    read(figure, value).map(|cents| cents.0)
}

fn sum(
    figure: &'static str,
    mut values: impl Iterator<Item = Cents>,
) -> Result<i64, HouseViewError> {
    values
        .try_fold(0_i64, |total, value| total.checked_add(value.0))
        .ok_or(HouseViewError {
            figure,
            reason: "overflow".into(),
        })
}

/// The admission rooms of A1–A4.
fn limits(state: &LedgerState, k: i64) -> Result<Limits, HouseViewError> {
    let house_open = cents("house open", state.exposure.open_total())?;
    let tables = GameId::ALL
        .into_iter()
        .map(|game| {
            let hour_accepted = state.exposure.accepted_this_hour(game).0;
            let open = cents("table open", state.exposure.table_open(game))?;
            Ok(TableLimits {
                game: game.ledger_name().into(),
                hour_accepted,
                hour_room: state.exposure.hour_start_capacity.0 / 10 - hour_accepted,
                open,
                open_room: k / 10 - open,
            })
        })
        .collect::<Result<_, HouseViewError>>()?;
    Ok(Limits {
        book_max_profit: k / 50,
        house_open,
        house_room: k - house_open,
        tables,
    })
}

fn custody(state: &LedgerState) -> Result<Custody, HouseViewError> {
    let c = &state.custody;
    let paid = sum("queue paid", state.tranches.values().map(|t| t.paid))?;
    let pulled = sum("queue pulled", state.tranches.values().map(|t| t.claimed))?;
    Ok(Custody {
        external_in: c.external_in.0,
        external_out: c.external_out.0,
        participants_available: sum(
            "participants available",
            state.accounts.values().map(|a| a.available),
        )?,
        participants_locked: sum(
            "participants locked",
            state.accounts.values().map(|a| a.locked),
        )?,
        house_cash: c.house_cash.0,
        treasury: c.treasury.0,
        queue_fund: c.queue_fund.0,
        holder_pool: c.distribution_credits.0,
        queue_paid_unclaimed: paid - pulled,
        queue_debt: cents("queue debt", state.queue_debt())?,
        advances: Advances {
            fund: c.advances.fund.0,
            treasury: c.advances.treasury.0,
            standby: c.advances.standby.0,
            operator_queue: c.advances.operator_queue.0,
        },
        notes_outstanding: sum("notes", state.notes.values().copied())?,
        treasury_spare: cents("treasury spare", state.treasury_spare())?,
        note_room: cents("note room", state.note_facility_left())?,
        standby_room: cents("standby room", state.standby_room())?,
    })
}

/// Both runways from the ledger's treasury view, each copied in its own unit.
fn treasury(state: &LedgerState) -> Result<Treasury, HouseViewError> {
    let view = read("treasury", state.treasury_view())?;
    Ok(Treasury {
        coremine: CoremineRunway {
            balance: view.balance.0,
            runway: view.runway.0,
            runway_days: view.runway_days,
            trailing_cost: view.trailing_cost.0,
        },
        sol: SolRunway {
            balance_lamports: view.sol.balance.0,
            trailing_cost_lamports: view.sol.trailing_cost.0,
            runway_lamports: view.sol.runway.0,
            runway_days: view.sol.runway_days,
        },
    })
}

fn buffer(state: &LedgerState) -> Result<Buffer, HouseViewError> {
    let model = &state.model;
    let wide =
        |figure, money: craps_terminal::economy::wide::ModelMoney| read(figure, money.try_u128());
    Ok(Buffer {
        buffer: wide("buffer", model.buffer)?,
        star: wide("B*", model.star)?,
        target: wide("target", read("target", model.target())?)?,
        pending_decrease: model
            .pending_decrease()
            .map(|star| wide("pending decrease", star))
            .transpose()?,
        donated_floor: model.donated_floor.0,
        achieved: model.achieved.0,
        retained: state.custody.retained.0,
        floor: cents("floor", state.floor())?,
        funded_floor: model.funded_floor.0,
        equity: cents("equity", state.equity())?,
    })
}

fn band(band: HouseBand) -> Band {
    match band {
        HouseBand::Stalled => Band::Stalled,
        HouseBand::Queued => Band::Queued,
        HouseBand::Underwater => Band::Underwater,
        HouseBand::Rebuilding => Band::Rebuilding,
        HouseBand::BuildingBuffer => Band::BuildingBuffer,
        HouseBand::Healthy => Band::Healthy,
    }
}

impl HouseView {
    /// The house view of the economy at its journal head.
    ///
    /// # Errors
    /// A figure the ledger cannot project (overflow in its own arithmetic).
    pub fn from_economy(economy: &Economy) -> Result<Self, HouseViewError> {
        let state = economy.state();
        let k = cents("capacity", state.capacity())?;
        let k_min = cents("K_min", state.minimum_capacity())?;
        Ok(Self {
            as_of: economy.journal().head().map_or(0, |(seq, _)| seq.0),
            band: band(read("band", state.band())?),
            buffer: buffer(state)?,
            capacity: Capacity {
                k,
                k_min,
                hour_start: state.exposure.hour_start_capacity.0,
                anchor: state.model.anchor.0,
            },
            limits: limits(state, k)?,
            custody: custody(state)?,
            treasury: treasury(state)?,
            policy: PolicyFigures {
                kappa: economy.quotes().policy().kappa,
                multiplier_hundredths: state.clock.posted_multiplier.0,
            },
        })
    }
}
