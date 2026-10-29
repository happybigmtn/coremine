//! DC-17, ALL SIX's hover quote (Codex review of d090b5e5, finding 2; grill Q57): the cost
//! row of the bundle is the server's quote of what placing ALL SIX would add, the same quote
//! the server gives that book when it is on the felt, never one number's.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [0x2a; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut server = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    ok(
        &mut server,
        Command::OpenTable {
            game: "dream-catcher".into(),
        },
    );
    server
}

fn ok(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("t", command).to_json();
    assert!(reply["ok"].is_object(), "refused: {reply}");
    reply["ok"].clone()
}

/// Places `chips` of `chip` on `target`.
fn place(server: &mut TableServer, target: &str, chip: i64, chips: u32) {
    ok(server, Command::SelectChip { value: chip });
    ok(
        server,
        Command::Place {
            target: target.into(),
            chips,
        },
    );
}

/// The ALL SIX tooltip's cost row with `chip` selected.
fn bundle_cost(server: &mut TableServer, chip: i64) -> Value {
    ok(server, Command::SelectChip { value: chip });
    let target = ok(
        server,
        Command::QuoteTarget {
            target: "all".into(),
        },
    );
    assert_eq!(target["target"]["payout"], 0, "ALL SIX is a bundle");
    target["target"]["cost"].clone()
}

/// The server's quote of the book on a fresh table holding `book` (target, chip), in the
/// cost row's fields.
fn quoted(book: &[(&str, i64)]) -> Value {
    let mut fresh = server();
    for (target, chip) in book {
        place(&mut fresh, target, *chip, 1);
    }
    let quote = ok(&mut fresh, Command::Quote)["quote"].clone();
    serde_json::json!({
        "stake": quote["stake"],
        "fees": quote["fees"],
        "expected_cost": quote["expected_cost"],
        "credit": quote["credit"],
    })
}

const SIX: [&str; 6] = ["one", "two", "five", "ten", "twenty", "forty"];

#[test]
fn on_an_empty_table_all_six_costs_its_six_numbers() {
    let mut server = server();
    let cost = bundle_cost(&mut server, 10);
    assert_eq!(cost["stake"], 60, "six numbers at 0.10: {cost}");
    let book: Vec<(&str, i64)> = SIX.iter().map(|t| (*t, 10)).collect();
    assert_eq!(cost, quoted(&book));
}

#[test]
fn with_forty_at_its_maximum_all_six_costs_the_five_numbers_it_would_add() {
    let mut server = server();
    // Forty's maximum is 500.00: one 500.00 chip fills it.
    place(&mut server, "forty", 50_000, 1);
    let cost = bundle_cost(&mut server, 100);
    assert_eq!(cost["stake"], 500, "five numbers at 1.00: {cost}");
    let book: Vec<(&str, i64)> = SIX[..5].iter().map(|t| (*t, 100)).collect();
    assert_eq!(cost, quoted(&book));
}

#[test]
fn with_forty_partly_full_all_six_costs_forty_only_its_room() {
    let mut server = server();
    // 499.50 on Forty: 0.50 of room under its 500.00 maximum.
    for (chip, chips) in [(10_000, 4), (2_500, 3), (500, 4), (100, 4), (50, 1)] {
        place(&mut server, "forty", chip, chips);
    }
    let cost = bundle_cost(&mut server, 100);
    assert_eq!(
        cost["stake"], 550,
        "five numbers at 1.00 and Forty's 0.50: {cost}"
    );
    let mut book: Vec<(&str, i64)> = SIX[..5].iter().map(|t| (*t, 100)).collect();
    book.push(("forty", 50));
    assert_eq!(cost, quoted(&book));
}

#[test]
fn a_bundle_the_rule_table_refuses_still_skips_the_full_number() {
    let mut server = server();
    // Forty full (500.00 of the 1,000.00), then a 500.00 chip: the five additions (2,500.00)
    // exceed the balance, so the rule table refuses ALL SIX; the cost row still skips the full
    // number. No table could hold that book, so its stake is checked, not a second quote.
    place(&mut server, "forty", 50_000, 1);
    ok(&mut server, Command::SelectChip { value: 50_000 });
    let target = ok(
        &mut server,
        Command::QuoteTarget {
            target: "all".into(),
        },
    );
    assert!(
        target["target"]["admissibility"]["refused"].is_object(),
        "{target}"
    );
    assert_eq!(target["target"]["cost"]["stake"], 250_000, "{target}");
}

/// The ALL SIX tooltip with `chip` selected: its cost row and whether it is refused.
fn bundle_refused_cost(server: &mut TableServer, chip: i64) -> Value {
    ok(server, Command::SelectChip { value: chip });
    let target = ok(
        server,
        Command::QuoteTarget {
            target: "all".into(),
        },
    );
    assert!(
        target["target"]["admissibility"]["refused"].is_object(),
        "the balance cannot pay the bundle: {target}"
    );
    target["target"]["cost"].clone()
}

#[test]
fn at_a_low_balance_with_forty_full_all_six_costs_the_five_numbers_it_would_add() {
    // DC-18 (Codex review of 1d2e8fd0): no single number is affordable, so the cost row must
    // not fall back to the chip on all six, Forty included.
    let mut server = server();
    place(&mut server, "forty", 50_000, 1);
    ok(&mut server, Command::Withdraw { amount: 49_950 });
    let cost = bundle_refused_cost(&mut server, 100);
    assert_eq!(cost["stake"], 500, "five numbers at 1.00: {cost}");
    let book: Vec<(&str, i64)> = SIX[..5].iter().map(|t| (*t, 100)).collect();
    assert_eq!(cost, quoted(&book));
}

#[test]
fn at_a_low_balance_with_forty_partly_full_all_six_costs_the_clamped_six() {
    // DC-18 (Codex review of 1d2e8fd0): only Forty's 0.50 is affordable on its own; the cost
    // row is still the whole clamped addition, not the one leg the balance could pay.
    let mut server = server();
    for (chip, chips) in [(10_000, 4), (2_500, 3), (500, 4), (100, 4), (50, 1)] {
        place(&mut server, "forty", chip, chips);
    }
    ok(&mut server, Command::Withdraw { amount: 50_000 });
    let cost = bundle_refused_cost(&mut server, 100);
    assert_eq!(
        cost["stake"], 550,
        "five numbers at 1.00 and Forty's 0.50: {cost}"
    );
    let mut book: Vec<(&str, i64)> = SIX[..5].iter().map(|t| (*t, 100)).collect();
    book.push(("forty", 50));
    assert_eq!(cost, quoted(&book));
}
