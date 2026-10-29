//! The roster and table-geometry artifacts (LJ-01; ADR 0001; grill log Q102, Q159): each is
//! generated from the module and checked in; regenerate with
//! `EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test lightning_blackjack_artifacts`.
//! Expected values are the table's published rules (Main 1 to 5,000, 1:1, natural 3:2, a fee
//! equal to the Main) and distances worked by hand.
use edge_table_server::games::lightning_blackjack::{
    geometry::{self, distance, Point},
    roster,
};

fn checked_in(file: &str, generated: &str) {
    let path = format!("{}/artifacts/{file}", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(&path, generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        on_disk == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test lightning_blackjack_artifacts"
    );
}

#[test]
fn the_roster_has_one_target_and_lists_the_fee_as_its_cost() {
    let artifact = roster::artifact();
    assert_eq!(artifact.game, "lightning-blackjack");
    assert_eq!(artifact.model_id, "lightning-blackjack-carry-v2-reshuffle");
    assert_eq!(artifact.targets.len(), 1);
    let main = &artifact.targets[0];
    assert_eq!(
        (main.id.as_str(), main.family.as_str(), main.label.as_str()),
        ("hand-1.main", "Main", "Main")
    );
    assert_eq!(main.limit, 500_000);
    let ratios: Vec<(&str, &str)> = main
        .payouts
        .iter()
        .map(|p| (p.result.as_str(), p.ratio.as_str()))
        .collect();
    assert_eq!(
        ratios,
        [
            ("win", "1:1"),
            ("natural", "3:2"),
            ("covered_win", "m:1"),
            // LJ-03: the leather prints "insurance 2:1" from here, settled by the crate.
            ("insurance", "2:1")
        ]
    );
    assert_eq!(main.fee_rate, "1", "the fee equals the Main");
    assert_eq!(artifact.costs.len(), 1);
    assert_eq!(artifact.costs[0].of, "hand-1.main");
    assert!(artifact
        .targets
        .iter()
        .all(|t| t.id != artifact.costs[0].id));
    assert_eq!(artifact.table.chips, [100, 200, 500, 2_500, 10_000, 50_000]);
    assert_eq!(
        (artifact.table.minimum, artifact.table.table_limit),
        (100, 500_000)
    );
}

#[test]
fn the_checked_in_roster_is_the_generated_one() {
    let generated = roster::artifact_json().unwrap_or_else(|e| unreachable!("{e}"));
    checked_in(roster::FILE, &generated);
}

#[test]
fn the_checked_in_geometry_is_the_generated_one() {
    let generated = geometry::artifact_json().unwrap_or_else(|e| unreachable!("{e}"));
    checked_in(geometry::FILE, &generated);
}

fn on_the_top(point: Point, width: f64, depth: f64) -> bool {
    point[0].abs() < width / 2.0 && point[2].abs() < depth / 2.0 && (0.0..0.15).contains(&point[1])
}

#[test]
fn every_position_lies_on_the_writing_table_where_the_brief_puts_it() {
    let g = geometry::artifact();
    assert_eq!(g.units, "metres");
    let (w, d) = (g.table.width, g.table.depth);
    let mut cards = vec![g.dealer.up, g.dealer.hole, g.shoe_mouth, g.discard, g.spot];
    for index in 0..6 {
        cards.push(g.hand.card(index));
        cards.push(g.split[0].card(index));
        cards.push(g.split[1].card(index));
        cards.push(g.dealer.draw.card(index));
    }
    for point in &cards {
        assert!(on_the_top(*point, w, d), "{point:?} is off the table");
    }
    // The shoe at the player's right and the tray at the left, both at the dealer's edge.
    assert!(g.shoe_mouth[0] > 0.3 && g.discard[0] < -0.3);
    assert!(g.shoe_mouth[2] < -0.2 && g.discard[2] < -0.2);
    // The dealer's cards behind the player's, the spot nearest the player.
    assert!(g.dealer.up[2] < g.hand.first[2] && g.hand.first[2] < g.spot[2]);
    // The reference's dealer spread (0.07 m) and draw step (0.021 m).
    assert!((distance(g.dealer.up, g.dealer.hole) - 0.07).abs() < 1e-9);
    assert!((distance(g.dealer.hole, g.dealer.draw.card(0)) - 0.021).abs() < 1e-9);
    // The two split hands stand apart by more than a card's width (63 mm) plus a fan.
    assert!(distance(g.split[0].first, g.split[1].first) > 0.063 + 0.021 * 3.0);
    assert_eq!(
        [
            g.hand.spot.as_str(),
            g.split[0].spot.as_str(),
            g.split[1].spot.as_str()
        ],
        ["hand-1/1", "hand-1/1", "hand-1/2"]
    );
}

#[test]
fn the_shoe_to_hand_distances_are_the_worked_ones() {
    let g = geometry::artifact();
    // Shoe mouth (0.56, 0.09, -0.33) to the first card (0, 0, 0.10): √(0.3136 + 0.0081 + 0.1849).
    assert!((distance(g.shoe_mouth, g.hand.card(0)) - 0.711_758).abs() < 1e-5);
    // To the up card (-0.035, 0, -0.20): √(0.354025 + 0.0081 + 0.0169).
    assert!((distance(g.shoe_mouth, g.dealer.up) - 0.615_650).abs() < 1e-5);
}
