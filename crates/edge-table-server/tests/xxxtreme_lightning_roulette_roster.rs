//! Stormglass Roulette's roster artifact (ADR 0003): 157 targets in the shared roulette
//! vocabulary, the wheel order, the strike range and the strike law summary. Expected values
//! are worked from the layout of a single-zero table and from the rule crate's draws, never
//! from the generator.
use craps_terminal::{
    economy::clock::{ScriptedClock, UnixTime},
    xxxtreme_lightning_roulette::rules::{Lightning, Round, Table, MODEL_ID},
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    games::xxxtreme_lightning_roulette::roster::{self, RosterArtifact},
    server::{Command, Identity, TableServer},
};
use std::collections::{BTreeMap, BTreeSet};

const GAME: &str = "xxxtreme-lightning-roulette";

fn artifact() -> RosterArtifact {
    roster::artifact()
}

fn pockets(id: &str) -> Vec<String> {
    artifact()
        .targets
        .iter()
        .find(|target| target.id == id)
        .unwrap_or_else(|| unreachable!("no target {id}"))
        .pockets
        .clone()
}

fn labels(numbers: &[&str]) -> Vec<String> {
    numbers.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn the_checked_in_artifact_equals_the_generator() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/artifacts/xxxtreme-lightning-roulette-roster.json"
    );
    let file = std::fs::read_to_string(path).unwrap_or_default();
    let generated = roster::artifact_json().unwrap_or_else(|e| unreachable!("json: {e}"));
    if std::env::var_os("XLR_WRITE_ROSTER").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("write: {e}"));
        return;
    }
    assert!(
        file == generated,
        "{path} is stale: rerun with XLR_WRITE_ROSTER=1"
    );
    let parsed: RosterArtifact =
        serde_json::from_str(&file).unwrap_or_else(|e| unreachable!("parse: {e}"));
    assert_eq!(parsed, artifact());
}

#[test]
fn lists_157_distinct_targets_of_a_single_zero_table() {
    let artifact = artifact();
    assert_eq!(artifact.game, GAME);
    assert_eq!(artifact.targets.len(), 157);
    let ids: BTreeSet<_> = artifact.targets.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), 157, "target ids are unique");
    let anchors: BTreeSet<_> = artifact.targets.iter().map(|t| t.anchor).collect();
    assert_eq!(
        anchors.len(),
        157,
        "every target has its own place on the felt"
    );
}

#[test]
fn counts_each_family_as_a_single_zero_table_has_it() {
    let mut families = BTreeMap::<&str, usize>::new();
    let artifact = artifact();
    for target in &artifact.targets {
        *families.entry(target.family.as_str()).or_default() += 1;
    }
    let expected = BTreeMap::from([
        ("Straight", 37),
        ("Split", 60),
        ("Street", 12),
        ("ZeroTrio", 2),
        ("ZeroFour", 1),
        ("Corner", 22),
        ("Line", 11),
        ("Column", 3),
        ("Dozen", 3),
        ("Red", 1),
        ("Black", 1),
        ("Even", 1),
        ("Odd", 1),
        ("Low", 1),
        ("High", 1),
    ]);
    assert_eq!(families, expected);
}

/// Every ID is in the shared roulette vocabulary (ADR 0003).
#[test]
fn every_id_is_in_the_shared_roulette_vocabulary() {
    let number = |s: &str| s.parse::<u8>().is_ok_and(|n| n <= 36);
    for target in artifact().targets {
        let id = target.id.as_str();
        let parts: Vec<&str> = id.split('-').collect();
        let ok = match parts.as_slice() {
            ["split", a, b] => {
                number(a) && number(b) && a.parse::<u8>().ok() < b.parse::<u8>().ok()
            }
            ["straight" | "street" | "corner" | "line" | "column" | "dozen", n] => number(n),
            ["zero", "street", "1" | "2"]
            | ["first", "four"]
            | ["red" | "black" | "even" | "odd" | "low" | "high"] => true,
            _ => false,
        };
        assert!(ok, "{id} is not in the shared vocabulary");
    }
}

#[test]
fn worked_examples_cover_the_pockets_of_the_layout() {
    assert_eq!(pockets("straight-0"), labels(&["0"]));
    assert_eq!(pockets("split-0-3"), labels(&["0", "3"]));
    assert_eq!(pockets("split-17-20"), labels(&["17", "20"]));
    assert_eq!(pockets("street-34"), labels(&["34", "35", "36"]));
    assert_eq!(pockets("zero-street-1"), labels(&["0", "1", "2"]));
    assert_eq!(pockets("zero-street-2"), labels(&["0", "2", "3"]));
    assert_eq!(pockets("first-four"), labels(&["0", "1", "2", "3"]));
    assert_eq!(pockets("corner-32"), labels(&["32", "33", "35", "36"]));
    assert_eq!(
        pockets("line-31"),
        labels(&["31", "32", "33", "34", "35", "36"])
    );
    assert_eq!(pockets("column-1").len(), 12);
    assert_eq!(pockets("column-1")[..2], labels(&["1", "4"]));
    assert_eq!(pockets("dozen-3")[0], "25");
    assert_eq!(pockets("red").len(), 18);
    assert!(pockets("red").contains(&"1".to_owned()));
    assert!(!pockets("black").contains(&"0".to_owned()));
    assert_eq!(pockets("low").len(), 18);
}

#[test]
fn payouts_and_limits_are_the_tables() {
    let find = |id: &str| {
        artifact()
            .targets
            .into_iter()
            .find(|t| t.id == id)
            .unwrap_or_else(|| unreachable!("{id}"))
    };
    // A straight up pays 19:1 unstruck at this table; every other family as a European table.
    for (id, payout, limit) in [
        ("straight-17", 19, 10_000),
        ("split-17-20", 17, 50_000),
        ("street-1", 11, 75_000),
        ("zero-street-2", 11, 75_000),
        ("first-four", 8, 100_000),
        ("corner-1", 8, 100_000),
        ("line-1", 5, 150_000),
        ("dozen-2", 2, 300_000),
        ("red", 1, 500_000),
    ] {
        let target = find(id);
        assert_eq!((target.payout, target.limit), (payout, limit), "{id}");
    }
    let table = artifact().table;
    assert_eq!(table.stake_quantum, 10);
    assert_eq!(table.table_limit, 12_500_000);
    assert_eq!(table.chips.first(), Some(&10));
    assert_eq!(table.chips.last(), Some(&50_000));
}

#[test]
fn the_wheel_is_the_european_order_starting_at_zero() {
    let wheel = artifact().wheel;
    assert_eq!(wheel.len(), 37);
    assert_eq!(wheel[..5], labels(&["0", "32", "15", "19", "4"]));
    assert_eq!(wheel.last().map(String::as_str), Some("26"));
    let distinct: BTreeSet<_> = wheel.iter().collect();
    assert_eq!(distinct.len(), 37);
}

/// The strike range equals the extremes of 100,000 seeded draws of the authored law, and
/// lies inside `Round::validate`'s range.
#[test]
fn the_strike_range_equals_the_extremes_of_seeded_draws() {
    let mut table = Table::new(20_261_014);
    let (mut low, mut high) = (u16::MAX, 0_u16);
    let mut most_struck = 0;
    for _ in 0..100_000 {
        let round = table.demonstration_round();
        most_struck = most_struck.max(round.lightning.len());
        for strike in &round.lightning {
            low = low.min(strike.multiplier);
            high = high.max(strike.multiplier);
        }
        for double in &round.doubles {
            low = low.min(double.first);
        }
    }
    let artifact = artifact();
    assert_eq!(artifact.strike_range, [low, high]);
    assert_eq!(artifact.strike_range, [50, 2000], "the worked range");
    let at = |multiplier| Round {
        number: 0,
        lightning: vec![Lightning {
            number: 7,
            multiplier,
        }],
        chains: vec![],
        doubles: vec![],
    };
    let [min, max] = artifact.strike_range;
    assert!(at(min).validate().is_ok() && at(max).validate().is_ok());
    assert!(at(min - 1).validate().is_err() && at(max + 1).validate().is_err());
    assert!(artifact.strike_law.struck_at_most >= most_struck);
    assert!(artifact.strike_law.struck_at_most <= 10, "validate's bound");
}

#[test]
fn the_strike_law_summary_publishes_supports_never_weights() {
    let law = artifact().strike_law;
    assert_eq!(law.strikes.count, [1, 5]);
    assert_eq!(
        law.strikes.values,
        [50, 100, 150, 200, 250, 300, 350, 400, 500]
    );
    assert_eq!(law.forks.count, [1, 5]);
    assert_eq!(law.forks.values, [50, 100]);
    assert_eq!(law.restrikes.eligible_from, 100);
    assert_eq!(law.restrikes.seconds, [500, 700, 1000, 1500]);
    assert_eq!(law.restrikes.at_most, 1);
    assert_eq!(law.struck_at_most, 10);
    let json = roster::artifact_json().unwrap_or_default();
    assert!(!json.contains("weight"), "no weight is published");
    let model = artifact().model;
    assert_eq!(model.id, MODEL_ID);
    assert_eq!(
        model.label,
        "EDGE's authored strike model (v1, 2026-10-14), not the reference's odds"
    );
}

/// Every one of the 157 targets, quoted alone through the local ledger, is priced.
#[test]
fn every_target_quoted_alone_is_priced() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let opened = server
        .execute("test", Command::OpenTable { game: GAME.into() })
        .to_json();
    assert!(opened["ok"].is_object(), "{opened}");
    for target in artifact().targets {
        let reply = server
            .execute(
                "test",
                Command::QuoteTarget {
                    target: target.id.clone(),
                },
            )
            .to_json();
        let quoted = &reply["ok"]["target"];
        assert_eq!(quoted["id"], target.id.as_str(), "{reply}");
        assert_eq!(quoted["payout"], target.payout, "{reply}");
        // Every XLR payout is a whole `n:1`, so the quote carries no `payout_line`.
        assert!(quoted.get("payout_line").is_none(), "{reply}");
        assert!(
            quoted["cost"]["expected_cost"].is_string(),
            "{} is priced: {reply}",
            target.id
        );
        assert_eq!(quoted["admissibility"]["ok"], true, "{reply}");
    }
}

/// Codex review of 03849282, B1: the largest chip is offered, and a straight up's maximum is
/// 10,000. Quoting the straight with that chip prices the chip as `place` stakes it (clamped
/// to the target's maximum) instead of failing the ledger's book validation. On the
/// development ledger (balance 100,000) a 10,000 straight exceeds the A1 single-book profit
/// limit, so the priced quote carries an A1 refusal rather than admissibility `ok`.
#[test]
fn a_chip_above_a_targets_maximum_quotes_the_clamped_stake() {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    let opened = server
        .execute("test", Command::OpenTable { game: GAME.into() })
        .to_json();
    assert!(opened["ok"].is_object(), "{opened}");
    let selected = server
        .execute("test", Command::SelectChip { value: 50_000 })
        .to_json();
    assert!(selected.get("refused").is_none(), "{selected}");
    let reply = server
        .execute(
            "test",
            Command::QuoteTarget {
                target: "straight-17".into(),
            },
        )
        .to_json();
    let quoted = &reply["ok"]["target"];
    assert_eq!(quoted["limit"], 10_000, "{reply}");
    assert_eq!(quoted["cost"]["stake"], 10_000, "{reply}");
    assert!(quoted["cost"]["expected_cost"].is_string(), "{reply}");
    assert_eq!(quoted["admissibility"]["refused"]["rule"], "A1", "{reply}");
}
