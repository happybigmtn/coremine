//! DT-01: Meridian Dragon Tiger's roster artifact (spec "The slot and the module"; grill Q18,
//! Q24, Q25, Q70, Q71, F17). Expected values come from the table's published rules (brief §5,
//! grill Q20 and Q24), and are checked against the rule crate's `Bet`, never derived from the
//! code that writes the artifact.
use craps_terminal::baccarat::rules::Card;
use craps_terminal::dragon_tiger::rules::{settle_book, Bet, Round, CHIPS, STAKE_QUANTUM};
use edge_table_server::games::dragon_tiger::roster::{self, RosterArtifact, RosterTarget};
use std::collections::BTreeMap;

fn artifact() -> RosterArtifact {
    roster::artifact()
}

fn target(id: &str) -> RosterTarget {
    artifact()
        .targets
        .into_iter()
        .find(|target| target.id == id)
        .unwrap_or_else(|| unreachable!("no target {id}"))
}

#[test]
fn lists_the_four_targets_in_felt_order_with_the_crates_serde_names() {
    let ids: Vec<String> = artifact().targets.into_iter().map(|t| t.id).collect();
    assert_eq!(ids, ["dragon", "tiger", "tie", "suited_tie"]);
    for bet in Bet::ALL {
        let serde = serde_json::to_value(bet).unwrap_or_default();
        assert_eq!(
            serde.as_str(),
            Some(roster::target_id(bet)),
            "{bet:?} keeps the crate's serde name"
        );
        assert_eq!(roster::bet(roster::target_id(bet)), Some(bet));
    }
    assert_eq!(roster::bet("banker"), None);
}

#[test]
fn names_payouts_and_limits_are_the_tables() {
    let expected = [
        ("dragon", "Dragon", 1, "1:1 · half back on a tie", 500_000),
        ("tiger", "Tiger", 1, "1:1 · half back on a tie", 500_000),
        ("tie", "Tie", 11, "11:1", 100_000),
        ("suited_tie", "Suited Tie", 50, "50:1", 50_000),
    ];
    for (id, name, payout, line, limit) in expected {
        let target = target(id);
        assert_eq!(target.name, name);
        assert_eq!(
            roster::payout(roster::bet(id).unwrap_or(Bet::Dragon)),
            payout,
            "{id} payout"
        );
        assert_eq!(target.payout_line, line, "{id} payout line");
        assert_eq!(target.limit, limit, "{id} limit");
        assert_eq!(target.minimum, 50, "{id} minimum");
        assert!(!target.note.is_empty(), "{id} has an EDGE note");
    }
}

/// The ratios agree with the crate: its `Bet::ratio` names the same `n:1` and the same
/// half-back rule, its `Bet::max` the limit, and `settle_book` pays `payout + 1` times the
/// stake on a win.
#[test]
fn agrees_with_the_rule_crate() {
    let card = |rank, suit| Card { rank, suit };
    let wins = |bet: Bet| match bet {
        Bet::Dragon => Round {
            dragon: card(9, 0),
            tiger: card(4, 1),
        },
        Bet::Tiger => Round {
            dragon: card(4, 1),
            tiger: card(9, 0),
        },
        Bet::Tie => Round {
            dragon: card(7, 0),
            tiger: card(7, 2),
        },
        Bet::SuitedTie => Round {
            dragon: card(7, 3),
            tiger: card(7, 3),
        },
    };
    for bet in Bet::ALL {
        let target = target(roster::target_id(bet));
        let crate_ratio = bet.ratio();
        let crate_n = crate_ratio.split(" ·").next().unwrap_or_default();
        let our_n = target.payout_line.split(" ·").next().unwrap_or_default();
        assert_eq!(our_n, crate_n, "{bet:?} ratio");
        assert_eq!(
            target.payout_line.contains("half back"),
            crate_ratio.contains("half"),
            "{bet:?} half-back rule"
        );
        assert_eq!(target.limit, bet.max());
        assert_eq!(
            target.family,
            craps_terminal::dragon_tiger::economy::family(bet)
        );
        let book = BTreeMap::from([(bet, 200)]);
        let paid = settle_book(&book, wins(bet)).unwrap_or_default();
        assert_eq!(paid[0].gross, 200 * (i64::from(roster::payout(bet)) + 1));
    }
}

#[test]
fn carries_the_tables_stake_rules_and_chips() {
    let table = artifact().table;
    assert_eq!(table.stake_quantum, 50);
    assert_eq!(table.stake_quantum, STAKE_QUANTUM);
    assert_eq!(table.chips, [50, 100, 200, 500, 2_500, 10_000, 50_000]);
    assert_eq!(table.chips, CHIPS);
    assert_eq!(table.default_chip, 100);
    assert_eq!(table.table_limit, 1_150_000, "the sum of the target maxima");
}

/// Focus moves on the felt (brief §5 "The felt"): Dragon left, Tiger right, Tie on the
/// meridian between them, Suited Tie below Tie, nearer the player.
#[test]
fn spatial_neighbours_follow_the_felt() {
    let n = |id: &str| target(id).neighbours;
    let dragon = n("dragon");
    assert_eq!(dragon.right.as_deref(), Some("tie"));
    assert_eq!(dragon.left, None);
    assert_eq!(dragon.down.as_deref(), Some("suited_tie"));
    let tie = n("tie");
    assert_eq!(tie.left.as_deref(), Some("dragon"));
    assert_eq!(tie.right.as_deref(), Some("tiger"));
    assert_eq!(tie.down.as_deref(), Some("suited_tie"));
    assert_eq!(tie.up, None);
    let suited = n("suited_tie");
    assert_eq!(suited.up.as_deref(), Some("tie"));
    assert_eq!(suited.down, None);
    let tiger = n("tiger");
    assert_eq!(tiger.left.as_deref(), Some("tie"));
    assert_eq!(tiger.right, None);
    // Every move has its way back.
    for t in artifact().targets {
        let back = |to: &Option<String>, side: fn(&RosterTarget) -> Option<String>| {
            if let Some(to) = to {
                let there = target(to);
                assert!(side(&there).is_some(), "{} → {to} has no move back", t.id);
            }
        };
        back(&t.neighbours.right, |x| x.neighbours.left.clone());
        back(&t.neighbours.left, |x| x.neighbours.right.clone());
        back(&t.neighbours.down, |x| x.neighbours.up.clone());
        back(&t.neighbours.up, |x| x.neighbours.down.clone());
    }
}

#[test]
fn the_checked_in_artifact_is_current() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/artifacts/dragon-tiger-roster.json"
    );
    let generated = roster::artifact_json().unwrap_or_else(|e| unreachable!("{e}"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let checked_in = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test dragon_tiger_roster"
    );
    let parsed: RosterArtifact =
        serde_json::from_str(&checked_in).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(parsed, artifact());
}

/// Even-odd point in polygon, millimetres.
fn inside(p: [i32; 2], poly: &[[i32; 2]]) -> bool {
    let (px, pz) = (f64::from(p[0]), f64::from(p[1]));
    let mut hit = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, zi) = (f64::from(poly[i][0]), f64::from(poly[i][1]));
        let (xj, zj) = (f64::from(poly[j][0]), f64::from(poly[j][1]));
        if (zi > pz) != (zj > pz) && px < (xj - xi) * (pz - zi) / (zj - zi) + xi {
            hit = !hit;
        }
        j = i;
    }
    hit
}

fn width(poly: &[[i32; 2]]) -> i32 {
    let xs = poly.iter().map(|p| p[0]);
    xs.clone().max().unwrap_or_default() - xs.min().unwrap_or_default()
}

/// F17 (DT-03): each target's hit area travels with the roster, as a polygon on the felt in
/// millimetres (x to the player's right of the meridian, z toward the player). Brief §5:
/// Dragon's half-ellipse left of the meridian, Tiger's right, Tie and Suited Tie lozenges on
/// the meridian, Suited Tie nearer the player, each tie at least 0.6 of a main spot's width;
/// no two areas overlap.
#[test]
fn every_target_carries_its_hit_polygon_on_the_felt() {
    let hit = |id: &str| target(id).hit;
    let (dragon, tiger, tie, suited) = (hit("dragon"), hit("tiger"), hit("tie"), hit("suited_tie"));
    for (id, poly) in [
        ("dragon", &dragon),
        ("tiger", &tiger),
        ("tie", &tie),
        ("suited_tie", &suited),
    ] {
        assert!(poly.len() >= 6, "{id} has a polygon");
    }
    assert!(
        dragon.iter().all(|p| p[0] < 0),
        "Dragon left of the meridian"
    );
    assert!(
        tiger.iter().all(|p| p[0] > 0),
        "Tiger right of the meridian"
    );
    let mirrored: Vec<[i32; 2]> = dragon.iter().map(|p| [-p[0], p[1]]).collect();
    assert_eq!(tiger, mirrored, "Tiger mirrors Dragon about the meridian");
    for (id, poly) in [("tie", &tie), ("suited_tie", &suited)] {
        let lo = poly.iter().map(|p| p[0]).min().unwrap_or_default();
        let hi = poly.iter().map(|p| p[0]).max().unwrap_or_default();
        assert_eq!(lo, -hi, "{id} straddles the meridian");
        assert!(
            f64::from(width(poly)) >= 0.6 * f64::from(width(&dragon)),
            "{id} at least 0.6 of a main spot's width"
        );
    }
    let centre_z = |poly: &[[i32; 2]]| {
        let zs = poly.iter().map(|p| p[1]);
        zs.clone().min().unwrap_or_default() + zs.max().unwrap_or_default()
    };
    assert!(
        centre_z(&suited) > centre_z(&tie),
        "Suited Tie nearer the player"
    );
    let all = [&dragon, &tiger, &tie, &suited];
    for (a, pa) in all.iter().enumerate() {
        for (b, pb) in all.iter().enumerate() {
            if a != b {
                assert!(
                    !pa.iter().any(|p| inside(*p, pb)),
                    "areas {a} and {b} overlap"
                );
            }
        }
    }
}
