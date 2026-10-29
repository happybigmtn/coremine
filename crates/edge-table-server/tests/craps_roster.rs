//! Craps' roster artifact: every `Bet::all()` target with its stable ID, and the templates
//! that derive contract and odds targets.
use edge_table_server::games::craps::roster;

#[test]
fn the_roster_lists_every_base_target_by_its_rule_crate_id() {
    let artifact = roster::artifact();
    assert_eq!(artifact.game, "craps");
    assert_eq!(artifact.targets.len(), 28);
    let ids: Vec<&str> = artifact.targets.iter().map(|t| t.id.as_str()).collect();
    for id in [
        "craps.pass",
        "craps.dont-come",
        "craps.win.6",
        "craps.lose.10",
        "craps.hardway.8",
        "craps.field",
        "craps.ce",
    ] {
        assert!(ids.contains(&id), "{id} missing");
    }
    let place6 = artifact
        .targets
        .iter()
        .find(|t| t.id == "craps.win.6")
        .unwrap_or_else(|| unreachable!());
    assert_eq!(place6.family, "Win");
    assert_eq!(place6.ratio, "7:6");
    assert_eq!(place6.limit, 500_000);
}

#[test]
fn the_roster_declares_contract_and_odds_templates() {
    let artifact = roster::artifact();
    let templates: Vec<(&str, &str)> = artifact
        .templates
        .iter()
        .map(|t| (t.kind.as_str(), t.pattern.as_str()))
        .collect();
    assert!(templates.contains(&("contract", "craps.come.{point}")));
    assert!(templates.contains(&("contract", "craps.dont-come.{point}")));
    assert!(templates.contains(&("contract", "craps.come.{point}.{ordinal}")));
    assert!(templates.contains(&("odds", "{contract}.odds")));
}

#[test]
fn the_checked_in_artifact_matches_the_generated_one() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/artifacts/craps-roster.json");
    let generated = roster::artifact_json().unwrap_or_else(|e| unreachable!("{e:?}"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("{e:?}"));
    }
    let checked_in = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test craps_roster"
    );
}

#[test]
fn every_target_id_reads_back_to_its_bet() {
    for target in roster::artifact().targets {
        let bet = roster::bet(&target.id).unwrap_or_else(|| unreachable!());
        assert_eq!(bet.target_id(), target.id);
    }
    assert_eq!(roster::bet("craps.win.7"), None);
    assert_eq!(roster::bet("craps.come.6"), None);
}
