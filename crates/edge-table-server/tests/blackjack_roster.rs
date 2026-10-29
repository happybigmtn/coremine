//! Blackjack's roster artifact (BJ ADR 0001): fifteen targets, five spots by three bets, with
//! the economy's families, the crate's limits and the side bets' payout tables from the
//! crate's own payout functions.
use craps_terminal::blackjack::rules::Bet;
use edge_table_server::games::blackjack::roster;

#[test]
fn lists_fifteen_targets_spot_by_spot_main_first() {
    let artifact = roster::artifact();
    assert_eq!(artifact.game, "blackjack");
    let ids: Vec<&str> = artifact.targets.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), 15);
    assert_eq!(
        ids[..3],
        ["hand-1.main", "hand-1.perfect-pairs", "hand-1.21-plus-3"]
    );
    assert_eq!(ids[14], "hand-5.21-plus-3");
    for target in &artifact.targets {
        let (seat, bet) =
            roster::target(&target.id).unwrap_or_else(|| unreachable!("{}", target.id));
        assert_eq!(roster::target_id(seat, bet), target.id);
        assert_eq!(target.limit, bet.maximum());
        assert_eq!(target.minimum, 50);
    }
}

/// BJ-03: the artifact is the browser's shape (`web/src/games/blackjack/roster.ts`): the
/// table's quantum, limit and chips; each target's family, label, limits, printed payout lines
/// and logical anchor `{spot, kind}`.
#[test]
fn the_artifact_is_the_shape_the_browser_reads() {
    let json: serde_json::Value =
        serde_json::from_str(&roster::artifact_json().unwrap_or_default()).unwrap_or_default();
    assert_eq!(json["schema"], 1);
    assert_eq!(json["game"], "blackjack");
    assert!(json["source"]
        .as_str()
        .is_some_and(|s| s.contains("blackjack")));
    assert_eq!(json["table"]["stake_quantum"], 50);
    assert_eq!(json["table"]["table_limit"], 5 * (500_000 + 2 * 50_000));
    assert_eq!(
        json["table"]["chips"],
        serde_json::json!([50, 100, 200, 500, 2_500, 10_000])
    );
    let t = &json["targets"];
    assert_eq!(
        t[0],
        serde_json::json!({
            "id": "hand-1.main", "family": "Main", "label": "Main",
            "minimum": 50, "limit": 500_000,
            "printed": [
                {"name": "Blackjack", "pays": 3, "per": 2},
                {"name": "Win", "pays": 1, "per": 1},
            ],
            "anchor": {"spot": 1, "kind": "main"},
        })
    );
    assert_eq!(
        t[4],
        serde_json::json!({
            "id": "hand-2.perfect-pairs", "family": "PerfectPairs", "label": "PAIRS",
            "minimum": 50, "limit": 50_000,
            "printed": [
                {"name": "Mixed pair", "pays": 6, "per": 1},
                {"name": "Coloured pair", "pays": 12, "per": 1},
                {"name": "Same-suit pair", "pays": 25, "per": 1},
            ],
            "anchor": {"spot": 2, "kind": "pairs"},
        })
    );
    assert_eq!(
        t[14]["anchor"],
        serde_json::json!({"spot": 5, "kind": "trio"})
    );
    assert_eq!(
        t[14]["printed"],
        serde_json::json!([
            {"name": "Flush", "pays": 5, "per": 1},
            {"name": "Straight", "pays": 10, "per": 1},
            {"name": "Three of a kind", "pays": 30, "per": 1},
            {"name": "Straight flush", "pays": 40, "per": 1},
            {"name": "Suited three of a kind", "pays": 100, "per": 1},
        ])
    );
}

#[test]
fn reads_only_its_own_spelling_of_a_target() {
    for id in [
        "hand-0.main",
        "hand-6.main",
        "hand-01.main",
        "hand-1.pairs",
        "spot-1.main",
        "hand-1",
    ] {
        assert_eq!(roster::target(id), None, "{id}");
    }
    assert_eq!(
        roster::target("hand-3.21-plus-3"),
        Some((2, Bet::TwentyOneThree))
    );
}

#[test]
fn the_side_bets_pay_what_the_crate_pays() {
    let ratios = |bet| -> Vec<(i64, i64)> {
        roster::payouts(bet)
            .iter()
            .map(|line| (line.pays, line.per))
            .collect()
    };
    assert_eq!(ratios(Bet::PerfectPairs), [(6, 1), (12, 1), (25, 1)]);
    assert_eq!(
        ratios(Bet::TwentyOneThree),
        [(5, 1), (10, 1), (30, 1), (40, 1), (100, 1)]
    );
    // The Main's lines come from the crate's own settlement of a natural and a win.
    assert_eq!(ratios(Bet::Main), [(3, 2), (1, 1)]);
}

#[test]
fn the_checked_in_artifact_is_the_generated_one() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/artifacts/blackjack-roster.json"
    );
    let generated = roster::artifact_json().unwrap_or_else(|e| unreachable!("{e}"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let checked_in = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test blackjack_roster"
    );
}
