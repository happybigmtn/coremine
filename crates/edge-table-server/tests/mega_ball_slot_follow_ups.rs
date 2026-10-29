//! Gilt Ball slot follow-ups (MB-38) from Codex review codex-3c00698b: bundle quotes bounded
//! by the round stake, and undo judged against the house's current admission.
mod support;

use serde_json::{json, Value};
use support::{journal, serve_with, state_dir, Client, Server};

const GAME: &str = "mega-ball";
/// The journeys' opt-in development house donation (CR-MB1, option 1).
const DONATION: &str = "1000000000";

fn opened_at(name: &str, price: i64) -> (std::path::PathBuf, Server, Client) {
    let dir = state_dir(name);
    let server = serve_with(&dir, &["--house-donation", DONATION]);
    let mut client = Client::connect(&server);
    let opened = client.call("open_table", &json!({"game": GAME}));
    assert!(opened["ok"].is_object(), "{opened}");
    let selected = client.call("select_chip", &json!({ "value": price }));
    assert!(selected["ok"].is_object(), "{selected}");
    (dir, server, client)
}

/// Item 4 (codex-3c00698b finding 1): at price 10000, 101 cards are 1,010,000, over the
/// 1,000,000 round stake. The quote answers with the purchase's own refusal and the table's
/// amounts instead of the ledger's error on a book it cannot validate, and the server answers
/// the next command.
#[test]
fn a_bundle_over_the_round_stake_is_quoted_with_the_round_stake_refusal() {
    let (dir, _server, mut client) = opened_at("mb38-round-stake-quote", 10_000);
    let before = journal(&dir).0.len();

    let quoted = client.call("quote", &json!({"target": "cards:101"}));
    let target = &quoted["ok"]["target"];
    assert!(target.is_object(), "a quote, not an error: {quoted}");
    let purchase = client.call("place", &json!({"target": "cards", "chips": 101}));
    assert_eq!(purchase["refused"]["rule"], "table_limit", "{purchase}");
    assert_eq!(
        target["admissibility"]["refused"], purchase["refused"],
        "the quote's verdict is the purchase's: {quoted}"
    );
    let bundle = &target["bundle"];
    assert_eq!(bundle["count"], 101, "{quoted}");
    assert_eq!(bundle["stake"], 1_010_000, "{quoted}");
    assert_eq!(bundle["total_after"], 1_010_000, "{quoted}");
    assert_eq!(bundle["room"]["table_limit"], 0, "{quoted}");
    // The ledger is asked about no book the table refuses.
    assert_eq!(bundle["cost"], Value::Null, "{quoted}");
    assert_eq!(bundle["house"], Value::Null, "{quoted}");

    let next = client.call("state", &json!({}));
    assert_eq!(next["state"]["book"], json!({}), "alive: {next}");
    assert_eq!(journal(&dir).0.len(), before, "a quote journals nothing");
}

/// Item 4: a bundle within the round stake at the top price is quoted, and the house's room
/// is searched only over books within it (a 400-card book at 10000 is never asked about).
#[test]
fn a_bundle_within_the_round_stake_at_the_top_price_is_quoted() {
    let (_dir, _server, mut client) = opened_at("mb38-round-stake-within", 10_000);
    for target in ["cards", "cards:100"] {
        let quoted = client.call("quote", &json!({ "target": target }));
        let bundle = &quoted["ok"]["target"]["bundle"];
        assert!(bundle.is_object(), "{target}: {quoted}");
        assert!(
            bundle["room"]["house"].is_i64(),
            "{target}: the house's room: {quoted}"
        );
        assert!(
            bundle["room"]["house"].as_i64().unwrap_or(i64::MAX)
                <= 1_000_000 - bundle["total_after"].as_i64().unwrap_or_default(),
            "{target}: within the round stake: {quoted}"
        );
    }
}

mod fixture {
    use edge_table_server::{
        game::{GameCommand, GameModule},
        games::mega_ball::BallDraw,
        protocol::{EventBody, Refusal},
    };
    use serde_json::{json, Value};
    use std::{cell::Cell, rc::Rc};

    /// The book an edit published.
    fn booked(table: &mut BallDraw, command: &GameCommand) -> Value {
        let edit = table
            .command(command)
            .unwrap_or_else(|r| unreachable!("{command:?} refused: {r:?}"));
        edit.events
            .iter()
            .find_map(|event| match event {
                EventBody::BookChanged { book, .. } => serde_json::to_value(book).ok(),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("{command:?} changed no book"))
    }

    const SEED: u64 = 0x6d62_0038;

    /// Item 4: the house's room is searched over books the table can build, and above the
    /// round stake none is built, so no candidate the ledger cannot validate is asked about.
    #[test]
    fn the_house_room_search_builds_no_book_over_the_round_stake() {
        let mut table = BallDraw::fixture(SEED, 100_000_000, |_, _| Ok(()));
        table
            .command(&GameCommand::SelectChip { value: 10_000 })
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        let bundle = table
            .bundle_quote("cards")
            .unwrap_or_else(|| unreachable!("a bundle"));
        assert!(
            (bundle.request)(100, 10_000).is_some(),
            "1,000,000: the limit"
        );
        assert!(
            (bundle.request)(101, 10_000).is_none(),
            "1,010,000: over it"
        );
        // Every book the search can ask about is one the table builds.
        let mut asked = Vec::new();
        let room = bundle
            .house_room(true, |request| {
                asked.push(request.legs.len());
                Ok::<_, ()>(true)
            })
            .unwrap_or_default();
        assert_eq!(room, 99 * 10_000, "up to the round stake");
        assert!(asked.iter().all(|n| *n <= 100), "{asked:?}");
    }

    /// Item 5 (codex-3c00698b finding 2): undo admits the holding it restores against the
    /// house as it is now, whatever its size; a refusal keeps the current holding and the
    /// history, and the same undo succeeds once the house admits it again.
    #[test]
    fn undo_to_a_cheaper_holding_meets_the_house_as_it_is_now() {
        // A house that admits books up to `room` units of stake.
        let room = Rc::new(Cell::new(i64::MAX));
        let house = {
            let room = Rc::clone(&room);
            move |cards: usize, price: i64| -> Result<(), Refusal> {
                let stake = i64::try_from(cards).unwrap_or(i64::MAX) * price;
                if stake <= room.get() {
                    Ok(())
                } else {
                    Err(Refusal::new("A2", "A2 table hour", Some(0)))
                }
            }
        };
        let mut table = BallDraw::fixture(SEED, 1_000, house);
        table
            .command(&GameCommand::SelectChip { value: 1 })
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        let place = GameCommand::Place {
            target: "cards".into(),
            chips: 1,
        };
        assert_eq!(booked(&mut table, &place), json!({"card-1": 1}));
        let repriced = booked(&mut table, &GameCommand::SelectChip { value: 2 });
        assert_eq!(repriced, json!({"card-1": 2}));

        // The house's room shrinks below anything (another identity took it, or the hour
        // turned): undoing the reprice to 1 restores a cheaper holding the house now refuses.
        room.set(0);
        let refused = table.command(&GameCommand::Undo);
        assert_eq!(
            refused.as_ref().err().map(|r| r.rule.as_str()),
            Some("A2"),
            "{refused:?}"
        );
        // Nothing changed: the cards are still held at 2 (a removal takes back a card at 2).
        let quote = table
            .target_quote("cards")
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(quote.stake, 2, "the holding kept");

        // The history is kept: once the house admits it, the same undo restores price 1, then
        // the purchase's undo takes the card back.
        room.set(1);
        assert_eq!(booked(&mut table, &GameCommand::Undo), json!({"card-1": 1}));
        // Undo to the empty book takes cards back and asks the house nothing.
        room.set(0);
        assert_eq!(booked(&mut table, &GameCommand::Undo), json!({}));
    }
}
