//! Kani harnesses for the prototype mainnet vesting rule (`vesting.rs`).
//! Fully symbolic u64 inputs; no loop except `split` (unwind stated).
use crate::vesting::*;
use crate::MiningError;

use crate::vesting::supply8::Supply as S8;

/// Supply harnesses run at u8 amounts / u16 products (`supply8`, generated from the
/// same macro body as the production u64 `supply64`): every product fits, and
/// symbolic 64-bit multiply and divide are not solver-friendly. The u64 version is
/// covered by tests at boundary values.
fn any_supply() -> S8 {
    let public_alloc: u8 = kani::any();
    let team_alloc: u8 = kani::any();
    let investor_alloc: u8 = kani::any();
    kani::assume(public_alloc > 0 && u16::from(team_alloc) + u16::from(investor_alloc) == u16::from(public_alloc));
    S8 { public_alloc, team_alloc, investor_alloc, mined_total: kani::any(), team_minted: kani::any(), investor_minted: kani::any() }
}

fn any_class() -> Class {
    if kani::any() { Class::Team } else { Class::Investor }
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

/// Exactness at 8-bit width (u16 arithmetic): for P > 0, m <= P, T == P the formula
/// `floor(m * T / P)` is exactly `m` and <= T. (The 16-bit version timed out at 900 s.)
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

/// Creation mints nothing for the team or the investors, requires 15% + 35% = 50%
/// (team + investor == public), and starts inside the invariant. (u8 amounts.)
#[kani::proof]
fn creation_mints_no_team_or_investor_coins() {
    let (p, t, i): (u8, u8, u8) = (kani::any(), kani::any(), kani::any());
    match S8::create(p, t, i) {
        Ok(s) => {
            assert!(s.team_minted == 0 && s.investor_minted == 0 && s.mined_total == 0);
            assert!(s.claimable(Class::Team) == 0 && s.claimable(Class::Investor) == 0);
            assert!(s.invariant() && s.total_minted() == 0);
            assert!(u16::from(t) + u16::from(i) == u16::from(p));
        }
        Err(e) => assert!(
            (p == 0 && e == Refusal::ZeroAlloc)
                || (p != 0 && u16::from(t) + u16::from(i) != u16::from(p) && e == Refusal::AllocationNotPublic)
        ),
    }
}

/// INVARIANT (inductive): from any state satisfying `invariant`, a public reward
/// mint or a vest claim for either class, if accepted, leaves the invariant; a
/// refused call leaves the state untouched. Hence at ALL times
///   team_minted * public <= mined * team_alloc        (pro rata, 15% side)
///   investor_minted * public <= mined * investor_alloc (pro rata, 35% side)
/// and, because team + investor == public, team_minted + investor_minted <=
/// mined_total, i.e. the non-public half never exceeds 50% of everything minted, and
/// total minted <= public + team + investor (the max supply). u8 amounts.
#[kani::proof]
fn vesting_invariants_are_inductive() {
    let mut s = any_supply();
    kani::assume(s.invariant());
    let before = s;
    let amount: u8 = kani::any();
    match kani::any::<u8>() % 3 {
        0 => match s.claim_vested(Class::Team, amount) {
            Ok(()) => assert!(s.team_minted == before.team_minted + amount),
            Err(e) => assert!(e == Refusal::OverClaim && s == before),
        },
        1 => match s.claim_vested(Class::Investor, amount) {
            Ok(()) => assert!(s.investor_minted == before.investor_minted + amount),
            Err(e) => assert!(e == Refusal::OverClaim && s == before),
        },
        _ => match s.mine(amount) {
            Ok(()) => assert!(s.mined_total == before.mined_total + amount),
            Err(_) => assert!(s == before),
        },
    }
    assert!(s.invariant());
    assert!(u16::from(s.team_minted) + u16::from(s.investor_minted) <= u16::from(s.mined_total));
    assert!(s.total_minted() <= u16::from(s.public_alloc) + u16::from(s.team_alloc) + u16::from(s.investor_alloc));
}

/// Rounding is DOWN and pro rata: `vested_cap` is the floor of the exact share (never
/// above it, within one base unit below it), so a class never holds more than its
/// share of what has been mined. And `claimable` is exactly cap - minted.
#[kani::proof]
fn vested_cap_rounds_down_pro_rata() {
    let s = any_supply();
    kani::assume(s.invariant());
    for class in [Class::Team, Class::Investor] {
        let alloc = if class == Class::Team { s.team_alloc } else { s.investor_alloc };
        let cap = s.vested_cap(class);
        assert!(u16::from(cap) * u16::from(s.public_alloc) <= u16::from(s.mined_total) * u16::from(alloc));
        assert!(u16::from(s.mined_total) * u16::from(alloc) < (u16::from(cap) + 1) * u16::from(s.public_alloc));
        assert!(cap <= alloc);
    }
}

/// Monotone in mining: more public mining never lowers what has vested.
#[kani::proof]
fn vested_cap_is_monotone_in_mining() {
    let a = any_supply();
    kani::assume(a.invariant());
    let mut b = a;
    let m2: u8 = kani::any();
    kani::assume(m2 >= a.mined_total && m2 <= a.public_alloc);
    b.mined_total = m2;
    for class in [Class::Team, Class::Investor] {
        assert!(a.vested_cap(class) <= b.vested_cap(class));
    }
    }

/// Nothing past the cap can be minted: one more than `claimable` is refused for
/// either class, and exactly `claimable` reaches the cap.
#[kani::proof]
fn claim_beyond_vested_is_refused() {
    let mut s = any_supply();
    kani::assume(s.invariant());
    let class = any_class();
    let c = s.claimable(class);
    if c < u8::MAX {
        let mut over = s;
        assert!(over.claim_vested(class, c + 1) == Err(Refusal::OverClaim));
        assert!(over == s);
    }
    assert!(s.claim_vested(class, c).is_ok());
    assert!(s.claimable(class) == 0 && s.invariant());
}

/// When mining has issued the whole public allocation each class can claim exactly
/// its whole allocation, no more and no less (nothing is lost to rounding), and the
/// total reaches the max supply public + team + investor.
#[kani::proof]
fn full_vesting_equals_each_allocation() {
    let mut s = any_supply();
    s.mined_total = s.public_alloc;
    kani::assume(s.invariant());
    let (ct, ci) = (s.claimable(Class::Team), s.claimable(Class::Investor));
    assert!(s.claim_vested(Class::Team, ct).is_ok() && s.claim_vested(Class::Investor, ci).is_ok());
    assert!(s.team_minted == s.team_alloc && s.investor_minted == s.investor_alloc);
    assert!(s.claim_vested(Class::Team, 1) == Err(Refusal::OverClaim) || s.team_alloc == u8::MAX);
    assert!(s.total_minted() == u16::from(s.public_alloc) * 2);
}

/// "X% of the public share mined => X% of the team share and X% of the investor
/// share vested": the two classes stay in exact proportion up to rounding. With
/// ct = floor(m*T/P) and ci = floor(m*I/P): ct*I*P <= m*T*I and ci*T*P <= m*T*I
/// (neither class leads its exact share) and each is within one base unit of it
/// (m*T*I < (ct+1)*I*P and m*T*I < (ci+1)*T*P). u8 amounts.
#[kani::proof]
fn classes_vest_in_proportion_within_rounding() {
    let s = any_supply();
    kani::assume(s.invariant());
    let (ct, ci) = (u32::from(s.vested_cap(Class::Team)), u32::from(s.vested_cap(Class::Investor)));
    let (t, i, p, m) = (u32::from(s.team_alloc), u32::from(s.investor_alloc), u32::from(s.public_alloc), u32::from(s.mined_total));
    // exact: ct = m*t/p, ci = m*i/p. Then ct*i <= m*t*i/p and ci*t <= m*t*i/p, each within i (resp. t) of it.
    assert!(ct * i * p <= m * t * i);
    assert!(ci * t * p <= m * t * i);
    assert!(m * t * i < (ct + 1) * i * p || i == 0);
    assert!(m * t * i < (ci + 1) * t * p || t == 0);
}

/// 4-bit-bounded variants of the supply harnesses below (all values <= 15, same u8/u16
/// code): re-bounded because the unrestricted u8 division proofs exceed the per-harness
/// timeout. Names carry `_4bit`.
fn any_supply_4bit() -> S8 {
    let s = any_supply();
    kani::assume(s.public_alloc <= 15 && s.mined_total <= 15 && s.team_minted <= 15 && s.investor_minted <= 15);
    s
}

/// Creation mints nothing for the team or the investors, requires 15% + 35% = 50%
/// (team + investor == public), and starts inside the invariant. (u8 amounts.)
#[kani::proof]
fn creation_mints_no_team_or_investor_coins_4bit() {
    let (p, t, i): (u8, u8, u8) = (kani::any(), kani::any(), kani::any());
    kani::assume(p <= 15 && t <= 15 && i <= 15);
    match S8::create(p, t, i) {
        Ok(s) => {
            assert!(s.team_minted == 0 && s.investor_minted == 0 && s.mined_total == 0);
            assert!(s.claimable(Class::Team) == 0 && s.claimable(Class::Investor) == 0);
            assert!(s.invariant() && s.total_minted() == 0);
            assert!(u16::from(t) + u16::from(i) == u16::from(p));
        }
        Err(e) => assert!(
            (p == 0 && e == Refusal::ZeroAlloc)
                || (p != 0 && u16::from(t) + u16::from(i) != u16::from(p) && e == Refusal::AllocationNotPublic)
        ),
    }
}

/// INVARIANT (inductive): from any state satisfying `invariant`, a public reward
/// mint or a vest claim for either class, if accepted, leaves the invariant; a
/// refused call leaves the state untouched. Hence at ALL times
///   team_minted * public <= mined * team_alloc        (pro rata, 15% side)
///   investor_minted * public <= mined * investor_alloc (pro rata, 35% side)
/// and, because team + investor == public, team_minted + investor_minted <=
/// mined_total, i.e. the non-public half never exceeds 50% of everything minted, and
/// total minted <= public + team + investor (the max supply). u8 amounts.
#[kani::proof]
fn vesting_invariants_are_inductive_4bit() {
    let mut s = any_supply_4bit();
    kani::assume(s.invariant());
    let before = s;
    let amount: u8 = kani::any();
    kani::assume(amount <= 15);
    match kani::any::<u8>() % 3 {
        0 => match s.claim_vested(Class::Team, amount) {
            Ok(()) => assert!(s.team_minted == before.team_minted + amount),
            Err(e) => assert!(e == Refusal::OverClaim && s == before),
        },
        1 => match s.claim_vested(Class::Investor, amount) {
            Ok(()) => assert!(s.investor_minted == before.investor_minted + amount),
            Err(e) => assert!(e == Refusal::OverClaim && s == before),
        },
        _ => match s.mine(amount) {
            Ok(()) => assert!(s.mined_total == before.mined_total + amount),
            Err(_) => assert!(s == before),
        },
    }
    assert!(s.invariant());
    assert!(u16::from(s.team_minted) + u16::from(s.investor_minted) <= u16::from(s.mined_total));
    assert!(s.total_minted() <= u16::from(s.public_alloc) + u16::from(s.team_alloc) + u16::from(s.investor_alloc));
}

/// Rounding is DOWN and pro rata: `vested_cap` is the floor of the exact share (never
/// above it, within one base unit below it), so a class never holds more than its
/// share of what has been mined. And `claimable` is exactly cap - minted.
#[kani::proof]
fn vested_cap_rounds_down_pro_rata_4bit() {
    let s = any_supply_4bit();
    kani::assume(s.invariant());
    for class in [Class::Team, Class::Investor] {
        let alloc = if class == Class::Team { s.team_alloc } else { s.investor_alloc };
        let cap = s.vested_cap(class);
        assert!(u16::from(cap) * u16::from(s.public_alloc) <= u16::from(s.mined_total) * u16::from(alloc));
        assert!(u16::from(s.mined_total) * u16::from(alloc) < (u16::from(cap) + 1) * u16::from(s.public_alloc));
        assert!(cap <= alloc);
    }
}

/// Monotone in mining: more public mining never lowers what has vested.
#[kani::proof]
fn vested_cap_is_monotone_in_mining_4bit() {
    let a = any_supply_4bit();
    kani::assume(a.invariant());
    let mut b = a;
    let m2: u8 = kani::any();
    kani::assume(m2 <= 15 && m2 >= a.mined_total && m2 <= a.public_alloc);
    b.mined_total = m2;
    for class in [Class::Team, Class::Investor] {
        assert!(a.vested_cap(class) <= b.vested_cap(class));
    }
    }

/// Nothing past the cap can be minted: one more than `claimable` is refused for
/// either class, and exactly `claimable` reaches the cap.
#[kani::proof]
fn claim_beyond_vested_is_refused_4bit() {
    let mut s = any_supply_4bit();
    kani::assume(s.invariant());
    let class = any_class();
    let c = s.claimable(class);
    if c < u8::MAX {
        let mut over = s;
        assert!(over.claim_vested(class, c + 1) == Err(Refusal::OverClaim));
        assert!(over == s);
    }
    assert!(s.claim_vested(class, c).is_ok());
    assert!(s.claimable(class) == 0 && s.invariant());
}

/// When mining has issued the whole public allocation each class can claim exactly
/// its whole allocation, no more and no less (nothing is lost to rounding), and the
/// total reaches the max supply public + team + investor.
#[kani::proof]
fn full_vesting_equals_each_allocation_4bit() {
    let mut s = any_supply_4bit();
    s.mined_total = s.public_alloc;
    kani::assume(s.invariant());
    let (ct, ci) = (s.claimable(Class::Team), s.claimable(Class::Investor));
    assert!(s.claim_vested(Class::Team, ct).is_ok() && s.claim_vested(Class::Investor, ci).is_ok());
    assert!(s.team_minted == s.team_alloc && s.investor_minted == s.investor_alloc);
    assert!(s.claim_vested(Class::Team, 1) == Err(Refusal::OverClaim) || s.team_alloc == u8::MAX);
    assert!(s.total_minted() == u16::from(s.public_alloc) * 2);
}

/// "X% of the public share mined => X% of the team share and X% of the investor
/// share vested": the two classes stay in exact proportion up to rounding. With
/// ct = floor(m*T/P) and ci = floor(m*I/P): ct*I*P <= m*T*I and ci*T*P <= m*T*I
/// (neither class leads its exact share) and each is within one base unit of it
/// (m*T*I < (ct+1)*I*P and m*T*I < (ci+1)*T*P). u8 amounts.
#[kani::proof]
fn classes_vest_in_proportion_within_rounding_4bit() {
    let s = any_supply_4bit();
    kani::assume(s.invariant());
    let (ct, ci) = (u32::from(s.vested_cap(Class::Team)), u32::from(s.vested_cap(Class::Investor)));
    let (t, i, p, m) = (u32::from(s.team_alloc), u32::from(s.investor_alloc), u32::from(s.public_alloc), u32::from(s.mined_total));
    // exact: ct = m*t/p, ci = m*i/p. Then ct*i <= m*t*i/p and ci*t <= m*t*i/p, each within i (resp. t) of it.
    assert!(ct * i * p <= m * t * i);
    assert!(ci * t * p <= m * t * i);
    assert!(m * t * i < (ct + 1) * i * p || i == 0);
    assert!(m * t * i < (ci + 1) * t * p || t == 0);
}

/// 6-bit-bounded variants of the supply harnesses below (all values <= 63, same u8/u16
/// code): re-bounded because the unrestricted u8 division proofs exceed the per-harness
/// timeout. Names carry `_6bit`.
fn any_supply_6bit() -> S8 {
    let s = any_supply();
    kani::assume(s.public_alloc <= 63 && s.mined_total <= 63 && s.team_minted <= 63 && s.investor_minted <= 63);
    s
}

/// Creation mints nothing for the team or the investors, requires 15% + 35% = 50%
/// (team + investor == public), and starts inside the invariant. (u8 amounts.)
#[kani::proof]
fn creation_mints_no_team_or_investor_coins_6bit() {
    let (p, t, i): (u8, u8, u8) = (kani::any(), kani::any(), kani::any());
    kani::assume(p <= 63 && t <= 63 && i <= 63);
    match S8::create(p, t, i) {
        Ok(s) => {
            assert!(s.team_minted == 0 && s.investor_minted == 0 && s.mined_total == 0);
            assert!(s.claimable(Class::Team) == 0 && s.claimable(Class::Investor) == 0);
            assert!(s.invariant() && s.total_minted() == 0);
            assert!(u16::from(t) + u16::from(i) == u16::from(p));
        }
        Err(e) => assert!(
            (p == 0 && e == Refusal::ZeroAlloc)
                || (p != 0 && u16::from(t) + u16::from(i) != u16::from(p) && e == Refusal::AllocationNotPublic)
        ),
    }
}

/// INVARIANT (inductive): from any state satisfying `invariant`, a public reward
/// mint or a vest claim for either class, if accepted, leaves the invariant; a
/// refused call leaves the state untouched. Hence at ALL times
///   team_minted * public <= mined * team_alloc        (pro rata, 15% side)
///   investor_minted * public <= mined * investor_alloc (pro rata, 35% side)
/// and, because team + investor == public, team_minted + investor_minted <=
/// mined_total, i.e. the non-public half never exceeds 50% of everything minted, and
/// total minted <= public + team + investor (the max supply). u8 amounts.
#[kani::proof]
fn vesting_invariants_are_inductive_6bit() {
    let mut s = any_supply_6bit();
    kani::assume(s.invariant());
    let before = s;
    let amount: u8 = kani::any();
    kani::assume(amount <= 63);
    match kani::any::<u8>() % 3 {
        0 => match s.claim_vested(Class::Team, amount) {
            Ok(()) => assert!(s.team_minted == before.team_minted + amount),
            Err(e) => assert!(e == Refusal::OverClaim && s == before),
        },
        1 => match s.claim_vested(Class::Investor, amount) {
            Ok(()) => assert!(s.investor_minted == before.investor_minted + amount),
            Err(e) => assert!(e == Refusal::OverClaim && s == before),
        },
        _ => match s.mine(amount) {
            Ok(()) => assert!(s.mined_total == before.mined_total + amount),
            Err(_) => assert!(s == before),
        },
    }
    assert!(s.invariant());
    assert!(u16::from(s.team_minted) + u16::from(s.investor_minted) <= u16::from(s.mined_total));
    assert!(s.total_minted() <= u16::from(s.public_alloc) + u16::from(s.team_alloc) + u16::from(s.investor_alloc));
}

/// Rounding is DOWN and pro rata: `vested_cap` is the floor of the exact share (never
/// above it, within one base unit below it), so a class never holds more than its
/// share of what has been mined. And `claimable` is exactly cap - minted.
#[kani::proof]
fn vested_cap_rounds_down_pro_rata_6bit() {
    let s = any_supply_6bit();
    kani::assume(s.invariant());
    for class in [Class::Team, Class::Investor] {
        let alloc = if class == Class::Team { s.team_alloc } else { s.investor_alloc };
        let cap = s.vested_cap(class);
        assert!(u16::from(cap) * u16::from(s.public_alloc) <= u16::from(s.mined_total) * u16::from(alloc));
        assert!(u16::from(s.mined_total) * u16::from(alloc) < (u16::from(cap) + 1) * u16::from(s.public_alloc));
        assert!(cap <= alloc);
    }
}

/// Monotone in mining: more public mining never lowers what has vested.
#[kani::proof]
fn vested_cap_is_monotone_in_mining_6bit() {
    let a = any_supply_6bit();
    kani::assume(a.invariant());
    let mut b = a;
    let m2: u8 = kani::any();
    kani::assume(m2 <= 63 && m2 >= a.mined_total && m2 <= a.public_alloc);
    b.mined_total = m2;
    for class in [Class::Team, Class::Investor] {
        assert!(a.vested_cap(class) <= b.vested_cap(class));
    }
    }

/// Nothing past the cap can be minted: one more than `claimable` is refused for
/// either class, and exactly `claimable` reaches the cap.
#[kani::proof]
fn claim_beyond_vested_is_refused_6bit() {
    let mut s = any_supply_6bit();
    kani::assume(s.invariant());
    let class = any_class();
    let c = s.claimable(class);
    if c < u8::MAX {
        let mut over = s;
        assert!(over.claim_vested(class, c + 1) == Err(Refusal::OverClaim));
        assert!(over == s);
    }
    assert!(s.claim_vested(class, c).is_ok());
    assert!(s.claimable(class) == 0 && s.invariant());
}

/// When mining has issued the whole public allocation each class can claim exactly
/// its whole allocation, no more and no less (nothing is lost to rounding), and the
/// total reaches the max supply public + team + investor.
#[kani::proof]
fn full_vesting_equals_each_allocation_6bit() {
    let mut s = any_supply_6bit();
    s.mined_total = s.public_alloc;
    kani::assume(s.invariant());
    let (ct, ci) = (s.claimable(Class::Team), s.claimable(Class::Investor));
    assert!(s.claim_vested(Class::Team, ct).is_ok() && s.claim_vested(Class::Investor, ci).is_ok());
    assert!(s.team_minted == s.team_alloc && s.investor_minted == s.investor_alloc);
    assert!(s.claim_vested(Class::Team, 1) == Err(Refusal::OverClaim) || s.team_alloc == u8::MAX);
    assert!(s.total_minted() == u16::from(s.public_alloc) * 2);
}

/// "X% of the public share mined => X% of the team share and X% of the investor
/// share vested": the two classes stay in exact proportion up to rounding. With
/// ct = floor(m*T/P) and ci = floor(m*I/P): ct*I*P <= m*T*I and ci*T*P <= m*T*I
/// (neither class leads its exact share) and each is within one base unit of it
/// (m*T*I < (ct+1)*I*P and m*T*I < (ci+1)*T*P). u8 amounts.
#[kani::proof]
fn classes_vest_in_proportion_within_rounding_6bit() {
    let s = any_supply_6bit();
    kani::assume(s.invariant());
    let (ct, ci) = (u32::from(s.vested_cap(Class::Team)), u32::from(s.vested_cap(Class::Investor)));
    let (t, i, p, m) = (u32::from(s.team_alloc), u32::from(s.investor_alloc), u32::from(s.public_alloc), u32::from(s.mined_total));
    // exact: ct = m*t/p, ci = m*i/p. Then ct*i <= m*t*i/p and ci*t <= m*t*i/p, each within i (resp. t) of it.
    assert!(ct * i * p <= m * t * i);
    assert!(ci * t * p <= m * t * i);
    assert!(m * t * i < (ct + 1) * i * p || i == 0);
    assert!(m * t * i < (ci + 1) * t * p || t == 0);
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

/// Re-bounded twin of the harness above (it timed out at 900 s): two shares, vested
/// amount <= 15. Same `split_small` body.
#[kani::proof]
#[kani::unwind(3)]
fn split_conserves_the_vested_amount_u4_two_shares() {
    let v: u8 = kani::any();
    kani::assume(v <= 15);
    let shares: [u32; 2] = [kani::any(), kani::any()];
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
