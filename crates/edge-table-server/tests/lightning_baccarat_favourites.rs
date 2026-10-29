//! LB-11 favourites at the available public seam: CM-23's saved-book store and this
//! game's module. Transport and journal parity await LB-02 and LB-03.
use craps_terminal::boosted_baccarat::rules::{Bet, Table};
use edge_table_server::{
    favourites::Favourites,
    game::GameCommand,
    games::lightning_baccarat::{module::LightningBaccarat, refusals::late_shoe, GAME},
    protocol::{EventBody, PublicBook},
};
use serde_json::json;

fn book(entries: &[(&str, i64)]) -> PublicBook {
    entries
        .iter()
        .map(|(id, stake)| ((*id).into(), *stake))
        .collect()
}

fn opened(spendable: i64) -> LightningBaccarat {
    let mut table = LightningBaccarat::new(7);
    table.open(spendable);
    table
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "commands read best built in place"
)]
fn edit(table: &mut LightningBaccarat, command: GameCommand) -> Vec<EventBody> {
    table
        .command(&command)
        .unwrap_or_else(|r| unreachable!("{command:?}: {r:?}"))
        .events
}

fn place(table: &mut LightningBaccarat, target: &str, chips: u32) {
    edit(
        table,
        GameCommand::Place {
            target: target.into(),
            chips,
        },
    );
}

fn save(store: &mut Favourites, table: &LightningBaccarat, book: PublicBook) -> String {
    let facts = table
        .describe_book(&book)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    store
        .save(Some("Saved book"), "lightning-baccarat", book, facts)
        .unwrap_or_else(|r| unreachable!("{r:?}"))
        .id
        .clone()
}

fn saved_command(store: &Favourites, id: &str) -> GameCommand {
    GameCommand::PlaceFavourite {
        book: store
            .get(id)
            .unwrap_or_else(|r| unreachable!("{r:?}"))
            .book
            .clone(),
    }
}

fn after_coup(spendable: i64) -> LightningBaccarat {
    let mut source = Table::new(7, GAME.rules);
    source.balance = 1_000_000;
    source
        .place(Bet::Banker, 100)
        .unwrap_or_else(|e| unreachable!("{e}"));
    let round = source.next_round();
    source.settle(round).unwrap_or_else(|e| unreachable!("{e}"));
    let mut table = LightningBaccarat::over(&GAME, source);
    table.open(spendable);
    table
}

#[test]
fn a_saved_current_book_lists_game_metadata_without_changing_the_felt() {
    let mut table = opened(1_000_000);
    edit(&mut table, GameCommand::SelectChip { value: 100_000 });
    place(&mut table, "banker", 1);
    edit(&mut table, GameCommand::SelectChip { value: 50_000 });
    place(&mut table, "banker", 1);
    edit(&mut table, GameCommand::SelectChip { value: 10_000 });
    place(&mut table, "banker", 1);
    edit(&mut table, GameCommand::SelectChip { value: 100 });
    place(&mut table, "banker", 1);
    place(&mut table, "tie", 3);
    let before = table.public_book();
    let balance = table.model().balance();
    let mut store = Favourites::default();
    let id = save(&mut store, &table, before.clone());
    assert_eq!(id, "f1");
    assert_eq!(
        serde_json::to_value(store.list()).unwrap_or_else(|e| unreachable!("{e}")),
        json!([{
            "id": "f1", "name": "Saved book", "game": "lightning-baccarat",
            "book": { "banker": 160_100, "tie": 300 },
            "amount": 160_400, "chips": 6, "numbers": ["Banker", "Tie"]
        }])
    );
    assert_eq!(table.public_book(), before);
    assert_eq!(table.model().balance(), balance);
    assert!(table.previous_book().is_empty());
    // Saving/listing adds no undo entry to the game.
    edit(&mut table, GameCommand::Undo);
    assert_eq!(table.public_book(), book(&[("banker", 160_100)]));
}

#[test]
fn a_listed_saved_book_places_on_empty_or_occupied_felt_as_one_edit_and_preserves_rebet() {
    for occupied in [false, true] {
        let mut table = after_coup(10_000);
        place(&mut table, "player", 5);
        place(&mut table, "player_pair", 1);
        let mut store = Favourites::default();
        let id = save(&mut store, &table, table.public_book());
        edit(&mut table, GameCommand::Clear);
        if occupied {
            place(&mut table, "player", 2);
        }
        let before = table.public_book();
        let saved_before = store.list().to_vec();
        let events = edit(&mut table, saved_command(&store, &id));
        let expected = book(&[
            ("player", if occupied { 700 } else { 500 }),
            ("player_pair", 100),
        ]);
        let total = if occupied { 800 } else { 600 };
        assert_eq!(
            events,
            vec![EventBody::BookChanged {
                command: "place_favourite".into(),
                book: expected.clone(),
                locked: std::collections::BTreeSet::new(),
                total_bet: total,
                balance: 10_000 - total * 6 / 5,
                reveal_at: None,
            }]
        );
        assert_eq!(table.public_book(), expected);
        assert_eq!(table.previous_book(), book(&[("banker", 100)]));
        edit(&mut table, GameCommand::Undo);
        assert_eq!(table.public_book(), before);
        assert_eq!(store.list(), saved_before);
        edit(&mut table, GameCommand::Clear);
        edit(&mut table, GameCommand::Rebet);
        assert_eq!(table.public_book(), book(&[("banker", 100)]));
    }
}

#[test]
fn a_saved_book_that_exceeds_a_target_limit_or_fee_inclusive_balance_is_refused_whole() {
    for (spendable, target, existing, saved, rule, limit) in [
        (
            1_000_000,
            "tie",
            200,
            book(&[("player", 100), ("tie", 10_000)]),
            "target_limit",
            25_000,
        ),
        (
            1_000,
            "banker",
            1,
            book(&[("player", 700), ("player_pair", 100)]),
            "insufficient_balance",
            880,
        ),
    ] {
        // Save a valid book on a funded table, then place it on the constrained table.
        let mut source = opened(1_000_000);
        edit(&mut source, GameCommand::PlaceFavourite { book: saved });
        let mut store = Favourites::default();
        let id = save(&mut store, &source, source.public_book());
        let mut table = after_coup(spendable);
        place(&mut table, target, existing);
        let before = table.public_book();
        let saved_before = store.list().to_vec();
        let balance = table.model().balance();
        let refusal = table
            .command(&saved_command(&store, &id))
            .err()
            .unwrap_or_else(|| unreachable!("saved book accepted"));
        assert_eq!(refusal.rule, rule);
        assert_eq!(refusal.live_limit, Some(limit));
        assert_eq!(table.public_book(), before);
        assert_eq!(table.model().balance(), balance);
        assert_eq!(table.previous_book(), book(&[("banker", 100)]));
        assert_eq!(store.list(), saved_before);
        // A refusal adds no undo step, even after checking multiple saved targets.
        edit(&mut table, GameCommand::Undo);
        assert!(table.public_book().is_empty());
        edit(&mut table, GameCommand::Rebet);
        assert_eq!(table.public_book(), book(&[("banker", 100)]));
    }
}

#[test]
fn an_early_saved_pair_book_is_rechecked_against_the_current_late_shoe() {
    let mut source = opened(100_000);
    place(&mut source, "player", 5);
    place(&mut source, "player_pair", 2);
    let mut store = Favourites::default();
    let id = save(&mut store, &source, source.public_book());
    let saved_before = store.list().to_vec();
    let mut crate_table = Table::new(7, GAME.rules);
    // Advance through the rule crate's actual shoe; no browser or test copy of the cutoff.
    for _ in 0..200 {
        if late_shoe(&crate_table) {
            break;
        }
        crate_table.reshuffle_if_short();
        let round = crate_table.next_round();
        crate_table
            .settle(round)
            .unwrap_or_else(|e| unreachable!("{e}"));
    }
    assert!(late_shoe(&crate_table));
    let mut table = LightningBaccarat::over(&GAME, crate_table);
    table.open(100_000);
    place(&mut table, "banker", 1);
    let before = table.public_book();
    let balance = table.model().balance();
    let previous = table.previous_book();
    let refusal = table
        .command(&saved_command(&store, &id))
        .err()
        .unwrap_or_else(|| unreachable!("saved book accepted"));
    assert_eq!(refusal.rule, "pair_late_shoe");
    assert_eq!(table.public_book(), before);
    assert_eq!(table.model().balance(), balance);
    assert_eq!(table.previous_book(), previous);
    assert_eq!(store.list(), saved_before);
    edit(&mut table, GameCommand::Undo);
    assert!(table.public_book().is_empty());
}
