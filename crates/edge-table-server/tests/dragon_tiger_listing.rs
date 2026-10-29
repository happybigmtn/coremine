//! DT-02: the registered slot is a playable, table-drawn local game.
use edge_table_server::game::{Draws, GameRegistry};

#[test]
fn walking_skeleton_opens_the_registered_table() {
    let games = GameRegistry::standard();
    let listing = games
        .listing("dragon-tiger")
        .unwrap_or_else(|| unreachable!("slot"));
    assert!(
        listing.available,
        "{}",
        listing.reason.as_deref().unwrap_or_default()
    );
    assert_eq!(listing.name, "Meridian Dragon Tiger");
    let table = games
        .open("dragon-tiger")
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert_eq!(table.draws(), Draws::Table);
    assert!(!listing.runs.available);
    assert!(!listing.projection.available);
    // An agent's examples are the roster's own targets (CR-S6-1), each one `place` takes.
    assert_eq!(listing.targets, ["dragon", "tiger", "tie", "suited_tie"]);
}
