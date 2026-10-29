//! Quote and command explanations agree at the module seam.
use edge_table_server::{
    game::{GameCommand, GameModule, OpenContext},
    games::golden_wealth_baccarat::{boosted::module::BoostedTable, profile::PROFILE},
    protocol::Unit,
};

#[test]
fn target_quote_names_the_same_first_refusal_as_placement() {
    let mut table = BoostedTable::new(&PROFILE);
    table.open(OpenContext {
        spendable: 239_880,
        backend: "local".into(),
        unit: Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        },
        seat: None,
    });
    table
        .command(&GameCommand::SelectChip { value: 100 })
        .unwrap_or_else(|e| unreachable!("chip: {e:?}"));
    table
        .command(&GameCommand::Place {
            target: "player".into(),
            chips: 1_999,
        })
        .unwrap_or_else(|e| unreachable!("place: {e:?}"));
    table
        .command(&GameCommand::SelectChip { value: 500 })
        .unwrap_or_else(|e| unreachable!("chip: {e:?}"));
    let before = table
        .quote_request()
        .unwrap_or_else(|e| unreachable!("quote: {e:?}"));
    let quote = table
        .target_quote("player")
        .unwrap_or_else(|e| unreachable!("target: {e:?}"));
    let quoted = quote
        .added
        .err()
        .unwrap_or_else(|| unreachable!("chip passes both bounds"));
    let actual = table
        .command(&GameCommand::Place {
            target: "player".into(),
            chips: 1,
        })
        .err()
        .unwrap_or_else(|| unreachable!("chip passes both bounds"));
    assert_eq!(
        actual.rule, "target_limit",
        "native limit check precedes funds"
    );
    assert_eq!(
        quoted, actual,
        "quote and command name the native refusal identically"
    );
    assert_eq!(
        table
            .quote_request()
            .unwrap_or_else(|e| unreachable!("quote: {e:?}")),
        before
    );
}
