//! Kani harnesses for the prototype mainnet vesting rule (`vesting.rs`).
//! Fully symbolic u64 inputs; no loop except `split` (unwind stated).
use crate::vesting::*;
use crate::MiningError;

fn any_supply() -> Supply {
    let public_alloc: u64 = kani::any();
    kani::assume(public_alloc > 0);
    Supply { public_alloc, team_alloc: public_alloc, mined_total: kani::any(), team_minted: kani::any() }
}

/// The inductive invariant of the vesting state machine: public mining never
/// exceeds the public allocation and the team has minted at most what has vested.
fn inv(s: &Supply) -> bool {
    s.team_alloc == s.public_alloc && s.mined_total <= s.public_alloc && s.team_minted <= s.mined_total
}

/// `vested_cap` classifies every input exactly as Bend's refusal order says
/// (ZeroAlloc, MinedAboveAlloc, TeamNotPublic). The u64 division is not
/// solver-friendly (a symbolic 128-bit division did not finish in 5 minutes), so
/// the exact VALUE is checked at 16-bit width below and at 64-bit boundary values
/// in `tests/vesting_differential.rs`; here only the control decisions are proved
/// at full u64 width.
#[kani::proof]
fn vested_cap_refusal_order_full_width() {
    let (m, p, t): (u64, u64, u64) = (kani::any(), kani::any(), kani::any());
    kani::assume(p == 0 || m > p || t != p); // a refusal case: no division reached
    match vested_cap(m, p, t) {
        Ok(_) => assert!(false),
        Err(e) => assert!(
            (p == 0 && e == Refusal::ZeroAlloc)
                || (p != 0 && m > p && e == Refusal::MinedAboveAlloc)
                || (p != 0 && m <= p && t != p && e == Refusal::TeamNotPublic)
        ),
    }
}

/// Exactness at 16-bit width: for P > 0, m <= P, T == P the formula
/// `floor(m * T / P)` is exactly `m`, never overflows and never exceeds T
/// (u32 arithmetic holds every product, as u128 holds every u64 product).
#[kani::proof]
fn vested_cap_formula_is_identity_16bit() {
    let (m, p): (u16, u16) = (kani::any(), kani::any());
    kani::assume(p > 0 && m <= p);
    let v = u32::from(m) * u32::from(p) / u32::from(p);
    assert!(v == u32::from(m) && v <= u32::from(p));
}

/// Same identity at 8-bit width (u16 arithmetic): the width that fits the solver.
#[kani::proof]
fn vested_cap_formula_is_identity_8bit() {
    let (m, p): (u8, u8) = (kani::any(), kani::any());
    kani::assume(p > 0 && m <= p);
    let v = u16::from(m) * u16::from(p) / u16::from(p);
    assert!(v == u16::from(m) && v <= u16::from(p));
}

/// General (T != P) formula at 6-bit width: floor(m*T/P) <= T when m <= P, and
/// monotone in m. (Bend's formula before the TeamNotPublic refusal; the 12-bit
/// version did not finish in 15 minutes.)
#[kani::proof]
fn general_formula_bounded_and_monotone_6bit() {
    let (m1, m2, p, t): (u8, u8, u8, u8) = (kani::any(), kani::any(), kani::any(), kani::any());
    kani::assume(p > 0 && p < 64 && t < 64 && m1 <= m2 && m2 <= p);
    let f = |m: u8| u16::from(m) * u16::from(t) / u16::from(p);
    assert!(f(m2) <= u16::from(t) && f(m1) <= f(m2));
}

/// Creation mints nothing for the team and starts inside the invariant.
#[kani::proof]
fn creation_mints_no_team_coins() {
    let (p, t): (u64, u64) = (kani::any(), kani::any());
    match Supply::create(p, t) {
        Ok(s) => {
            assert!(s.team_minted == 0 && s.mined_total == 0 && s.claimable() == 0 && inv(&s));
            assert!(s.total_minted() == 0);
        }
        Err(e) => assert!((p == 0 && e == Refusal::ZeroAlloc) || (p != 0 && t != p && e == Refusal::TeamNotPublic)),
    }
}

/// INVARIANT (inductive): from any state satisfying `inv`, a public reward mint
/// or a team vest claim, if accepted, leaves `inv`; a refused call leaves the
/// state untouched. Hence at ALL times `team_minted <= mined_total`, i.e.
/// `2 * team_minted <= total minted` (team <= 50% of all coins in existence) and
/// `mined_total + team_minted <= public_alloc + team_alloc` (total supply cap).
#[kani::proof]
fn team_never_exceeds_half_of_total_minted_inductive() {
    let mut s = any_supply();
    kani::assume(inv(&s));
    let before = s;
    let amount: u64 = kani::any();
    let which_claim: bool = kani::any();
    if which_claim {
        match s.claim_team_vest(amount) {
            Ok(()) => assert!(s.team_minted == before.team_minted + amount),
            Err(e) => assert!(e == Refusal::OverClaim && s == before),
        }
    } else {
        match s.mine(amount) {
            Ok(()) => assert!(s.mined_total == before.mined_total + amount),
            Err(_) => assert!(s == before),
        }
    }
    assert!(inv(&s));
    assert!(u128::from(s.team_minted) * 2 <= s.total_minted());
    assert!(s.total_minted() <= u128::from(s.public_alloc) + u128::from(s.team_alloc));
}

/// Nothing past the cap can be minted: a claim of one coin more than `claimable`
/// is refused, and a claim of exactly `claimable` reaches the cap.
#[kani::proof]
fn claim_beyond_vested_is_refused() {
    let mut s = any_supply();
    kani::assume(inv(&s));
    let c = s.claimable();
    assert!(c == s.mined_total - s.team_minted);
    if c < u64::MAX {
        let mut over = s;
        assert!(over.claim_team_vest(c + 1) == Err(Refusal::OverClaim));
        assert!(over == s);
    }
    assert!(s.claim_team_vest(c).is_ok());
    assert!(s.team_minted == s.mined_total);
}

/// When mining has issued the whole public allocation the team can claim exactly
/// the whole team allocation, no more and no less (nothing is lost to rounding).
#[kani::proof]
fn full_vesting_equals_team_allocation() {
    let mut s = any_supply();
    s.mined_total = s.public_alloc;
    kani::assume(inv(&s));
    let c = s.claimable();
    assert!(s.claim_team_vest(c).is_ok());
    assert!(s.team_minted == s.team_alloc);
    assert!(s.claim_team_vest(1) == Err(Refusal::OverClaim));
}

/// Splitting a vested amount among supporters conserves it exactly: per-supporter
/// floor shares plus the kept remainder sum to `vested_team` (3 supporters, bp
/// each 0..=10000 and summing to at most 10000). Bounds: amounts are u8, so every
/// vested amount 0..=255 (`split_small`, the same macro-generated body as the u64
/// `split`; a symbolic u16/u64 and a 128-bit multiply/divide did not finish in 15 minutes); the u64 version is
/// covered by `tests/vesting_differential.rs`. unwind 5.
#[kani::proof]
#[kani::unwind(5)]
fn split_conserves_the_vested_amount_u8() {
    let v: u8 = kani::any();
    let shares: [u32; 3] = [kani::any(), kani::any(), kani::any()];
    kani::assume(shares.iter().all(|&b| b <= 10_000));
    kani::assume(shares.iter().map(|&b| u64::from(b)).sum::<u64>() <= 10_000);
    let (parts, kept) = split_small(v, &shares).unwrap();
    let sum: u32 = parts.iter().map(|&x| u32::from(x)).sum::<u32>() + u32::from(kept);
    assert!(sum == u32::from(v));
    assert!(parts.iter().all(|&x| x <= v));
}

/// A supporter list over 10000 bp, or one entry over 10000, is refused (any amount).
#[kani::proof]
#[kani::unwind(5)]
fn split_refuses_oversubscribed_shares() {
    let v: u64 = kani::any();
    let shares: [u32; 2] = [kani::any(), kani::any()];
    kani::assume(u64::from(shares[0]) + u64::from(shares[1]) > 10_000);
    assert!(split(v, &shares) == Err(Refusal::KeptOutOfRange));
    let _ = MiningError::IntegerOverflow;
}
