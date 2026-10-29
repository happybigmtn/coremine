//! S27 (S21 follow-up, Codex review `codex-e4584d6f` finding 3): the slip's expected back is the
//! expected gross return, stake + fees − C (`docs/ECONOMY.md`), so a fee-bearing book's slip
//! does not take its fee off a second time. The figures are the review's fee-bearing
//! Player quote: stake 100, fees 20, C = 1.465 atomic units.
use edge_table_server::{hooks::Tracker, protocol::Unit};

fn cmloc() -> Unit {
    Unit {
        symbol: "CMLOC".into(),
        atomic_per_unit: 100,
    }
}

#[test]
fn a_fee_bearing_books_expected_back_counts_its_fee() {
    let slip = Tracker::default()
        .slip("293/200", 100, 20, Some("1 to 1".into()), &cmloc())
        .unwrap_or_else(|| unreachable!("a slip"));
    // 100 + 20 − 1.465 = 118.535 atomic units.
    assert_eq!(slip.expected_back_text, "1.19 CMLOC");
    assert_eq!(slip.stake_text, "1.00 CMLOC");
    assert_eq!(slip.house_edge, "1.47%");
}

#[test]
fn a_slip_past_the_exact_range_is_no_slip() {
    // C's denominator times the stake overflows the checked sum: no figure, never a wrong one.
    let huge = format!("1/{}", i128::MAX);
    assert_eq!(
        Tracker::default().slip(&huge, 100, i64::MAX, None, &cmloc()),
        None
    );
}
