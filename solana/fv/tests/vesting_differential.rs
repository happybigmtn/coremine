//! Differential of the Coremine team-allocation rule against Bend's economy model
//! (happybigmtn/bendgames coremine-economy @ 35d6a5c, receipt-vesting-2026-10-27).
//!
//! 77 cases = 68 emission + 9 team allocation. A case "matches" when this crate's
//! output equals Bend's output. Emission cases do not depend on the team rule. For
//! the 9 team cases the output under test is the team balance at the stage, plus
//! (vest rule) claimable / supporter shares / kept share against Bend's full line.
//!
//!   cargo test --test vesting_differential -- --nocapture
//!   cargo test --features mainnet-vesting --test vesting_differential -- --nocapture
use coremine_gas_fv::emission_model::Schedule;
use coremine_gas_fv::vesting::*;
use serde_json::Value;
use std::collections::HashMap;

fn lines(name: &str) -> Vec<Value> {
    let path = format!("{}/vectors/bend-35d6a5c/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        // The first line of each corpus is a schema header, and Bend's output
        // starts with {"coremine": sha}; neither is a case.
        .filter(|v| v.get("schema").is_none() && v.get("coremine").is_none())
        .collect()
}
fn u(v: &Value, key: &str) -> u64 {
    v[key].as_str().unwrap_or_else(|| panic!("missing {key}")).parse().unwrap()
}

#[derive(Default, Debug)]
struct Counts {
    total: usize,
    agree: usize,
    mismatch: Vec<String>,
}

/// Emission: 68 cases, independent of the team rule.
fn emission(counts: &mut Counts) {
    let cases = lines("emission_cases.jsonl");
    let bend: HashMap<String, Value> = lines("bend-emission.jsonl")
        .into_iter()
        .filter(|v| v.get("id").is_some())
        .map(|v| (v["id"].as_str().unwrap().to_string(), v))
        .collect();
    assert_eq!(cases.len(), 68);
    for case in cases {
        let id = case["id"].as_str().unwrap().to_string();
        let s = Schedule {
            epoch_budget: u(&case, "epoch_budget"),
            era_length: u(&case, "era_length"),
            work_window: u(&case, "work_window"),
            earliest_start: u(&case, "earliest_start"),
        };
        let (key, mine) = if case.get("place").is_some() {
            ("budget", s.budget(u(&case, "place")).unwrap().to_string())
        } else if case.get("time").is_some() {
            ("mined_ceiling", s.mined_ceiling(u(&case, "time")).unwrap().to_string())
        } else {
            ("lifetime", s.lifetime().unwrap().to_string())
        };
        let theirs = bend[&id][key].as_str().unwrap().to_string();
        counts.total += 1;
        if mine == theirs {
            counts.agree += 1;
        } else {
            counts.mismatch.push(format!("{id}: {key} ours {mine} bend {theirs}"));
        }
    }
}

/// Team allocation: 9 cases. `rule` decides the team balance at each stage.
fn team(rule: Rule, counts: &mut Counts) {
    let cases = lines("team_cases.jsonl");
    let bend: HashMap<String, Value> = lines("bend-team.jsonl")
        .into_iter()
        .filter(|v| v.get("id").is_some())
        .map(|v| (v["id"].as_str().unwrap().to_string(), v))
        .collect();
    let receipt: Value = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{}/vectors/bend-35d6a5c/receipt-vesting-2026-10-27.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    )
    .unwrap();
    let recorded: HashMap<String, u64> = receipt["team_allocation"]["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c.get("rust").is_some())
        .map(|c| (c["rust"]["id"].as_str().unwrap().to_string(), u(&c["rust"], "r3_team")))
        .collect();
    assert_eq!(cases.len(), 9);
    for case in cases {
        let id = case["id"].as_str().unwrap().to_string();
        let (mined, public, team_alloc) = (u(&case, "mined_public"), u(&case, "public_alloc"), u(&case, "team_alloc"));
        let balance = team_balance(rule, mined, public, team_alloc).unwrap();
        // The "before" column must reproduce what the real r3 binary recorded.
        if rule == Rule::MintAtCreation {
            assert_eq!(balance, recorded[&id], "r3 rule must reproduce the recorded binary value for {id}");
        }
        let b = &bend[&id];
        let mut same = balance == u(b, "vested_team");
        if rule == Rule::VestWithMining {
            // Full line: claimable, supporter shares and kept share.
            let claimed = u(&case, "claimed");
            let shares: Vec<u32> = case["shares"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect();
            let (parts, kept) = split(balance, &shares).unwrap();
            same &= balance - claimed == u(b, "claimable");
            same &= kept == u(b, "kept_vested");
            let bshares: Vec<u64> = b["vested_shares"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().parse().unwrap()).collect();
            same &= parts == bshares;
        }
        counts.total += 1;
        if same {
            counts.agree += 1;
        } else {
            counts.mismatch.push(format!("{id}: team balance {balance} vs bend vested_team {}", u(b, "vested_team")));
        }
    }
}

fn run(rule: Rule) -> Counts {
    let mut counts = Counts::default();
    emission(&mut counts);
    team(rule, &mut counts);
    counts
}

#[test]
fn before_r3_rule_matches_71_of_77_with_6_expected_mismatches() {
    let c = run(Rule::MintAtCreation);
    println!("BEFORE (r3, team minted at creation): {}/{} match; mismatches: {:#?}", c.agree, c.total, c.mismatch);
    assert_eq!((c.total, c.agree, c.mismatch.len()), (77, 71, 6));
    // They are exactly Bend's six expected-fail cases (the zero and mid stages).
    assert!(c.mismatch.iter().all(|m| m.contains("-zero") || m.contains("-mid")));
}

#[test]
fn after_vest_with_mining_matches_all_77() {
    let c = run(Rule::VestWithMining);
    println!("AFTER (mainnet-vesting): {}/{} match; mismatches: {:?}", c.agree, c.total, c.mismatch);
    assert_eq!((c.total, c.agree, c.mismatch.len()), (77, 77, 0));
}

/// The 71 that matched before still match after (same 71 ids).
#[test]
fn the_71_unchanged_cases_still_match_after() {
    let before = run(Rule::MintAtCreation);
    let after = run(Rule::VestWithMining);
    assert!(before.agree == 71 && after.agree == 77);
    assert!(after.mismatch.is_empty());
}

/// The build's active rule: default features = r3 (devnet unchanged), the
/// `mainnet-vesting` feature = vesting.
#[test]
fn active_rule_follows_the_feature_flag() {
    let c = run(ACTIVE_RULE);
    if cfg!(feature = "mainnet-vesting") {
        assert_eq!(ACTIVE_RULE, Rule::VestWithMining);
        assert_eq!(c.agree, 77);
    } else {
        assert_eq!(ACTIVE_RULE, Rule::MintAtCreation);
        assert_eq!(c.agree, 71);
    }
}

/// End-to-end through the prototype state machine, 50/50 profile (investor 0):
/// replay Bend's stages, mint public rewards, claim the vested team share, and check
/// the invariant at every step (team minted <= mined, so team <= 50% of all minted).
#[test]
fn state_machine_replays_bend_stages_with_the_invariant_at_every_step() {
    for case in lines("team_cases.jsonl") {
        let (mined, public, t) = (u(&case, "mined_public"), u(&case, "public_alloc"), u(&case, "team_alloc"));
        let mut s = Supply::create(public, t, 0).unwrap();
        assert_eq!(s.claimable(Class::Team), 0); // nothing minted for the team at creation
        for _ in 0..mined {
            s.mine(1).unwrap();
            assert!(s.invariant());
            let c = s.claimable(Class::Team);
            s.claim_vested(Class::Team, c).unwrap();
            assert!(s.invariant() && s.team_minted <= s.mined_total);
            assert!(s.team_minted as u128 * 2 <= s.total_minted());
        }
        assert_eq!(s.team_minted, vested_cap(mined, public, t).unwrap());
        assert_eq!(s.claim_vested(Class::Team, 1), Err(Refusal::OverClaim));
    }
}

/// FINAL profile (G 12:42 ET): 15% team / 35% investors / 50% public, i.e. team =
/// 3/10 and investors = 7/10 of the public allocation. Each Bend stage is scaled by
/// 10 so the shares are whole numbers (Bend's own cases have public allocations 16, 12
/// and 4, which do not divide into 3/10). Result: team vested == 3 x Bend's vested
/// amount x ... i.e. the aggregate team + investors equals Bend's vested_team x 10
/// EXACTLY at every stage, in the exact 3:7 proportion. Run through the state machine
/// with the invariants checked at every step.
#[test]
fn profile_15_35_50_matches_bend_aggregate_and_splits_3_to_7() {
    let mut matched = 0;
    let cases = lines("team_cases.jsonl");
    let bend: HashMap<String, Value> = lines("bend-team.jsonl")
        .into_iter().filter(|v| v.get("id").is_some()).map(|v| (v["id"].as_str().unwrap().to_string(), v)).collect();
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let (mined, public) = (u(case, "mined_public") * 10, u(case, "public_alloc") * 10);
        let (team_alloc, investor_alloc) = (public * 3 / 10, public * 7 / 10);
        let mut s = Supply::create(public, team_alloc, investor_alloc).unwrap();
        assert_eq!((s.team_minted, s.investor_minted), (0, 0));
        // mine in steps of 7 (and a remainder) with both classes claiming each time
        let mut left = mined;
        while left > 0 {
            let step = left.min(7);
            s.mine(step).unwrap();
            left -= step;
            for class in [Class::Team, Class::Investor] {
                let c = s.claimable(class);
                s.claim_vested(class, c).unwrap();
            }
            assert!(s.invariant());
            assert!(s.team_minted + s.investor_minted <= s.mined_total);
        }
        let vested_bend = u(&bend[id], "vested_team") * 10;
        assert_eq!(s.team_minted + s.investor_minted, vested_bend, "{id}: aggregate vs Bend x10");
        assert_eq!((s.team_minted * 10, s.investor_minted * 10), (mined * 3, mined * 7), "{id}: 3:7");
        matched += 1;
    }
    assert_eq!(matched, 9);
}

/// Unscaled Bend stages under 15/35 (public 16, 12, 4: shares are fractions): floors,
/// so team + investors <= Bend's aggregate, short by at most one unit per class, and
/// exactly equal at the `zero` and `end` stages. This is the rounding the plan states.
#[test]
fn profile_15_35_50_rounding_is_down_within_one_unit_per_class() {
    for case in lines("team_cases.jsonl") {
        let (mined, public) = (u(&case, "mined_public"), u(&case, "public_alloc"));
        let t = public * 3 / 10;
        let i = public - t; // integer split of the public allocation, remainder to investors
        let mut s = Supply::create(public, t, i).unwrap();
        s.mine(mined).unwrap();
        let (ct, ci) = (s.vested_cap(Class::Team), s.vested_cap(Class::Investor));
        assert!(ct + ci <= mined && mined - (ct + ci) <= 2);
        if mined == 0 || mined == public {
            assert_eq!(ct + ci, mined);
        }
    }
}

/// `split` at u64 width: parts + kept == vested for boundary amounts, and the
/// u16 `split_small` agrees with `split` on every u16 amount for a fixed share set.
#[test]
fn split_conserves_and_small_matches_wide() {
    for v in [0u64, 1, 9999, 10000, 12345, u64::MAX / 2, u64::MAX - 1, u64::MAX] {
        for shares in [vec![], vec![3500, 3500], vec![10000], vec![0, 0, 0], vec![3333, 3333, 3334]] {
            let (parts, kept) = split(v, &shares).unwrap();
            let sum: u128 = parts.iter().map(|&x| u128::from(x)).sum::<u128>() + u128::from(kept);
            assert_eq!(sum, u128::from(v));
        }
    }
    for v in 0..=u8::MAX {
        let (a, ak) = split(u64::from(v), &[3500, 3500, 1000]).unwrap();
        let (b, bk) = split_small(v, &[3500, 3500, 1000]).unwrap();
        assert_eq!(a.iter().map(|&x| x as u8).collect::<Vec<_>>(), b);
        assert_eq!(ak as u8, bk);
    }
}

/// 15/35/50 at production width and boundary values: max supply = 2 x public. The
/// invariants hold for random operation sequences (deterministic xorshift), and at the
/// end team = 30% and investors = 70% of the public allocation exactly.
#[test]
fn profile_15_35_50_random_sequences_keep_the_invariants_at_u64() {
    let mut x = 0x9E3779B97F4A7C15u64;
    let mut next = move || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
    for &public in &[10u64, 1_000_000, 1u64 << 40, (u64::MAX / 10) * 10 - 10] {
        let team = public / 10 * 3;
        let mut s = Supply::create(public, team, public - team).unwrap();
        for _ in 0..2000 {
            match next() % 3 {
                0 => { let r = next() % (public / 50 + 1); let _ = s.mine(r); }
                1 => { let c = s.claimable(Class::Team); let a = if next() % 2 == 0 { c } else { next() % (c + 1) }; s.claim_vested(Class::Team, a).unwrap(); }
                _ => { let c = s.claimable(Class::Investor); let a = next() % (c + 1); s.claim_vested(Class::Investor, a).unwrap(); }
            }
            assert!(s.invariant());
            // one over the cap is always refused
            let mut probe = s;
            let c = probe.claimable(Class::Team);
            assert_eq!(probe.claim_vested(Class::Team, c + 1), Err(Refusal::OverClaim));
            assert!(s.team_minted as u128 + s.investor_minted as u128 <= s.mined_total as u128);
            assert!(s.total_minted() <= 2 * public as u128);
        }
        let rest = public - s.mined_total;
        s.mine(rest).unwrap();
        for class in [Class::Team, Class::Investor] {
            let c = s.claimable(class);
            s.claim_vested(class, c).unwrap();
        }
        assert_eq!((s.team_minted, s.investor_minted), (team, public - team));
        assert_eq!(s.total_minted(), 2 * public as u128);
    }
}

/// 64-bit boundary values for the 50/50 cap formula (the Kani harness proves the
/// identity at 8 bits; u64 x u64 always fits u128): `vested_cap(m, P, P) == m`.
#[test]
fn cap_equals_formula_at_u64_boundaries() {
    let ps = [1u64, 2, 3, 15, 16, 12, 1 << 32, (1 << 63) - 1, 1 << 63, u64::MAX - 1, u64::MAX];
    for &p in &ps {
        for m in [0, 1, 2, p / 3, p / 2, p.saturating_sub(1), p] {
            if m <= p {
                assert_eq!(vested_cap(m, p, p), Ok(m));
                let mut s = Supply { public_alloc: p, team_alloc: p, investor_alloc: 0, mined_total: m, team_minted: 0, investor_minted: 0 };
                assert_eq!(s.claimable(Class::Team), m);
                assert!(s.claim_vested(Class::Team, m).is_ok());
                assert_eq!(s.claim_vested(Class::Team, 1), Err(Refusal::OverClaim));
                assert_eq!(s.claimable(Class::Investor), 0);
            }
        }
    }
    assert_eq!(vested_cap(1, 0, 0), Err(Refusal::ZeroAlloc));
    assert_eq!(vested_cap(5, 4, 4), Err(Refusal::MinedAboveAlloc));
    assert_eq!(vested_cap(1, 4, 5), Err(Refusal::TeamNotPublic));
}
