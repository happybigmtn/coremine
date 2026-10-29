//! Baccarat's roster artifact (seam S3; grill Q17-Q26): the ten targets under their protocol
//! IDs, with the rule crate's names, printed payouts, limits and constraint and the economy's
//! families, checked in as generated.
use craps_terminal::baccarat::{economy, rules::Bet};
use edge_table_server::games::baccarat::roster;

#[test]
fn the_roster_has_the_ten_targets_under_their_ids() {
    let ids: Vec<&str> = roster::artifact().targets.iter().map(|t| t.id).collect();
    assert_eq!(
        ids,
        [
            "player",
            "banker",
            "tie",
            "player_pair",
            "banker_pair",
            "perfect_pair",
            "either_pair",
            "player_bonus",
            "banker_bonus",
            "super_six"
        ]
    );
    let banker = &roster::artifact().targets[1];
    assert_eq!(banker.payout_line, "0.95:1");
    assert_eq!((banker.min, banker.max), (100, 1_000_000));
    let perfect = &roster::artifact().targets[5];
    assert_eq!(perfect.payout_line, "25:1 / 200:1");
    assert!(perfect.constrained);
    assert_eq!(perfect.family, "PerfectPair");
}

#[test]
fn ids_round_trip_and_families_are_the_economys() {
    for bet in Bet::ALL {
        let id = roster::target_id(bet);
        assert_eq!(roster::bet(id), Some(bet), "{id}");
    }
    for target in roster::artifact().targets {
        let bet = roster::bet(target.id).unwrap_or_else(|| unreachable!("{}", target.id));
        assert_eq!(target.family, economy::family(bet));
        assert_eq!(target.payout_line, bet.ratio());
        assert_eq!((target.min, target.max), bet.limits());
    }
    assert_eq!(roster::bet("dragon"), None);
}

#[test]
fn the_checked_in_artifact_is_the_generated_one() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/artifacts/baccarat-roster.json"
    );
    let generated = roster::artifact_json().unwrap_or_else(|e| unreachable!("{e}"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let checked_in = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test baccarat_roster"
    );
}

/// Q110: each mode's targets and printed lines are the crate's: the mode it refuses Banker
/// Six in, Banker's commission and its six as `payout` pays them, every other line `ratio()`.
#[test]
fn each_modes_targets_and_printed_lines_are_the_crates() {
    let artifact = roster::artifact();
    let modes: Vec<&str> = artifact.modes.iter().map(|m| m.id).collect();
    assert_eq!(modes, ["commission", "no_commission"]);
    let line = |mode: usize, id: &str| {
        artifact.modes[mode]
            .targets
            .iter()
            .find(|t| t.id == id)
            .map(|t| (t.printed.clone(), t.note.clone()))
    };
    assert_eq!(artifact.modes[0].targets.len(), 9);
    assert_eq!(line(0, "super_six"), None);
    assert_eq!(artifact.modes[1].targets.len(), 10);
    assert_eq!(
        line(0, "banker"),
        Some(("0.95:1".into(), Some("COMMISSION 5%".into())))
    );
    assert_eq!(
        line(1, "banker"),
        Some(("1:1".into(), Some("SIX PAYS 1:2".into())))
    );
    for mode in &artifact.modes {
        for target in &mode.targets {
            let bet = roster::bet(target.id).unwrap_or_else(|| unreachable!("{}", target.id));
            if bet != Bet::Banker {
                assert_eq!(target.printed, bet.ratio(), "{}", target.id);
                assert_eq!(target.note, None);
            }
        }
    }
}

/// The allowance the artifact prints is the crate's: half of Player, Banker and Tie, and no
/// other target counts towards it.
#[test]
fn the_allowance_is_the_crates() {
    use craps_terminal::baccarat::rules::Table;
    let perfect = &roster::artifact().targets[5];
    let allowance = perfect.allowance.clone().unwrap_or_else(|| unreachable!());
    assert_eq!((allowance.numerator, allowance.denominator), (1, 2));
    assert_eq!(allowance.of, ["player", "banker", "tie"]);
    for main in [Bet::Player, Bet::Banker, Bet::Tie] {
        let mut table = Table::new(1);
        table
            .place(main, 200)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let quote = table
            .quote(Bet::PerfectPair, 500)
            .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(quote.effective, 100, "{main:?}");
    }
    let mut table = Table::new(1);
    table
        .place(Bet::PlayerPair, 200)
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert!(
        table.quote(Bet::PerfectPair, 50).is_err(),
        "a pair is no main"
    );
    assert!(roster::artifact()
        .targets
        .iter()
        .all(|t| t.allowance.is_some() == t.constrained));
}
