//! The card protocol's events and their fold (seam S3, ADR 0004), over a synthetic stream: no
//! game is named. `dealt` puts a card (or `null`, face down) at a spot, `turned` shows a
//! face-down card, `shoe` replaces the shoe view; `committed` clears the round's cards.
use craps_terminal::economy::quote::shoe::ShoeState;
use edge_table_server::{
    cards::{CardFamily, PublicCard, Rank, ShoeView, Suit},
    protocol::{
        EventBody, PublicEvent, Rate, RosterSummary, Snapshot, TableInfo, TableLimits, Unit,
        EVENT_SCHEMA,
    },
};
use serde_json::{json, Value};

const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

fn card(rank: Rank, suit: Suit) -> PublicCard {
    PublicCard { rank, suit }
}

fn view(shoe: u32) -> ShoeView {
    ShoeView {
        decks: 8,
        remaining: 410,
        dealt: 0,
        burned: 6,
        burn_card: None,
        cut_reached: false,
        shoe,
        unseen: FAMILY.unseen(&ShoeState::fresh(8)),
    }
}

fn table() -> TableInfo {
    TableInfo {
        game: "stub".into(),
        name: "Stub".into(),
        backend: "local".into(),
        unit: Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        },
        chips: vec![100],
        limits: TableLimits {
            stake_quantum: 1,
            table_limit: 1000,
        },
        roster: RosterSummary {
            artifact: String::new(),
            schema: 0,
            targets: 1,
        },
        cadence: json!({}),
        actions: Vec::new(),
        runs: None,
    }
}

fn stream(bodies: Vec<EventBody>) -> Vec<PublicEvent> {
    bodies
        .into_iter()
        .zip(1..)
        .map(|(body, seq)| PublicEvent {
            v: EVENT_SCHEMA,
            seq,
            body,
        })
        .collect()
}

fn committed(intent: u64) -> EventBody {
    EventBody::Committed {
        intent,
        book: [("a".to_owned(), 100)].into(),
        stake: 100,
        at: 1_000,
        rate: Rate::Normal,
    }
}

fn dealt(spot: &str, index: u32, card: Option<PublicCard>) -> EventBody {
    EventBody::Dealt {
        intent: 1,
        spot: spot.into(),
        index,
        card,
        reveal_at: 1_100,
    }
}

fn turned(spot: &str, index: u32, card: PublicCard) -> EventBody {
    EventBody::Turned {
        intent: 1,
        spot: spot.into(),
        index,
        card,
        reveal_at: 1_200,
    }
}

fn json_of(snapshot: &Snapshot) -> Value {
    serde_json::to_value(snapshot).unwrap_or_default()
}

#[test]
fn dealt_and_turned_cards_fold_by_spot_and_the_next_commit_clears_them() {
    let ace = card(Rank::Ace, Suit::S);
    let ten = card(Rank::Ten, Suit::H);
    let king = card(Rank::King, Suit::C);
    let events = stream(vec![
        EventBody::TableOpened {
            table: table(),
            balance: 1000,
            printed: None,
        },
        EventBody::Shoe {
            view: view(1),
            reveal_at: None,
        },
        committed(1),
        dealt("left", 0, None),
        dealt("right", 0, None),
        dealt("left", 1, None),
        turned("left", 0, ace),
        // A face-up card is dealt with its card and never turned.
        dealt("right", 1, Some(king)),
    ]);
    let mid = Snapshot::fold(&events[..6]);
    assert_eq!(
        json_of(&mid)["cards"],
        json!({"left": [null, null], "right": [null]})
    );
    let snapshot = Snapshot::fold(&events);
    assert_eq!(
        json_of(&snapshot)["cards"],
        json!({
            "left": [{"rank": "A", "suit": "S"}, null],
            "right": [null, {"rank": "K", "suit": "C"}],
        })
    );
    assert_eq!(snapshot.shoe, Some(view(1)));

    let mut more = events.clone();
    more.extend(stream(vec![
        turned("left", 1, ten),
        EventBody::Shoe {
            view: view(2),
            reveal_at: Some(1_300),
        },
        committed(2),
    ]));
    for (seq, event) in (1..).zip(more.iter_mut()) {
        event.seq = seq;
    }
    let after = Snapshot::fold(&more);
    assert!(after.cards.is_empty(), "the next commit clears the cards");
    assert_eq!(after.shoe, Some(view(2)), "the shoe view is replaced");
    assert!(json_of(&after).get("cards").is_none(), "omitted when empty");

    let mut reopened = more;
    reopened.extend(stream(vec![EventBody::TableOpened {
        table: table(),
        balance: 1000,
        printed: None,
    }]));
    let seq = u64::try_from(reopened.len()).unwrap_or_default();
    if let Some(last) = reopened.last_mut() {
        last.seq = seq;
    }
    let fresh = Snapshot::fold(&reopened);
    assert!(
        fresh.shoe.is_none(),
        "a new table has no shoe until it says"
    );
    assert!(json_of(&fresh).get("shoe").is_none());
}

#[test]
fn the_card_events_serialize_as_the_spec_writes_them() {
    let opening = PublicEvent {
        v: EVENT_SCHEMA,
        seq: 2,
        body: EventBody::Shoe {
            view: view(1),
            reveal_at: None,
        },
    };
    let value = serde_json::to_value(&opening).unwrap_or_default();
    assert_eq!(value["kind"], "shoe");
    assert!(
        value.get("reveal_at").is_none(),
        "an unpaced shoe has no stamp"
    );
    assert_eq!(
        value["view"]["burn_card"],
        Value::Null,
        "burn_card is present"
    );
    assert_eq!(value["view"]["unseen"]["K"]["D"], 8);
    for key in [
        "decks",
        "remaining",
        "dealt",
        "burned",
        "cut_reached",
        "shoe",
    ] {
        assert!(value["view"].get(key).is_some(), "{key}");
    }

    let face_down = serde_json::to_value(PublicEvent {
        v: EVENT_SCHEMA,
        seq: 3,
        body: dealt("left", 0, None),
    })
    .unwrap_or_default();
    assert_eq!(
        face_down,
        json!({"v": EVENT_SCHEMA, "seq": 3, "kind": "dealt", "intent": 1, "spot": "left",
               "index": 0, "card": null, "reveal_at": 1_100})
    );
    let shown = serde_json::to_value(PublicEvent {
        v: EVENT_SCHEMA,
        seq: 4,
        body: turned("left", 0, card(Rank::Queen, Suit::D)),
    })
    .unwrap_or_default();
    assert_eq!(
        shown,
        json!({"v": EVENT_SCHEMA, "seq": 4, "kind": "turned", "intent": 1, "spot": "left",
               "index": 0, "card": {"rank": "Q", "suit": "D"}, "reveal_at": 1_200})
    );
    // And back.
    let back: PublicEvent = serde_json::from_value(shown).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(back.body, turned("left", 0, card(Rank::Queen, Suit::D)));
}

#[test]
fn a_table_without_cards_has_neither_key_in_its_snapshot() {
    let snapshot = Snapshot::fold(&stream(vec![
        EventBody::TableOpened {
            table: table(),
            balance: 1000,
            printed: None,
        },
        committed(1),
    ]));
    let value = json_of(&snapshot);
    assert!(value.get("cards").is_none(), "{value}");
    assert!(value.get("shoe").is_none(), "{value}");
}

/// A table's printed roster (BJ-25 #6) rides on `table_opened` into the snapshot, opaque to
/// the core: a table that serves one has it in `printed` until another table opens; a table
/// that serves none omits the field from the event and the snapshot.
#[test]
fn a_served_printed_roster_rides_on_table_opened_into_the_snapshot() {
    let printed = json!({"targets": [{"id": "a", "limit": 500, "printed": [{"name": "Win", "pays": 1, "per": 1}]}]});
    let events = stream(vec![EventBody::TableOpened {
        table: table(),
        balance: 1000,
        printed: Some(printed.clone()),
    }]);
    let event = serde_json::to_value(&events[0]).unwrap_or_default();
    assert_eq!(event["printed"], printed, "{event}");
    let served = Snapshot::fold(&events);
    assert_eq!(served.printed, Some(printed.clone()));
    assert_eq!(json_of(&served)["printed"], printed);

    let mut reopened = events;
    reopened.extend(stream(vec![EventBody::TableOpened {
        table: table(),
        balance: 1000,
        printed: None,
    }]));
    for (seq, event) in (1..).zip(reopened.iter_mut()) {
        event.seq = seq;
    }
    let plain = Snapshot::fold(&reopened);
    assert_eq!(plain.printed, None, "the next table's roster replaces it");
    assert!(json_of(&plain).get("printed").is_none());
    let event = serde_json::to_value(&reopened[1]).unwrap_or_default();
    assert!(event.get("printed").is_none(), "{event}");
}
