//! Touchstone's roster artifact (grill Q19, Q57, Q75, C24): the five targets with
//! their names, base ratios, printed payout lines and limits. Expected values are the table's
//! printed rules, not the generator's code.
use edge_table_server::games::golden_wealth_baccarat::{
    boosted::roster::{self, RosterArtifact},
    profile::PROFILE,
};

fn artifact() -> RosterArtifact {
    roster::artifact(PROFILE.rules)
}

#[test]
fn lists_the_five_targets_with_their_lines_and_limits() {
    let artifact = artifact();
    assert_eq!(artifact.game, "golden-wealth-baccarat");
    let rows: Vec<(&str, &str, u16, &str, i64)> = artifact
        .targets
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.name.as_str(),
                t.payout,
                t.printed.as_str(),
                t.limit,
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("player", "Player", 1, "1:1", 200_000),
            ("banker", "Banker", 1, "0.95:1", 200_000),
            ("tie", "Tie", 5, "5:1", 25_000),
            ("player_pair", "Player Pair", 9, "9:1", 50_000),
            ("banker_pair", "Banker Pair", 9, "9:1", 50_000),
        ]
    );
    assert_eq!(
        artifact.table.chips,
        vec![100, 200, 500, 2_500, 10_000, 50_000, 100_000]
    );
    assert_eq!(artifact.table.stake_quantum, 100);
    assert_eq!(artifact.table.table_limit, 525_000);
    assert_eq!(artifact.table.fee_divisor, 5);
    assert_eq!(artifact.table.profit_cap, 50_000_000);
}

#[test]
fn ids_round_trip_through_the_roster() {
    for target in artifact().targets {
        let bet = roster::bet(&target.id).unwrap_or_else(|| unreachable!("{}", target.id));
        assert_eq!(roster::target_id(bet), target.id);
    }
    assert_eq!(roster::bet("dragon"), None);
}

#[test]
fn the_checked_in_artifact_is_the_generated_one() {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), PROFILE.roster_artifact);
    let generated = roster::artifact_json(PROFILE.rules).unwrap_or_else(|e| unreachable!("{e}"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(&path, &generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let checked_in = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test golden_wealth_baccarat_roster"
    );
}
