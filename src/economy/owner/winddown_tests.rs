//! Independent §3.9 cent arithmetic, driven by tick/settle/claim on seeded checkpoints.
use super::{Backing, BookRequest, Commitment, Economy, OPERATOR};
use crate::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::{
        events::{CapitalEvent, CapitalKind, EconomicEvent},
        ApplyOutcome, Journal,
    },
    quote::types::{GameId, Leg, QuoteRequest, TableState, Target},
    units::{BookId, Cents, DrawKey, Edge, Epoch, NoteId, SubAtomic, Tranche},
};

const ORIGIN: i64 = 1_792_108_800;
const SCALE: u128 = 1_000_000_000_000_000_000;

fn fixture(cash: i64) -> (Economy, ScriptedClock, BookId) {
    let clock = ScriptedClock::at(UnixTime(ORIGIN));
    let mut economy = Economy::genesis(clock.clone())
        .unwrap()
        .with_costs(|_| Cents::ZERO);
    economy.announce_winddown(Epoch(30)).unwrap();
    let request = QuoteRequest {
        game: GameId::AmericanRoulette,
        legs: vec![Leg::new("Straight", Target::number(1), Cents(100))],
        table: TableState::Stateless,
    };
    let book = BookRequest {
        account: economy.player(),
        quote: economy.quotes().quote(&request).unwrap(),
        request,
        draw_key: DrawKey::new("winddown:pending").unwrap(),
        run: None,
    };
    let Commitment::Accepted(id) = economy.commit_forced(book).unwrap() else {
        panic!("fixture refused");
    };
    let mut state = economy.state().clone();
    for (kind, cents) in [
        (CapitalKind::NoteDeposit { note: NoteId(1) }, 5_000),
        (CapitalKind::FundLend, 4_000),
        (CapitalKind::TreasuryAdvance, 3_000),
        (CapitalKind::StandbyLend, 2_000),
        (CapitalKind::OperatorQueueAdvance, 1_000),
    ] {
        state
            .apply(&EconomicEvent::CapitalEvent(CapitalEvent {
                kind,
                amount: Cents(cents),
                counterparty: OPERATOR,
            }))
            .unwrap();
    }
    state.clock.open_epoch = Epoch(29);
    state.books.get_mut(&id).unwrap().epoch = Epoch(29);
    state.model.donated_floor = Cents(10_000);
    state.model.achieved = Cents(15_000);
    state.custody.retained = Cents(1_000);
    state.custody.house_cash = Cents(cash);
    state.supply.activated = SubAtomic(100 * SCALE);
    let player = state.accounts.get_mut(&economy.player()).unwrap();
    player.holding.eligible = Edge(100);
    player.issued = Edge(100);
    player.accumulator = SubAtomic(100 * SCALE);
    let mut inputs = serde_json::to_value(&state.inputs).unwrap();
    inputs["hours"] = serde_json::json!(719);
    state.inputs = serde_json::from_value(inputs).unwrap();
    state.clock.last_hour = Some(state.hour_closed(Tranche(718)).unwrap());
    let held: i64 = state
        .accounts
        .values()
        .map(|a| a.available.0 + a.locked.0)
        .sum();
    state.custody.external_in = Cents(
        held + state.custody.house_cash.0
            + state.custody.queue_fund.0
            + state.custody.treasury.0
            + state.custody.external_out.0,
    );
    let mut checkpoint = serde_json::to_value(economy.journal()).unwrap();
    checkpoint["state"] = serde_json::to_value(state).unwrap();
    economy.backing = Backing::Memory(serde_json::from_value(checkpoint).unwrap());
    (economy, clock, id)
}

fn repayments(log: &[crate::economy::journal::events::Envelope]) -> Vec<(CapitalKind, Cents)> {
    log.iter()
        .filter_map(|e| {
            if let EconomicEvent::CapitalEvent(e) = &e.event {
                Some((e.kind, e.amount))
            } else {
                None
            }
        })
        .collect()
}

fn conserved(economy: &Economy) {
    let state = economy.state();
    let c = state.custody;
    let accounts: i64 = state
        .accounts
        .values()
        .map(|a| a.available.0 + a.locked.0)
        .sum();
    assert_eq!(
        c.external_in.0 - c.external_out.0,
        accounts + c.house_cash.0 + c.queue_fund.0 + c.treasury.0 + c.distribution_credits.0
    );
    state.holder_pool().unwrap();
}

#[test]
fn winddown_tick_reserves_open_profit_repays_every_class_then_pays_undiluted_holders() {
    let (mut economy, clock, id) = fixture(30_000);
    let mut replay: Journal = economy.journal().clone();
    let start = economy.log().len();
    clock.set(UnixTime(ORIGIN + 30 * 86_400));
    economy.tick().unwrap();
    assert_eq!(
        repayments(&economy.log()[start..]),
        vec![
            (CapitalKind::NoteRepay { note: NoteId(1) }, Cents(5_000)),
            (CapitalKind::FundRepay, Cents(4_000)),
            (CapitalKind::TreasuryRepay, Cents(3_000)),
            (CapitalKind::StandbyRepay, Cents(2_000)),
            (CapitalKind::OperatorQueueRepay, Cents(1_000))
        ]
    );
    let state = economy.state();
    assert_eq!(state.winddown_reserve().unwrap(), Cents(3_500));
    assert_eq!(state.custody.house_cash, Cents(3_500));
    assert_eq!(state.winddown.donor_paid, Cents(10_000));
    assert_eq!(state.custody.retained, Cents::ZERO);
    assert_eq!(state.custody.distribution_credits, Cents(250));
    assert_eq!(state.custody.queue_fund, Cents::ZERO);
    assert_eq!(
        economy.edge(economy.player()).unwrap().claimable,
        Cents(250)
    );
    conserved(&economy);
    economy.claim(economy.player(), Cents(250)).unwrap();
    economy.settle(id, Cents(3_600)).unwrap();
    assert_eq!(economy.state().queue_debt().unwrap(), Cents::ZERO);
    assert_eq!(economy.state().custody.house_cash, Cents::ZERO);
    clock.set(UnixTime(ORIGIN + 31 * 86_400));
    economy.tick().unwrap();
    assert_eq!(economy.state().model.achieved, Cents(15_000));
    assert_eq!(economy.state().winddown.donor_paid, Cents(10_000));
    conserved(&economy);
    for envelope in &economy.log()[start..] {
        assert!(matches!(
            replay.apply(envelope.clone()),
            ApplyOutcome::Applied { .. }
        ));
    }
    assert_eq!(replay.state(), economy.state());
}

#[test]
fn a_cash_shortfall_cannot_spend_open_profit_or_skip_senior_principal() {
    let (mut economy, clock, id) = fixture(10_000);
    let start = economy.log().len();
    clock.set(UnixTime(ORIGIN + 30 * 86_400));
    economy.tick().unwrap();
    assert_eq!(
        repayments(&economy.log()[start..]),
        vec![
            (CapitalKind::NoteRepay { note: NoteId(1) }, Cents(5_000)),
            (CapitalKind::FundRepay, Cents(1_500))
        ]
    );
    assert_eq!(economy.state().custody.house_cash, Cents(3_500));
    assert_eq!(economy.state().winddown.donor_paid, Cents::ZERO);
    assert_eq!(economy.state().custody.queue_fund, Cents(5_997_500));
    let before = economy.state().clone();
    let mut replay: Journal = economy.journal().clone();
    let bad = EconomicEvent::CapitalEvent(CapitalEvent {
        kind: CapitalKind::StandbyRepay,
        amount: Cents(1),
        counterparty: OPERATOR,
    });
    let envelope = replay
        .writer()
        .emit(
            crate::economy::units::EventId::new("steal-reserve").unwrap(),
            bad,
        )
        .unwrap();
    assert!(matches!(
        replay.apply(envelope),
        ApplyOutcome::Quarantined(_)
    ));
    assert_eq!(replay.state(), &before);
    economy.settle(id, Cents::ZERO).unwrap();
    assert_eq!(economy.state().custody.house_cash, Cents::ZERO);
    assert_eq!(economy.state().custody.advances.fund, Cents::ZERO);
    assert_eq!(economy.state().custody.advances.treasury, Cents(1_900));
    assert_eq!(economy.state().custody.advances.standby, Cents(2_000));
    assert_eq!(
        economy.state().custody.advances.operator_queue,
        Cents(1_000)
    );
    assert_eq!(economy.state().winddown.donor_paid, Cents::ZERO);
    conserved(&economy);
}

#[test]
fn every_winddown_close_prefix_recovers_the_same_reserved_balances_without_repeating_payouts() {
    let (mut source, clock, _) = fixture(30_000);
    let initial = source.journal().clone();
    let start = source.log().len();
    clock.set(UnixTime(ORIGIN + 30 * 86_400));
    source.tick().unwrap();
    let tail = &source.log()[start..];
    for cut in 0..=tail.len() {
        let mut prefix = initial.clone();
        for event in tail.iter().take(cut) {
            assert!(matches!(
                prefix.apply(event.clone()),
                ApplyOutcome::Applied { .. }
            ));
        }
        let mut restored = Economy::start(
            Backing::Memory(prefix),
            Box::new(clock.clone()),
            crate::economy::quote::QuoteService::embedded(
                crate::economy::quote::policy::Policy::edge1(
                    crate::economy::quote::policy::Profile::Testnet,
                ),
            )
            .unwrap(),
            source.history().unwrap()[..start + cut].to_vec(),
        )
        .unwrap()
        .with_costs(|_| Cents::ZERO);
        restored.tick().unwrap();
        assert_eq!(
            restored.state(),
            source.state(),
            "interrupted after {cut} events"
        );
        let paid = restored.state().custody.external_out;
        restored.tick().unwrap();
        assert_eq!(restored.state().custody.external_out, paid);
    }
}

#[test]
fn buffer_gains_and_released_unused_reserve_never_increase_the_donor_cap() {
    // An ordinary holder claim remains callable during wind-down's permanent admission halt.
    let (mut economy, clock, id) = fixture(40_000);
    clock.set(UnixTime(ORIGIN + 30 * 86_400));
    economy.tick().unwrap();
    assert_eq!(economy.state().winddown.donor_paid, Cents(10_000));
    assert_eq!(
        economy.edge(economy.player()).unwrap().claimable,
        Cents(5_250)
    );
    economy.claim(economy.player(), Cents(5_250)).unwrap();
    economy.settle(id, Cents::ZERO).unwrap();
    assert_eq!(economy.state().winddown.donor_paid, Cents(10_000));
    // Released unused book reserve and the losing stake are treasury remainder, never extra K0.
    assert_eq!(economy.state().custody.house_cash, Cents::ZERO);
    assert_eq!(economy.state().model.achieved, Cents(15_000));
    conserved(&economy);
}

#[test]
fn completion_pays_the_last_operating_hour_then_sweeps_without_spending_player_rights() {
    let (economy, clock, id) = fixture(30_000);
    let mut economy = economy.with_costs(|_| Cents(150));
    clock.set(UnixTime(ORIGIN + 30 * 86_400));
    economy.tick().unwrap();
    let treasury_at_finalization = economy.state().custody.treasury;
    let sweeps = economy.state().treasury.sweeps;
    clock.set(UnixTime(ORIGIN + 722 * 3_600));
    economy.tick().unwrap();
    assert_eq!(
        economy.state().treasury.sweeps,
        sweeps,
        "open book prevents sweep"
    );
    assert_eq!(
        economy.state().custody.treasury,
        Cents(treasury_at_finalization.0 - 300)
    );
    economy.settle(id, Cents(3_600)).unwrap();
    let before_completion = economy.journal().clone();
    let start = economy.log().len();
    let treasury_before_last_hour = economy.state().custody.treasury;
    let available = economy.state().accounts[&economy.player()].available;
    let claimable = economy.edge(economy.player()).unwrap().claimable;
    assert_eq!(claimable, Cents(250));
    clock.set(UnixTime(ORIGIN + 723 * 3_600));
    economy.tick().unwrap();
    let tail = &economy.log()[start..];
    let cost = tail
        .iter()
        .position(|e| matches!(e.event, EconomicEvent::CostPaid(_)))
        .unwrap();
    let sweep = tail
        .iter()
        .position(|e| matches!(e.event, EconomicEvent::Swept(_)))
        .expect("final residual sweep");
    assert!(cost < sweep);
    let expected_sweep = Cents(treasury_before_last_hour.0 - 150);
    assert!(matches!(&tail[sweep].event, EconomicEvent::Swept(e) if e.amount == expected_sweep));
    assert_eq!(economy.state().custody.treasury, Cents::ZERO);
    assert_eq!(
        economy.state().accounts[&economy.player()].available,
        available
    );
    assert_eq!(economy.edge(economy.player()).unwrap().claimable, claimable);
    assert_eq!(economy.state().custody.distribution_credits, Cents(250));
    // Every marker/sweep crash gap recovers the identical final custody.
    let marker = tail
        .iter()
        .position(|e| e.event.kind() == "wind_down_completed")
        .unwrap();
    for cut in marker..=tail.len() {
        let mut prefix = before_completion.clone();
        for event in tail.iter().take(cut) {
            assert!(matches!(
                prefix.apply(event.clone()),
                ApplyOutcome::Applied { .. }
            ));
        }
        let mut restored = Economy::start(
            Backing::Memory(prefix),
            Box::new(clock.clone()),
            crate::economy::quote::QuoteService::embedded(
                crate::economy::quote::policy::Policy::edge1(
                    crate::economy::quote::policy::Profile::Testnet,
                ),
            )
            .unwrap(),
            economy.history().unwrap()[..start + cut].to_vec(),
        )
        .unwrap()
        .with_costs(|_| Cents(150));
        restored.tick().unwrap();
        assert_eq!(restored.state(), economy.state(), "completion cut {cut}");
    }
    economy.claim(economy.player(), Cents(250)).unwrap();
    let costs = economy.state().treasury.clone();
    let paid = economy.state().custody.external_out;
    clock.set(UnixTime(ORIGIN + 747 * 3_600));
    economy.tick().unwrap();
    assert_eq!(economy.state().treasury.costs, costs.costs);
    assert_eq!(economy.state().treasury.sweeps, costs.sweeps);
    assert_eq!(economy.state().treasury.subsidies, costs.subsidies);
    assert_eq!(economy.state().custody.external_out, paid);
    assert_eq!(economy.state().model.achieved, Cents(15_000));
    assert!(economy.resume_admission().is_err());
    assert!(
        economy.state().halts.faults.is_empty(),
        "invalid control is not an owner fault"
    );
    conserved(&economy);
}

#[test]
fn no_open_books_complete_at_the_financial_boundary_after_its_cost() {
    let (economy, clock, id) = fixture(30_000);
    let mut economy = economy.with_costs(|_| Cents(150));
    clock.set(UnixTime(ORIGIN + 719 * 3_600));
    economy.settle(id, Cents::ZERO).unwrap();
    let start = economy.log().len();
    clock.set(UnixTime(ORIGIN + 720 * 3_600));
    economy.tick().unwrap();
    let tail = &economy.log()[start..];
    assert!(tail
        .iter()
        .any(|e| matches!(e.event, EconomicEvent::CostPaid(_))));
    assert!(tail.iter().any(|e| e.event.kind() == "wind_down_completed"));
    assert_eq!(economy.state().custody.treasury, Cents::ZERO);
    let before = economy.state().custody.external_out;
    clock.set(UnixTime(ORIGIN + 744 * 3_600));
    economy.tick().unwrap();
    assert_eq!(economy.state().custody.external_out, before);
    conserved(&economy);
}

#[test]
fn interrupted_winddown_settlement_recovers_finalization_before_lender_and_donor_payments() {
    let (mut source, clock, id) = fixture(10_000);
    clock.set(UnixTime(ORIGIN + 720 * 3_600));
    source.tick().unwrap();
    let initial = source.journal().clone();
    let start = source.log().len();
    source.settle(id, Cents::ZERO).unwrap();
    let tail = &source.log()[start..];
    for cut in 0..=tail.len() {
        let mut prefix = initial.clone();
        for event in tail.iter().take(cut) {
            assert!(matches!(
                prefix.apply(event.clone()),
                ApplyOutcome::Applied { .. }
            ));
        }
        if cut == 0 {
            continue;
        } // No durable outcome exists to recover yet.
        let mut restored = Economy::start(
            Backing::Memory(prefix),
            Box::new(clock.clone()),
            crate::economy::quote::QuoteService::embedded(
                crate::economy::quote::policy::Policy::edge1(
                    crate::economy::quote::policy::Profile::Testnet,
                ),
            )
            .unwrap(),
            source.history().unwrap()[..start + cut].to_vec(),
        )
        .unwrap()
        .with_costs(|_| Cents::ZERO);
        restored.tick().unwrap();
        assert_eq!(restored.state(), source.state(), "settlement cut {cut}");
    }
}

fn rejects(economy: &Economy, event: EconomicEvent) {
    let mut journal = economy.journal().clone();
    let before = journal.state().clone();
    let envelope = journal
        .writer()
        .emit(
            crate::economy::units::EventId::new("forged-winddown").unwrap(),
            event,
        )
        .unwrap();
    assert!(matches!(
        journal.apply(envelope),
        ApplyOutcome::Quarantined(_)
    ));
    assert_eq!(journal.state(), &before);
}

#[test]
fn replay_cannot_complete_early_sweep_open_reserves_or_restart_modeled_costs() {
    use crate::economy::journal::{
        events::{CostPaid, Currency, Payer, Swept},
        winddown::WindDownCompleted,
    };
    let (mut economy, clock, id) = fixture(30_000);
    clock.set(UnixTime(ORIGIN + 720 * 3_600));
    economy.tick().unwrap();
    rejects(&economy, EconomicEvent::Swept(Swept { amount: Cents(1) }));
    rejects(
        &economy,
        EconomicEvent::WindDownCompleted(WindDownCompleted {
            hour: Tranche(720),
            treasury: economy.state().custody.treasury,
        }),
    );
    economy.void(id).unwrap();
    // Even a void must pay the current operating hour before ending the stream.
    rejects(
        &economy,
        EconomicEvent::WindDownCompleted(WindDownCompleted {
            hour: Tranche(720),
            treasury: economy.state().custody.treasury,
        }),
    );
    clock.set(UnixTime(ORIGIN + 721 * 3_600));
    economy.tick().unwrap();
    assert_eq!(economy.state().winddown.completed, Some(Tranche(721)));
    rejects(
        &economy,
        EconomicEvent::CostPaid(CostPaid {
            component: "modelled".into(),
            amount: 1,
            currency: Currency::Chips,
            payer: Payer::Operator,
            modelled: true,
        }),
    );
    rejects(
        &economy,
        EconomicEvent::WindDownCompleted(WindDownCompleted {
            hour: Tranche(721),
            treasury: Cents::ZERO,
        }),
    );
    conserved(&economy);
}
