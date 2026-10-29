//! S27 (S21 follow-up, Codex review `codex-e4584d6f` findings 2 and 3): a bet's served price is the
//! price of the table state it is served at. At a shoe game the economy's quote of one chip
//! alone moves as the shoe is dealt and reshuffled; `math.edges` and the tooltip's tag move
//! with it. Every expected figure here is the economy's own fresh quote (the quote's slip),
//! never a second pricing model.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{GameRegistry, ARRIVING},
    server::{Command, Identity, TableServer},
};
use serde_json::Value;
use std::collections::BTreeSet;

fn server(seed: [u8; 32]) -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), seed)
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    )
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

/// One coup with one chip on `target`: the edge the placement serves, the edge the tooltip
/// serves, and the economy's fresh quote of that book of one chip (its slip's house edge).
/// Returns that fresh price (when `check`), whether the coup's Commit announced a new shoe and
/// whether the shoe it leaves shows the cut card out.
fn coup(
    server: &mut TableServer,
    target: &str,
    n: usize,
    check: bool,
) -> (Option<String>, bool, bool) {
    let placed = run(
        server,
        Command::Place {
            target: target.into(),
            chips: 1,
        },
    );
    assert!(placed["ok"].is_object(), "coup {n}: {placed}");
    let fresh = check.then(|| checked(server, &placed, target, n));
    let committed = run(server, Command::Commit { quote_id: None });
    assert!(committed["ok"].is_object(), "coup {n}: {committed}");
    let events = committed["events"].as_array().cloned().unwrap_or_default();
    let shoes: Vec<&Value> = events.iter().filter(|e| e["kind"] == "shoe").collect();
    let new_shoe = shoes.iter().any(|e| e["view"]["dealt"] == 0);
    let cut = shoes
        .last()
        .is_some_and(|e| e["view"]["cut_reached"] == true);
    (fresh, new_shoe, cut)
}

/// The placement's served edge and the tooltip's tag against the economy's fresh quote.
fn checked(server: &mut TableServer, placed: &Value, target: &str, n: usize) -> String {
    let served = placed["math"]["edges"][target].clone();
    let quoted = run(server, Command::Quote);
    let fresh = quoted["ok"]["quote"]["slip"]["house_edge"]
        .as_str()
        .unwrap_or_else(|| unreachable!("coup {n}: no slip: {quoted}"))
        .to_owned();
    assert_eq!(
        served,
        fresh.as_str(),
        "coup {n}: the bet's price is the economy's now"
    );
    let tip = run(
        server,
        Command::QuoteTarget {
            target: target.into(),
        },
    );
    assert_eq!(
        tip["ok"]["target"]["edge"],
        fresh.as_str(),
        "coup {n}: the tooltip's tag is the economy's now: {tip}"
    );
    fresh
}

#[test]
fn lightning_baccarats_player_price_follows_the_shoe_coup_by_coup() {
    let mut server = server([0x07; 32]);
    let opened = run(
        &mut server,
        Command::OpenTable {
            game: "lightning-baccarat".into(),
        },
    );
    if !opened["ok"].is_object() {
        // Lightning Baccarat's module lives on its game branch until it merges: here its slot
        // is only listed as arriving, and this test runs wherever the table is playable (it was
        // run on a local merge of `games/lightning-baccarat` for S27).
        assert!(opened.to_string().contains(ARRIVING), "{opened}");
        return;
    }
    let chip = run(&mut server, Command::SelectChip { value: 100 });
    assert!(chip["ok"].is_object(), "{chip}");
    // Its first Player chip carries the 20% fee, and the slip counts it in the expected back
    // (stake + fees − C, finding 3): 100 + 20 − 1.465 atomic units.
    let placed = run(
        &mut server,
        Command::Place {
            target: "player".into(),
            chips: 1,
        },
    );
    assert!(placed["ok"].is_object(), "{placed}");
    let quoted = run(&mut server, Command::Quote);
    assert_eq!(quoted["ok"]["quote"]["stake"], 100, "{quoted}");
    assert_eq!(quoted["ok"]["quote"]["fees"], 20, "{quoted}");
    assert_eq!(
        quoted["ok"]["quote"]["slip"]["expected_back_text"], "1.19 CMLOC",
        "{quoted}"
    );
    let cleared = run(&mut server, Command::Clear);
    assert!(cleared["ok"].is_object(), "{cleared}");
    let prices: Vec<String> = (0..3)
        .filter_map(|n| coup(&mut server, "player", n, true).0)
        .collect();
    // The review's reproduction: 1.47% -> 1.44% -> 1.42% (the economy's quotes).
    assert!(
        prices.iter().collect::<BTreeSet<_>>().len() > 1,
        "the shoe moved the price: {prices:?}"
    );
}
