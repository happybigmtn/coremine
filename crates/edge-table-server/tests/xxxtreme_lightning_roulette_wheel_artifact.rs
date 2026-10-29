//! The checked-in roster artifact's wheel is the rule crate's `WHEEL`, pocket for pocket.
//! The roulette kit's browser test compares its single-zero order with this artifact, so
//! this keeps that artifact fresh against the rule crate. The full generator freshness check
//! lives with the roster generator in this game's slot.
use craps_terminal::xxxtreme_lightning_roulette::rules::WHEEL;

#[test]
fn the_artifact_wheel_is_the_rule_crate_wheel() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/artifacts/xxxtreme-lightning-roulette-roster.json"
    );
    let file = std::fs::read_to_string(path).unwrap_or_else(|e| unreachable!("{path}: {e}"));
    let artifact: serde_json::Value =
        serde_json::from_str(&file).unwrap_or_else(|e| unreachable!("{path}: {e}"));
    let wheel: Vec<&str> = artifact["wheel"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{path} has no wheel"))
        .iter()
        .map(|pocket| {
            pocket
                .as_str()
                .unwrap_or_else(|| unreachable!("{path}: pocket {pocket} is not a label"))
        })
        .collect();
    let expected: Vec<String> = WHEEL.iter().map(u8::to_string).collect();
    assert_eq!(wheel, expected, "{path} is stale against rules::WHEEL");
}
