//! Published pre-close checkpoint fixtures driven only through public owner commands.
use super::{Backing, Economy, OPERATOR};
use crate::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::{
        events::{CapitalEvent, CapitalKind, EconomicEvent},
        ledger::AccountView,
        ApplyOutcome, Journal,
    },
    units::{AccountId, Cents, Edge, Epoch, SubAtomic, SubCents, Tranche},
};

const ORIGIN: i64 = 1_792_108_800;
const SCALE: u128 = 1_000_000_000_000_000_000;

/// §6 gives a pre-close state, not 400 days of activity. Locally settlement is immediate,
/// so reserve its 310 CHIP payables by subtracting them from the fixture's house cash.
/// A recent B* holds the published 512,000 target through the final hour's model update.
fn close_b_checkpoint() -> (Economy, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(ORIGIN));
    let mut economy = Economy::genesis(clock.clone())
        .unwrap()
        .with_costs(|_| Cents::ZERO);
    let mut state = economy.state().clone();
    state.clock.open_epoch = Epoch(400);
    state.custody.house_cash = Cents(56_212_127);
    state.custody.retained = Cents(4_120_855);
    state.custody.advances.standby = Cents(215_000);
    state.custody.distribution_credits = Cents(3);
    state.custody.holder_carry = SubCents(3 * SCALE);
    // House + queue fund + treasury + the opening deposit + existing holder pool.
    state.custody.external_in = Cents(64_256_130);
    state.model.buffer = crate_money(Cents(51_200_000));
    state.supply.activated = SubAtomic(12_160_000 * SCALE);
    for (account, units) in [(7, 100_000), (8, 12_060_000)] {
        let mut view = AccountView::default();
        view.holding.eligible = Edge(units);
        state.accounts.insert(AccountId(account), view);
    }
    let mut inputs = serde_json::to_value(&state.inputs).unwrap();
    inputs["hours"] = serde_json::json!(9623);
    inputs["smoothing"]["stars"] = serde_json::json!([[9622, 51_200_000]]);
    state.inputs = serde_json::from_value(inputs).unwrap();
    state.clock.last_hour = Some(state.hour_closed(Tranche(9622)).unwrap());
    let mut checkpoint = serde_json::to_value(economy.journal()).unwrap();
    checkpoint["state"] = serde_json::to_value(state).unwrap();
    economy.backing = Backing::Memory(serde_json::from_value(checkpoint).unwrap());
    (economy, clock)
}

#[test]
fn close_b_tick_repays_the_standby_before_the_worked_split_and_claim() {
    let (mut economy, clock) = close_b_checkpoint();
    let mut replayed: Journal = economy.journal().clone();
    let start = economy.log().len();
    clock.set(UnixTime(ORIGIN + 401 * 86_400));
    economy.tick().unwrap();
    let tail = &economy.log()[start..];
    assert_eq!(
        tail.len(),
        3,
        "final hour, actual standby repayment, then split record"
    );
    assert!(matches!(&tail[0].event, EconomicEvent::HourClosed(e)
        if e.hour == Tranche(9623) && e.buffer == crate_money(Cents(51_200_000))));
    assert_eq!(
        tail[1].event,
        EconomicEvent::CapitalEvent(CapitalEvent {
            kind: CapitalKind::StandbyRepay,
            amount: Cents(215_000),
            counterparty: OPERATOR,
        })
    );
    let EconomicEvent::EpochClosed(closed) = tail[2].event else {
        panic!("missing close")
    };
    assert_eq!(closed.epoch, Epoch(400));
    assert_eq!(
        (closed.buffer_target, closed.buffer_achieved, closed.floor),
        (
            crate_money(Cents(51_200_000)),
            Cents(50_938_136),
            Cents(55_058_991)
        )
    );
    assert_eq!(
        (
            closed.distributable,
            closed.treasury_part,
            closed.holder_part,
            closed.retained
        ),
        (
            Cents(938_136),
            Cents(469_068),
            Cents(133_314),
            Cents(335_754)
        )
    );
    assert_eq!(
        (closed.index, closed.carry),
        (10_963_569_078_947_368, SubCents(5_120_000))
    );
    assert_eq!(economy.state().custody.advances.standby, Cents::ZERO);
    assert_eq!(economy.state().custody.house_cash, Cents(55_394_745));
    assert_eq!(economy.state().custody.retained, Cents(4_456_609));
    assert_eq!(economy.state().model.anchor, Cents(55_394_745));
    assert_eq!(economy.edge(AccountId(7)).unwrap().claimable, Cents(1_096));
    economy.claim(AccountId(7), Cents(1_096)).unwrap();
    assert_eq!(
        economy.state().accounts[&AccountId(7)].available,
        Cents(1_096)
    );
    assert_eq!(economy.edge(AccountId(7)).unwrap().claimable, Cents::ZERO);
    let custody = economy.state().custody;
    let available: i64 = economy
        .state()
        .accounts
        .values()
        .map(|view| view.available.0)
        .sum();
    assert_eq!(
        custody.external_in.0 - custody.external_out.0,
        custody.house_cash.0
            + custody.queue_fund.0
            + custody.treasury.0
            + custody.distribution_credits.0
            + available
    );
    for event in &economy.log()[start..] {
        assert!(matches!(
            replayed.apply(event.clone()),
            ApplyOutcome::Applied { .. }
        ));
    }
    assert_eq!(replayed.state(), economy.state());
    assert!(replayed.quarantine().is_empty());
}

fn crate_money(value: Cents) -> crate::economy::wide::ModelMoney {
    crate::economy::wide::ModelMoney::try_from(value).expect("nonnegative model fixture")
}
