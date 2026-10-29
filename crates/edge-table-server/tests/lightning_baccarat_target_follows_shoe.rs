//! LB-CX14 (Codex `e4584d6f` finding 2, at this table): a target's served price is the price of
//! the shoe it is served at, checked against a fresh quote that the test builds itself from the
//! public unseen composition (the `shoe` event's `view.unseen`, which the boosted rule crate's economy
//! reads as `table_state`) and prices with the ledger's own quote service. S27's
//! `lightning_baccarat_prices_follow_the_shoe` compares the placement, the tooltip and the
//! slip with each other; this one compares the tooltip's cost row and tag with the economy.
//! A target is quoted, coups are dealt until the unseen composition changes, and it is quoted
//! again: the second quote is the economy's price of the new composition (no stale cache),
//! and the first is not the second's.
use craps_terminal::boosted_baccarat::economy::family;
use craps_terminal::boosted_baccarat::rules::Bet;
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use craps_terminal::economy::quote::types::{GameId, Leg, QuoteRequest, TableState, Target};
use craps_terminal::economy::units::Cents;
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    cards::Unseen,
    game::GameRegistry,
    games::lightning_baccarat::shoe::FAMILY,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const SEED: [u8; 32] = [0x07; 32];
const CHIP: i64 = 100;

fn clock() -> ScriptedClock {
    ScriptedClock::at(UnixTime(1_792_000_000))
}

fn server() -> TableServer {
    let ledger =
        LocalLedger::development(clock(), SEED).unwrap_or_else(|e| unreachable!("ledger: {e}"));
    TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock()),
    )
}

fn run(server: &mut TableServer, command: Command) -> Value {
    server.execute("test", command).to_json()
}

/// The unseen composition of the last `shoe` event in `reply`, if it carries one.
fn unseen_of(reply: &Value) -> Option<Unseen> {
    let events = reply["events"].as_array()?;
    let shoe = events.iter().rev().find(|e| e["kind"] == "shoe")?;
    serde_json::from_value(shoe["view"]["unseen"].clone()).ok()
}

/// The economy's own quote of one chip on Player at the shoe `unseen`: its stake, fees and C.
fn fresh(unseen: &Unseen) -> (i64, i64, String) {
    let ledger = LocalLedger::development(clock(), SEED).expect("ledger");
    let shoe = FAMILY.shoe_state(unseen).expect("a full composition");
    let request = QuoteRequest {
        game: GameId::LightningBaccarat,
        legs: vec![Leg::new(family(Bet::Player), Target::None, Cents(CHIP))],
        table: TableState::Shoe { shoe },
    };
    let quote = ledger.quote_service().quote(&request).expect("quote");
    let cost = quote.terms.pricing.cost().expect("a priced book");
    (quote.terms.stake.0, quote.terms.fees.0, cost.to_string())
}

/// C over the stake as the tag prints it (`1.47%`), worked here in exact integers, rounded
/// half up: `cost` is the economy's `p/q` text.
fn tag(cost: &str, stake: i64) -> String {
    let (p, q) = cost.split_once('/').unwrap_or((cost, "1"));
    let num = p.parse::<i128>().expect("numerator") * 10_000;
    let den = q.parse::<i128>().expect("denominator") * i128::from(stake);
    let hundredths = (2 * num + den) / (2 * den);
    format!("{}.{:02}%", hundredths / 100, hundredths % 100)
}

/// The tooltip's quote of Player: (stake, fees, C) of its cost row, and its tag.
fn served(server: &mut TableServer) -> (i64, i64, String, String) {
    let tip = run(
        server,
        Command::QuoteTarget {
            target: "player".into(),
        },
    );
    let target = &tip["ok"]["target"];
    assert!(target.is_object(), "{tip}");
    (
        target["cost"]["stake"].as_i64().expect("stake"),
        target["cost"]["fees"].as_i64().expect("fees"),
        target["cost"]["expected_cost"]
            .as_str()
            .expect("cost")
            .to_owned(),
        target["edge"].as_str().expect("edge").to_owned(),
    )
}

#[test]
fn a_targets_price_is_the_economys_for_the_shoe_it_is_quoted_at() {
    let mut server = server();
    let opened = run(
        &mut server,
        Command::OpenTable {
            game: "lightning-baccarat".into(),
        },
    );
    assert!(opened["ok"].is_object(), "{opened}");
    let chip = run(&mut server, Command::SelectChip { value: CHIP });
    assert!(chip["ok"].is_object(), "{chip}");
    let mut unseen = unseen_of(&opened)
        .or_else(|| unseen_of(&chip))
        .unwrap_or_else(|| unreachable!("the opening shows the shoe: {opened}"));
    let mut before = served(&mut server);
    assert_eq!((before.0, before.1), (CHIP, CHIP / 5), "one chip and its 20% fee");
    let (stake, fees, cost) = fresh(&unseen);
    assert_eq!((before.0, before.1, before.2.clone()), (stake, fees, cost));
    assert_eq!(before.3, tag(&before.2, before.0), "the opening tag is C over the stake");

    let mut moved = 0;
    for coup in 0..6 {
        // A coup with one chip on Banker, so the quoted target (Player) is not the book.
        let placed = run(
            &mut server,
            Command::Place {
                target: "banker".into(),
                chips: 1,
            },
        );
        assert!(placed["ok"].is_object(), "coup {coup}: {placed}");
        let committed = run(&mut server, Command::Commit { quote_id: None });
        assert!(committed["ok"].is_object(), "coup {coup}: {committed}");
        let now = unseen_of(&committed)
            .unwrap_or_else(|| unreachable!("coup {coup}: a shoe event: {committed}"));
        assert_ne!(now, unseen, "coup {coup}: dealing changes the composition");
        unseen = now;
        let after = served(&mut server);
        let (stake, fees, cost) = fresh(&unseen);
        assert_eq!(
            (after.0, after.1, after.2.clone()),
            (stake, fees, cost),
            "coup {coup}: the tooltip's cost row is the economy's quote of the shoe now"
        );
        assert_eq!(after.3, tag(&after.2, after.0), "coup {coup}: the tag is C over the stake now");
        if after.2 != before.2 {
            moved += 1;
        }
        before = after;
    }
    assert!(moved >= 1, "the price moved at least once over six coups");
}
