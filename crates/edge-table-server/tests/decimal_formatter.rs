//! S27 item 5 (the decimal formatter overflow, DT-04): the session's figures are rounded half away from zero with
//! their sign, without intermediate overflow whenever the rounded figure is representable.
//! The old formatter formed |n|·10^places·2 before dividing, so a large exact Σ C (the scale
//! `cost_view`'s per-hour figure reaches in a long session) panicked the server. Every value
//! here is an accepted C read by the session tracker; nothing prices a book.
use craps_terminal::economy::ratio::Ratio;
use edge_table_server::{
    hooks::Tracker,
    protocol::{EventBody, PublicEvent, Unit},
};

fn unit(atomic_per_unit: u64) -> Unit {
    Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit,
    }
}

/// The reality check's cost figure for a session of one accepted book costing `cost`.
fn cost_text(cost: &str, atomic_per_unit: u64) -> String {
    let mut tracker = Tracker::default();
    tracker.observe(&PublicEvent {
        v: 1,
        seq: 1,
        body: EventBody::Accepted {
            intent: 1,
            book_id: "b".into(),
            quote_id: "q".into(),
            stake: 100,
            fees: 0,
            expected_cost: cost.into(),
            credit: "0".into(),
            run: None,
        },
    });
    tracker.session_texts(&unit(atomic_per_unit)).0
}

#[test]
fn a_large_exact_cost_rounds_without_overflow() {
    // (10³⁷ + 1)/7 atomic units: the old formatter formed (10³⁷ + 1)·100·2, past i128.
    assert_eq!(
        cost_text("10000000000000000000000000000000000001/7", 100),
        "14285714285714285714285714285714285.72 CMLOC"
    );
    assert_eq!(
        cost_text("-10000000000000000000000000000000000001/7", 100),
        "−14285714285714285714285714285714285.72 CMLOC"
    );
}

#[test]
fn half_way_rounds_away_from_zero_keeping_the_sign() {
    // 0 places (one atomic unit a coin).
    assert_eq!(cost_text("1/2", 1), "1 CMLOC");
    assert_eq!(cost_text("-1/2", 1), "−1 CMLOC");
    assert_eq!(cost_text("5/2", 1), "3 CMLOC");
    assert_eq!(cost_text("-5/2", 1), "−3 CMLOC");
    for (cost, atomic_per_unit, expected) in [
        ("-1/3", 1, "−1/3 CMLOC"),
        ("-49/100", 100, "−49/10000 CMLOC"),
    ] {
        let shown = cost_text(cost, atomic_per_unit);
        assert_eq!(shown, expected);
        let fraction: Ratio = expected
            .trim_end_matches(" CMLOC")
            .replace('−', "-")
            .parse()
            .expect("exact fraction");
        let input: Ratio = cost.parse().expect("input ratio");
        let coins = input
            .checked_div(Ratio::integer(i128::from(atomic_per_unit)))
            .expect("coin value");
        assert_eq!(fraction, coins);
    }
    // 2 places (100 a coin).
    assert_eq!(cost_text("1/2", 100), "0.01 CMLOC");
    assert_eq!(cost_text("-1/2", 100), "−0.01 CMLOC");
    assert_eq!(cost_text("5/2", 100), "0.03 CMLOC");
    assert_eq!(cost_text("-123456", 100), "−1234.56 CMLOC");
}

#[test]
fn a_unit_of_no_atomic_units_has_no_figure() {
    // Never a figure at a guessed scale.
    assert_eq!(cost_text("100", 0), "unknown");
}
