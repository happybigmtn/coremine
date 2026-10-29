//! DC-07, the lantern chain's fixtures (ADR DC-0003; grill Q128): constructed chains served by
//! the module's own public outcome (`outcome::public`), for the browser package's chain tests
//! (`web/src/games/dream-catcher/chain.test.ts`). The fixture file is the server's output, never
//! written by hand: this test fails when it differs, and rewrites it when `DC07_FIXTURES` is set.
//! The chains: one bonus (×7 then 2), three bonuses (×2, ×7, ×2 then 20) and a capped chain
//! (×7, ×7, ×7, ×2 then 40: 40 × 686 = 27,440 to 1, held at the rules' 20,000 to 1 cap).
use craps_terminal::dream_catcher::rules::{Bet, Round, Sector};
use edge_table_server::games::dream_catcher::{outcome, roster};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path};

const FIXTURE: &str = "../../web/src/games/dream-catcher/fixtures/chains.json";

fn chain(spins: Vec<Sector>, bet: Bet, key: &str) -> Value {
    let round = Round { spins };
    round
        .validate()
        .unwrap_or_else(|e| unreachable!("a valid chain: {e}"));
    let book = BTreeMap::from([(bet, 10_i64)]);
    let mut staked = serde_json::Map::new();
    staked.insert(roster::target_id(bet), json!(10));
    json!({"outcome": outcome::public(&round, &book, key), "book": staked})
}

fn chains() -> Value {
    use Sector::{Multiplier as X, Number as N};
    json!({
        "one_bonus": chain(vec![X(7), N(Bet::Two)], Bet::Two, "dc07-one"),
        "three_bonus": chain(vec![X(2), X(7), X(2), N(Bet::Twenty)], Bet::Twenty, "dc07-three"),
        "capped": chain(vec![X(7), X(7), X(7), X(2), N(Bet::Forty)], Bet::Forty, "dc07-capped"),
    })
}

#[test]
fn the_browser_chain_fixtures_are_the_servers_own_outcomes() {
    let made = chains();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
    if std::env::var_os("DC07_FIXTURES").is_some() {
        let text = format!("{}\n", serde_json::to_string_pretty(&made).unwrap_or_default());
        std::fs::write(&path, text).unwrap_or_else(|e| unreachable!("fixture: {e}"));
    }
    let kept: Value = serde_json::from_str(
        &std::fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("{FIXTURE}: {e}")),
    )
    .unwrap_or_else(|e| unreachable!("{FIXTURE}: {e}"));
    assert_eq!(kept, made, "the fixture is the module's outcome (rerun with DC07_FIXTURES=1)");
}

#[test]
fn the_capped_chain_is_capped_and_its_last_boost_is_the_cap() {
    let made = chains();
    let capped = &made["capped"]["outcome"];
    assert_eq!(capped["capped"], true);
    assert_eq!(capped["boost"], 686);
    // After ×7, ×7, ×7: 40 × 343 = 13,720 to 1; after the ×2, the cap holds it at 20,000.
    assert_eq!(capped["boosts"][2]["odds"]["forty"], 13_720);
    assert_eq!(capped["boosts"][3]["odds"]["forty"], 20_000);
    assert_eq!(made["three_bonus"]["outcome"]["capped"], false);
    assert_eq!(made["three_bonus"]["outcome"]["boost"], 28);
    assert_eq!(made["one_bonus"]["outcome"]["boosts"][0]["odds"]["two"], 14);
}
