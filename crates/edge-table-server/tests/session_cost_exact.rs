//! S27 item 4 (Codex review `codex-6909acd8` B3): the session's Σ C is summed with the
//! economy's own cancellation-aware `Ratio` operations, so an ordinary admitted session whose
//! exact total fits the exact range stays priced. Every C here is the economy's accepted cost;
//! the total is their exact sum, never a second pricing model.
//!
//! The sequence crosses two tables, so this seam test names no game (the slot boundary): each
//! table is found by the target its layout offers, among the registry's table-drawn games.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    care::LimitKind,
    game::{Draws, GameRegistry},
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

/// A house that can back a bingo card's profit (the stock development house cannot: A1).
const DONATION: i64 = 1_000_000_000;
/// The clock advanced between steps (Codex's reproduction).
const BETWEEN: i64 = 3601;

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

fn server(clock: &ScriptedClock) -> TableServer {
    let ledger = LocalLedger::development(clock.clone(), [21; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    )
}

/// The one available table-drawn game whose table takes `chip` on `target` and whose economy
/// accepts that one-chip book at exactly `cost`, found on a scratch server so the session under
/// test starts clean. Selecting by the accepted C (not by the target alone) keeps the choice
/// deterministic when several tables offer the target, e.g. a fee-bearing variant's Banker.
fn table_pricing(chip: i64, target: &str, cost: &str) -> String {
    let games: Vec<String> = GameRegistry::standard()
        .listings()
        .filter(|listing| listing.available && listing.draws == Draws::Table)
        .map(|listing| listing.game.clone())
        .collect();
    let takes: Vec<String> = games
        .into_iter()
        .filter(|game| {
            let mut scratch = server(&ScriptedClock::at(UnixTime(1_792_000_000)));
            try_book(&mut scratch, game, chip, target).is_some_and(|(c, _)| c == cost)
        })
        .collect();
    assert_eq!(
        takes.len(),
        1,
        "one table accepts {chip} on {target} at C = {cost}: {takes:?}"
    );
    takes[0].clone()
}

/// Opens `game`, selects `chip`, places one chip on `target` and commits it; returns the
/// accepted C the economy wrote for the book and the commit's reply, or none when any step is
/// refused.
fn try_book(
    server: &mut TableServer,
    game: &str,
    chip: i64,
    target: &str,
) -> Option<(String, Value)> {
    let ok = |reply: &Value| reply["ok"].is_object();
    if !ok(&run(server, Command::OpenTable { game: game.into() }))
        || !ok(&run(server, Command::SelectChip { value: chip }))
        || !ok(&run(
            server,
            Command::Place {
                target: target.into(),
                chips: 1,
            },
        ))
    {
        return None;
    }
    let committed = run(server, Command::Commit { quote_id: None });
    let cost = committed["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "accepted")
        .and_then(|event| event["expected_cost"].as_str())?
        .to_owned();
    ok(&committed).then_some((cost, committed))
}

/// As `try_book`, for a book the test requires.
fn one_book(server: &mut TableServer, game: &str, chip: i64, target: &str) -> (String, Value) {
    try_book(server, game, chip, target)
        .unwrap_or_else(|| unreachable!("{game}: an accepted book of {chip} on {target}"))
}

#[test]
fn an_admitted_card_then_fresh_shoe_banker_then_card_session_keeps_its_exact_cost() {
    // Codex's reproduction: one bingo card, Banker 100 on a fresh shoe, one card again.
    let card_cost = "3054906816512897/92303756699000000";
    let banker_cost = "459013406912/433888739193";
    let bingo = table_pricing(1, "cards", card_cost);
    let shoe = table_pricing(100, "banker", banker_cost);
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let mut server = server(&clock);
    let (card, _) = one_book(&mut server, &bingo, 1, "cards");
    assert_eq!(card, card_cost);
    clock.advance(BETWEEN);
    let (banker, _) = one_book(&mut server, &shoe, 100, "banker");
    assert_eq!(banker, banker_cost);
    clock.advance(BETWEEN);
    let (again, last) = one_book(&mut server, &bingo, 1, "cards");
    assert_eq!(again, card);

    let total = "139812550208453718781974361/124377517443809122993500000";
    let session = run(&mut server, Command::State)["math"]["session"].clone();
    assert_eq!(session["expected_cost"], total, "{session}");
    assert_eq!(
        last["math"]["session"]["expected_cost"], total,
        "the commit's own reply: {last}"
    );
    let text = session["expected_cost_text"].as_str().unwrap_or_default();
    assert!(text.ends_with("CMLOC") && text != "unknown", "{session}");

    let set = run(
        &mut server,
        Command::SetLimit {
            limit: LimitKind::RealityCheckMinutes,
            value: Some(30),
        },
    );
    assert!(set["ok"].is_object(), "{set}");
    let card = run(&mut server, Command::Limits)["ok"]["limits"]["reality_check"].clone();
    assert_eq!(
        card["expected_cost_text"], text,
        "the reality check's cost is the session's: {card}"
    );
}
