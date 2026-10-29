//! The American Roulette roster artifact: 159 targets, each with the pockets it covers, its
//! payout and its board-space anchor. Expected values are worked from the layout of an
//! American table, not from the code that generates the artifact.
use craps_terminal::american_roulette::rules::{Pocket, Round};
use edge_table_server::american_roulette::roster::{self, RosterArtifact};
use std::collections::{BTreeMap, BTreeSet};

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
fn lists_159_distinct_targets() {
    let artifact = artifact();
    assert_eq!(artifact.game, "american-roulette");
    assert_eq!(artifact.targets.len(), 159);
    let ids: BTreeSet<_> = artifact.targets.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), 159, "target ids are unique");
}

#[test]
fn counts_each_family_as_an_american_table_has_it() {
    let mut families = BTreeMap::<&str, usize>::new();
    let artifact = artifact();
    for target in &artifact.targets {
        *families.entry(target.family.as_str()).or_default() += 1;
    }
    let expected = BTreeMap::from([
        ("Straight", 38),
        ("Split", 60),
        ("Street", 12),
        ("ZeroStreet", 3),
        ("Five", 1),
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

#[test]
fn worked_examples_cover_the_pockets_of_the_layout() {
    assert_eq!(pockets("straight-00"), labels(&["00"]));
    assert_eq!(pockets("straight-0"), labels(&["0"]));
    assert_eq!(pockets("split-0-00"), labels(&["0", "00"]));
    assert_eq!(pockets("split-00-3"), labels(&["00", "3"]));
    assert_eq!(pockets("split-17-20"), labels(&["17", "20"]));
    assert_eq!(pockets("street-34"), labels(&["34", "35", "36"]));
    assert_eq!(pockets("zero-street-1"), labels(&["0", "1", "2"]));
    assert_eq!(pockets("zero-street-2"), labels(&["00", "2", "3"]));
    assert_eq!(pockets("zero-street-3"), labels(&["0", "00", "2"]));
    assert_eq!(pockets("corner-1"), labels(&["1", "2", "4", "5"]));
    assert_eq!(pockets("corner-32"), labels(&["32", "33", "35", "36"]));
    assert_eq!(pockets("five"), labels(&["0", "00", "1", "2", "3"]));
    assert_eq!(
        pockets("line-31"),
        labels(&["31", "32", "33", "34", "35", "36"])
    );
    assert_eq!(
        pockets("column-1"),
        labels(&["1", "4", "7", "10", "13", "16", "19", "22", "25", "28", "31", "34"])
    );
    assert_eq!(
        pockets("dozen-3"),
        labels(&["25", "26", "27", "28", "29", "30", "31", "32", "33", "34", "35", "36"])
    );
    assert_eq!(
        pockets("red"),
        labels(&[
            "1", "3", "5", "7", "9", "12", "14", "16", "18", "19", "21", "23", "25", "27", "30",
            "32", "34", "36"
        ])
    );
}

#[test]
fn every_pocket_is_covered_by_the_targets_an_american_table_offers_it() {
    let artifact = artifact();
    let covering = |label: &str| {
        artifact
            .targets
            .iter()
            .filter(|target| target.pockets.iter().any(|p| p == label))
            .count()
    };
    // 0: its straight, 0/1, 0/00, the two zero streets holding it and the five.
    assert_eq!(covering("0"), 6);
    assert_eq!(covering("00"), 6);
    // 17: straight, four splits, street, four corners, two lines, column, dozen,
    // black, odd and 1–18.
    assert_eq!(covering("17"), 17);
    // 1: straight, 1/2, 1/4, 0/1, street, zero street 0/1/2, corner, five, line,
    // column, dozen, red, odd, 1–18.
    assert_eq!(covering("1"), 14);
}

#[test]
fn zero_and_double_zero_stay_apart_everywhere() {
    for target in artifact().targets {
        let zero = target.pockets.iter().any(|p| p == "0");
        let double = target.pockets.iter().any(|p| p == "00");
        let outside = target.payout <= 2;
        assert!(
            !(outside && (zero || double)),
            "{} is an outside bet covering a zero",
            target.id
        );
    }
    assert_ne!(pockets("straight-0"), pockets("straight-00"));
}

#[test]
fn covered_pockets_are_exactly_the_pockets_that_settle_as_wins() {
    let artifact = artifact();
    for target in &artifact.targets {
        let bet = roster::bet(&target.id).unwrap_or_else(|| unreachable!("{}", target.id));
        let winners: Vec<String> = (0..38)
            .map(Pocket::from_index)
            .filter(|pocket| Round { number: *pocket }.return_multiple(bet) > 0)
            .map(Pocket::label)
            .collect();
        let mut covered = target.pockets.clone();
        covered.sort();
        let mut winners = winners;
        winners.sort();
        assert_eq!(covered, winners, "{}", target.id);
        assert_eq!(
            target.payout + 1,
            Round {
                number: pocket(&target.pockets[0])
            }
            .return_multiple(bet),
            "{}",
            target.id
        );
    }
}

fn pocket(label: &str) -> Pocket {
    if label == "00" {
        Pocket::DoubleZero
    } else {
        Pocket::Number(label.parse().unwrap_or_else(|_| unreachable!("{label}")))
    }
}

#[test]
fn payouts_follow_the_pocket_count() {
    for target in artifact().targets {
        let expected = match target.pockets.len() {
            1 => 35,
            2 => 17,
            3 => 11,
            4 => 8,
            5 => 6,
            6 => 5,
            12 => 2,
            18 => 1,
            other => unreachable!("{} covers {other} pockets", target.id),
        };
        assert_eq!(target.payout, expected, "{}", target.id);
    }
}

#[test]
fn board_anchors_are_distinct_keys() {
    let artifact = artifact();
    let anchors: BTreeSet<_> = artifact.targets.iter().map(|t| t.anchor).collect();
    assert_eq!(anchors.len(), 159);
    let anchor = |id: &str| {
        artifact
            .targets
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.anchor)
    };
    assert_eq!(anchor("straight-00"), Some([0, 0]));
    assert_eq!(anchor("straight-0"), Some([0, 4]));
    assert_eq!(anchor("split-0-00"), Some([0, 2]));
}

#[test]
fn ids_round_trip_through_the_rules_roster() {
    for target in artifact().targets {
        let bet = roster::bet(&target.id).unwrap_or_else(|| unreachable!("{}", target.id));
        assert_eq!(roster::target_id(bet), target.id);
    }
    assert_eq!(roster::bet("straight-37"), None);
    assert_eq!(roster::bet("split-1-3"), None);
}

#[test]
fn the_checked_in_artifact_is_the_generated_one() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/artifacts/american-roulette-roster.json"
    );
    let generated = roster::artifact_json().unwrap_or_else(|e| unreachable!("{e}"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let checked_in = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test roster_artifact"
    );
}

#[test]
fn the_wheel_is_the_double_zero_order_from_zero() {
    // Printed art for the roulette wheel kit (seam S11): the order of the rule crate's wheel,
    // read off an American wheel clockwise from 0.
    let wheel = artifact().wheel;
    assert_eq!(wheel.len(), 38);
    assert_eq!(wheel[..5], labels(&["0", "28", "9", "26", "30"]));
    assert_eq!(wheel[19], "00");
    assert_eq!(wheel.last().map(String::as_str), Some("2"));
    let distinct: BTreeSet<_> = wheel.iter().collect();
    assert_eq!(distinct.len(), 38);
}
