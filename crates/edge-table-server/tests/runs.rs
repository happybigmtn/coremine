//! Committed Runs (CM-50; spec "The Run composer and committed Runs", ADRs 0005, 0006, 0011,
//! 0018): a flat Run of one book priced through the backend's Run quote and played round by
//! round through its Run session, at the session's Playback Rate, by the one Run executor
//! above the backend seam.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    quote::types::QuoteRequest,
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        Admissibility, LedgerBackend, Lifecycle, RunRoundStep,
    },
    game::{GameCommand, GameRegistry, OpenContext},
};

const START: UnixTime = UnixTime(1_792_000_000);

fn ledger(seed: u8) -> LocalLedger {
    LocalLedger::development(ScriptedClock::at(START), [seed; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"))
}

/// The American Roulette book of `stake` atomic units on each of `targets`.
fn book(chip: i64, targets: &[&str]) -> QuoteRequest {
    let mut table = GameRegistry::standard()
        .open("american-roulette")
        .unwrap_or_else(|e| unreachable!("american roulette: {e:?}"));
    let unit = edge_table_server::protocol::Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    };
    table.open(OpenContext {
        spendable: 100_000_000,
        backend: "local".into(),
        unit,
        seat: None,
    });
    table
        .command(&GameCommand::SelectChip { value: chip })
        .unwrap_or_else(|e| unreachable!("chip: {e:?}"));
    for target in targets {
        table
            .command(&GameCommand::Place {
                target: (*target).into(),
                chips: 1,
            })
            .unwrap_or_else(|e| unreachable!("place {target}: {e:?}"));
    }
    table
        .quote_request()
        .unwrap_or_else(|e| unreachable!("request: {e:?}"))
}

#[test]
fn a_flat_runs_expected_cost_is_exactly_n_times_one_rounds() {
    let backend = ledger(1);
    // 1.00 on red: C = 2/38 of the stake, 100/19 atomic units (the house's 2 pockets of 38).
    let run = backend
        .quote_run(DEVELOPMENT, &book(100, &["red"]), 10)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    assert_eq!(run.rounds, 10);
    assert_eq!(run.stake, 100);
    assert_eq!(run.total_stake, 1_000);
    assert_eq!(run.expected_cost, "1000/19");
    assert_eq!(run.admissibility, Admissibility::Ok);
}

#[test]
fn a_played_runs_edge_is_the_sum_of_its_rounds_credits() {
    let mut backend = ledger(2);
    let request = book(100, &["red", "straight-17"]);
    let quoted = backend
        .quote_run(DEVELOPMENT, &request, 5)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    let started = backend
        .start_run(DEVELOPMENT, &request, 5)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"))
        .unwrap_or_else(|r| unreachable!("refused: {r:?}"));
    assert_eq!(started.reserved, quoted.worst_outlay);
    let mut credits = Vec::new();
    loop {
        match backend
            .run_round(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("run_round: {e}"))
        {
            RunRoundStep::Played { index, lifecycle } => {
                assert_eq!(usize::try_from(index).ok(), Some(credits.len() + 1));
                for step in lifecycle {
                    if let Lifecycle::Accepted { credit, run, .. } = step {
                        assert!(run.is_some(), "a Run round carries its Run reference");
                        credits.push(credit);
                    }
                }
            }
            RunRoundStep::Complete => break,
            RunRoundStep::Stopped { refusal, .. } => unreachable!("stopped: {refusal:?}"),
        }
    }
    assert_eq!(credits.len(), 5);
    let sum = credits
        .iter()
        .map(|c| {
            let (n, d) = c.split_once('/').unwrap_or((c, "1"));
            (
                n.parse::<i128>().unwrap_or_default(),
                d.parse::<i128>().unwrap_or(1),
            )
        })
        .fold((0_i128, 1_i128), |(an, ad), (n, d)| {
            (an * d + n * ad, ad * d)
        });
    let (qn, qd) = quoted
        .credit
        .split_once('/')
        .unwrap_or((&quoted.credit, "1"));
    let (qn, qd): (i128, i128) = (qn.parse().unwrap_or_default(), qd.parse().unwrap_or(1));
    assert_eq!(
        sum.0 * qd,
        qn * sum.1,
        "Σ credits {sum:?} = Run credit {qn}/{qd}"
    );
    assert_eq!(backend.run_reserved(DEVELOPMENT), 0);
}

/// The ledger's journal and every wallet movement, to show a refusal wrote nothing.
fn written(backend: &LocalLedger) -> (usize, usize) {
    (
        backend.journal().len(),
        backend.wallet_handle().entries().len(),
    )
}

fn refusal_of(
    view: &edge_table_server::backend::RunQuoteView,
) -> edge_table_server::backend::BackendRefusal {
    match &view.admissibility {
        Admissibility::Refused(refusal) => refusal.clone(),
        Admissibility::Ok => unreachable!("expected a refusal, got {view:?}"),
    }
}

#[test]
fn a_run_the_funds_cannot_carry_is_refused_naming_the_balance_and_writes_nothing() {
    let mut backend = ledger(3);
    let available = match backend.account(DEVELOPMENT, edge_table_server::backend::AccountOp::Read)
    {
        Ok(Ok(view)) => view.available,
        other => unreachable!("account: {other:?}"),
    };
    // 50.00 a round for 100 rounds is far more than the opening balance.
    let request = book(10_000, &["red"]);
    let before = written(&backend);
    let quoted = backend
        .quote_run(DEVELOPMENT, &request, 100)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    let refusal = refusal_of(&quoted);
    assert_eq!(refusal.rule, "insufficient_balance");
    assert_eq!(refusal.live_limit, Some(available));
    let started = backend
        .start_run(DEVELOPMENT, &request, 100)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"));
    assert_eq!(
        started.map_err(|r| r.rule),
        Err("insufficient_balance".to_owned())
    );
    assert_eq!(written(&backend), before);
    assert_eq!(backend.run_reserved(DEVELOPMENT), 0);
}

#[test]
fn a_run_past_the_hours_a2_room_is_refused_naming_the_room_and_writes_nothing() {
    use edge_table_server::backend::{local::MINED_OPENING, AccountOp, IdentityId};
    let mut root = ledger(4);
    let mut dev = root
        .seat_for(DEVELOPMENT)
        .unwrap_or_else(|e| unreachable!("seat: {e}"));
    let _ = dev.account(
        DEVELOPMENT,
        AccountOp::Deposit {
            amount: MINED_OPENING,
        },
    );
    // Other identities' open Runs take A2's room this hour (each fits its own funds), until
    // the development identity's Run no longer fits what is left.
    let mine = book(2_500, &["straight-17"]);
    let mut others = Vec::new();
    let refusal = loop {
        let quoted = dev
            .quote_run(DEVELOPMENT, &mine, 60)
            .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
        if let Admissibility::Refused(refusal) = quoted.admissibility {
            break refusal;
        }
        assert!(others.len() < 40, "A2 never bound");
        let id = IdentityId(100 + u32::try_from(others.len()).unwrap_or(0));
        let mut seat = root
            .seat_for(id)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let _ = seat.account(
            id,
            AccountOp::Deposit {
                amount: MINED_OPENING,
            },
        );
        let started = seat
            .start_run(id, &mine, 60)
            .unwrap_or_else(|e| unreachable!("start_run: {e}"));
        assert!(started.is_ok() || !others.is_empty(), "{started:?}");
        others.push(seat);
    };
    assert_eq!(refusal.rule, "A2", "{refusal:?}");
    let room = refusal
        .live_limit
        .unwrap_or_else(|| unreachable!("A2 names its room"));
    assert!((0..60 * 2_500 * 35).contains(&room), "room {room}");
    let before = written(&dev);
    let started = dev
        .start_run(DEVELOPMENT, &mine, 60)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"));
    assert_eq!(
        started.map_err(|r| (r.rule, r.live_limit)),
        Err(("A2".to_owned(), Some(room)))
    );
    assert_eq!(written(&dev), before);
    assert_eq!(dev.run_reserved(DEVELOPMENT), 0);
}

/// D130 (CR-04 adopted with changes): the local ledger is an EDGE-2 instance, whose policy
/// commits a flat, stop-free Run of up to 10,000 rounds. Exactly at the ceiling the Run is
/// quoted and started; one round more is refused naming the ceiling, and writes nothing.
#[test]
fn the_committed_ceiling_is_d130s_as_far_as_the_economys_run_session_accepts() {
    let mut backend = ledger(6);
    assert_eq!(backend.run_ceiling(), 10_000);
    // 0.10 on red for 10,000 rounds: the development identity's whole 1,000.00.
    let request = book(10, &["red"]);
    let at = backend
        .quote_run(DEVELOPMENT, &request, 10_000)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    assert_eq!(
        at.admissibility,
        Admissibility::Ok,
        "exactly at the ceiling"
    );
    assert_eq!((at.total_stake, at.worst_outlay), (100_000, 100_000));
    assert_eq!(at.expected_cost, "100000/19", "N·C exactly");
    let above = backend
        .quote_run(DEVELOPMENT, &request, 10_001)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    let refusal = refusal_of(&above);
    assert_eq!(refusal.rule, "run_length");
    assert_eq!(refusal.live_limit, Some(10_000));
    let before = written(&backend);
    let started = backend
        .start_run(DEVELOPMENT, &request, 10_001)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"));
    assert_eq!(started.map_err(|r| r.rule), Err("run_length".to_owned()));
    assert_eq!(written(&backend), before);
    assert_eq!(backend.run_reserved(DEVELOPMENT), 0);
    let started = backend
        .start_run(DEVELOPMENT, &request, 10_000)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"))
        .unwrap_or_else(|r| unreachable!("refused at the ceiling: {r:?}"));
    assert_eq!(started.reserved, 100_000);
    assert_eq!(written(&backend), before, "starting writes no event");
    assert_eq!(
        backend
            .stop_run(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("stop_run: {e}")),
        Some(1),
        "stopped before round 1"
    );
    assert_eq!(backend.run_reserved(DEVELOPMENT), 0);
}

/// D130's measured resources: a Run whose priced rounds would retain more than the economy's
/// fixed budget is refused `quote_overflow`, naming the longest Run of that book that fits as
/// its live room, before funds are checked, and writes nothing.
#[test]
fn a_long_run_over_the_priced_state_budget_is_quote_overflow_naming_the_longest_that_fits() {
    let mut backend = ledger(7);
    let targets = [
        "straight-1",
        "straight-2",
        "straight-3",
        "straight-4",
        "straight-5",
        "straight-6",
        "straight-7",
        "straight-8",
        "straight-9",
        "straight-10",
        "straight-11",
    ];
    // Eleven legs: 9,090 rounds retain 99,990 priced legs of the 100,000 budget.
    let request = book(10, &targets);
    let before = written(&backend);
    let quoted = backend
        .quote_run(DEVELOPMENT, &request, 10_000)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    let refusal = refusal_of(&quoted);
    assert_eq!(
        (refusal.rule.as_str(), refusal.live_limit),
        ("quote_overflow", Some(9_090))
    );
    let started = backend
        .start_run(DEVELOPMENT, &request, 10_000)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"));
    assert_eq!(
        started.map_err(|r| (r.rule, r.live_limit)),
        Err(("quote_overflow".to_owned(), Some(9_090)))
    );
    assert_eq!(written(&backend), before);
    assert_eq!(backend.run_reserved(DEVELOPMENT), 0);
}

/// Funded admission and A2 at D130's ceiling: a ×10,000 Run the funds cannot carry is refused
/// naming the available balance, and one whose Σ max profit passes A2's room this hour is
/// refused naming the room; neither writes anything.
#[test]
fn a_x10000_run_is_still_subject_to_funds_and_to_a2_and_a_refusal_writes_nothing() {
    let mut backend = ledger(8);
    let before = written(&backend);
    // 0.50 on red for 10,000 rounds is 5,000.00, five times the identity's 1,000.00.
    let funds = backend
        .quote_run(DEVELOPMENT, &book(50, &["red"]), 10_000)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    let refusal = refusal_of(&funds);
    assert_eq!(
        (refusal.rule.as_str(), refusal.live_limit),
        ("insufficient_balance", Some(100_000))
    );
    // 0.10 straight up for 10,000 rounds: 1,000.00 of outlay, but 35,000.00 of Σ max profit.
    let a2 = backend
        .quote_run(DEVELOPMENT, &book(10, &["straight-17"]), 10_000)
        .unwrap_or_else(|e| unreachable!("quote_run: {e}"));
    let refusal = refusal_of(&a2);
    assert_eq!(refusal.rule, "A2", "{refusal:?}");
    let room = refusal
        .live_limit
        .unwrap_or_else(|| unreachable!("A2 names its room"));
    assert!((0..3_500_000).contains(&room), "room {room}");
    let started = backend
        .start_run(DEVELOPMENT, &book(10, &["straight-17"]), 10_000)
        .unwrap_or_else(|e| unreachable!("start_run: {e}"));
    assert_eq!(
        started.map_err(|r| (r.rule, r.live_limit)),
        Err(("A2".to_owned(), Some(room)))
    );
    assert_eq!(written(&backend), before);
    assert_eq!(backend.run_reserved(DEVELOPMENT), 0);
}
