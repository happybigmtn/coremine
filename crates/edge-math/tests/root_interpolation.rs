//! `R_W` from a window's summed cumulants (ECONOMY §3.3, decision D02).
#![expect(clippy::panic, reason = "a failing test panics with its context")]

mod common;

use common::{int, lines, outcomes, uint};
use edge_math::{Fixed, Law, MathError, RootGrid, GRID_POINTS};

fn grid(atomic_per_chip: u128) -> RootGrid {
    RootGrid::new(atomic_per_chip).unwrap_or_else(|e| panic!("{e}"))
}

/// Σ over the window's laws of multiplicity × cumulant, on the grid.
fn window_sum(grid: &RootGrid, window: &str) -> [Fixed; GRID_POINTS] {
    let mut sum = [Fixed::ZERO; GRID_POINTS];
    for v in lines("wlaw").into_iter().filter(|v| v[0] == window) {
        let (multiplicity, denominator) = (int(v[1]), uint(v[2]));
        let outcomes = outcomes(&v[3..]);
        let law = Law::new(&outcomes, denominator).unwrap_or_else(|e| panic!("{v:?}: {e}"));
        let cumulants = law
            .cumulant_grid_up(grid)
            .unwrap_or_else(|e| panic!("{v:?}: {e}"));
        for (total, k) in sum.iter_mut().zip(cumulants) {
            let scaled = Fixed::from_raw(k.raw() * multiplicity);
            *total = total.checked_add(scaled).unwrap_or_else(|e| panic!("{e}"));
        }
    }
    sum
}

/// The low side is judged against the 60-digit interpolation on the same fixed-point grid:
/// the simulator's float grid and float sums carry their own noise of about 10⁻¹², on
/// either side.
#[test]
fn root_reproduces_the_simulator_within_1e_minus_9_on_the_low_side() {
    let windows = lines("window");
    assert_eq!(windows.len(), 100);
    for w in windows {
        let grid = grid(uint(w[1]));
        let simulated: f64 = w[2].parse().unwrap_or_else(|_| panic!("{w:?}"));
        let root = grid
            .interpolate_root(&window_sum(&grid, w[0]))
            .unwrap_or_else(|e| panic!("{w:?}: {e}"));
        assert!(
            root.raw() <= int(w[3]),
            "window {} above the exact root",
            w[0]
        );
        #[expect(
            clippy::cast_precision_loss,
            reason = "comparison against a float oracle"
        )]
        let ours = root.raw() as f64 / 1e18;
        if simulated == 0.0 {
            assert_eq!(root, Fixed::ZERO, "window {}", w[0]);
            continue;
        }
        let relative = (simulated - ours).abs() / simulated;
        assert!(relative <= 1e-9, "window {}: relative {relative}", w[0]);
    }
}

fn sums(values: &[(usize, i128)]) -> [Fixed; GRID_POINTS] {
    let mut sum = [Fixed::from_raw(-1); GRID_POINTS];
    for &(j, raw) in values {
        sum[j] = Fixed::from_raw(raw);
    }
    sum
}

#[test]
fn empty_window_has_root_zero() {
    let root = grid(100).interpolate_root(&[Fixed::ZERO; GRID_POINTS]);
    assert_eq!(root, Ok(Fixed::ZERO));
}

#[test]
fn window_already_positive_at_r0_has_root_zero() {
    let root = grid(100).interpolate_root(&sums(&[(0, 5)]));
    assert_eq!(root, Ok(Fixed::ZERO));
}

#[test]
fn window_never_positive_has_root_r80() {
    let grid = grid(100);
    assert_eq!(grid.interpolate_root(&sums(&[])), grid.rate(80));
}

#[test]
fn crossing_is_interpolated_linearly_and_rounded_down() {
    let grid = grid(100);
    // r_10 = 10⁻⁸ per CHIP = 10⁸ raw per cent, r_11 = ⌊10^(−7.9)·10¹⁶⌋ = 125,892,541.
    let (low, high) = (100_000_000, 125_892_541);
    assert_eq!(grid.rate(10).map(Fixed::raw), Ok(low));
    assert_eq!(grid.rate(11).map(Fixed::raw), Ok(high));
    // K goes −1 → +2: a third of the way, 100,000,000 + ⌊25,892,541/3⌋.
    let root = grid.interpolate_root(&sums(&[(10, -1), (11, 2), (12, 7)]));
    assert_eq!(root, Ok(Fixed::from_raw(108_630_847)));
    // A sum of exactly 0 at r_10 is not yet positive: the root is r_10 itself.
    let root = grid.interpolate_root(&sums(&[(10, 0), (11, 2)]));
    assert_eq!(root, Ok(Fixed::from_raw(low)));
}

#[test]
fn only_the_first_crossing_counts() {
    let grid = grid(100);
    let first = grid.interpolate_root(&sums(&[(3, 1)]));
    let with_later = grid.interpolate_root(&sums(&[(3, 1), (40, 9), (41, -9), (42, 9)]));
    assert_eq!(first, with_later);
    // K goes −1 → +1 between r_2 and r_3: halfway, rounded down.
    let (low, high) = (grid.rate(2).map(Fixed::raw), grid.rate(3).map(Fixed::raw));
    assert_eq!((low, high), (Ok(15_848_931), Ok(19_952_623)));
    assert_eq!(first, Ok(Fixed::from_raw(17_900_777)));
}

#[test]
fn overflowing_cumulant_span_is_refused() {
    let root = grid(100).interpolate_root(&sums(&[(5, i128::MAX), (4, i128::MIN)]));
    assert_eq!(root, Err(MathError::Overflow));
}
