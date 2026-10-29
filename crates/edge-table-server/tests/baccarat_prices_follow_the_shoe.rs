//! S27 (S21 follow-up, Codex review `codex-e4584d6f` finding 2): a bet's served price is the
//! price of the table state it is served at. At a shoe game the economy's quote of one chip
//! alone moves as the shoe is dealt and reshuffled; `math.edges` and the tooltip's tag move
//! with it. Every expected figure here is the economy's own fresh quote (the quote's slip),
//! never a second pricing model.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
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

/// Whether `game` is playable in this build (its slot may still list it as arriving).
fn playable(server: &mut TableServer, game: &str) -> bool {
    run(server, Command::OpenTable { game: game.into() })["ok"].is_object()
}

#[test]
fn baccarats_player_price_follows_the_shoe_across_a_reshuffle_at_the_cut() {
    let mut server = server([0x5e; 32]);
    assert!(playable(&mut server, "baccarat"));
    let chip = run(&mut server, Command::SelectChip { value: 100 });
    assert!(chip["ok"].is_object(), "{chip}");
    // The economy's exact law is slow in a debug build: the prices are checked over the first
    // coups, the coups at the cut and the coups of the new shoe.
    let mut prices = BTreeSet::new();
    let mut after_reshuffle = None;
    let mut at_cut = false;
    for n in 0..200 {
        let check = n < 4 || at_cut || after_reshuffle.is_some();
        let (fresh, new_shoe, cut) = coup(&mut server, "player", n, check);
        prices.extend(fresh);
        at_cut = cut;
        if new_shoe && after_reshuffle.is_none() {
            after_reshuffle = Some(n);
        }
        if after_reshuffle.is_some_and(|at| n >= at + 2) {
            break;
        }
    }
    assert!(after_reshuffle.is_some(), "the script passes a cut card");
    assert!(prices.len() > 1, "the shoe moved the price: {prices:?}");
}

#[test]
fn a_staked_banker_tag_prices_its_staked_amount() {
    // S27 item 3 (Codex `codex-59080897` B2): Banker's commission truncates profit to whole
    // atomic units, so its edge depends on the amount. Three 50-atomic chips on Banker on a
    // fresh shoe: the tag is the economy's quote of that 150-atomic Banker alone (the book's
    // own slip, as Banker is the whole book), never one chip's price reused.
    let mut server = server([0x5e; 32]);
    assert!(playable(&mut server, "baccarat"));
    let chip = run(&mut server, Command::SelectChip { value: 50 });
    assert!(chip["ok"].is_object(), "{chip}");
    let mut placed = Value::Null;
    for _ in 0..3 {
        placed = run(
            &mut server,
            Command::Place {
                target: "banker".into(),
                chips: 1,
            },
        );
        assert!(placed["ok"].is_object(), "{placed}");
    }
    assert_eq!(placed["state"]["book"]["banker"], 150, "{placed}");
    let quoted = run(&mut server, Command::Quote);
    assert_eq!(quoted["ok"]["quote"]["stake"], 150, "{quoted}");
    let slip = quoted["ok"]["quote"]["slip"]["house_edge"]
        .as_str()
        .unwrap_or_else(|| unreachable!("no slip: {quoted}"))
        .to_owned();
    assert_eq!(
        placed["math"]["edges"]["banker"],
        slip.as_str(),
        "the placement's tag is the staked book's price"
    );
    let state = run(&mut server, Command::State);
    assert_eq!(state["math"]["edges"]["banker"], slip.as_str(), "{state}");
    // The tooltip's cost row quotes the selected chip alone, and 50 atomic units alone sit
    // below Banker's minimum (the tooltip refuses there; not this ticket's): with a 100 chip
    // selected, the tag is still the staked 150's.
    let chip = run(&mut server, Command::SelectChip { value: 100 });
    assert_eq!(chip["math"]["edges"]["banker"], slip.as_str(), "{chip}");
    let tip = run(
        &mut server,
        Command::QuoteTarget {
            target: "banker".into(),
        },
    );
    assert_eq!(tip["ok"]["target"]["edge"], slip.as_str(), "{tip}");
}
