//! Books that outlive the round (seam S5, ADR 0006) at the protocol seam: the snapshot is a
//! fold of the stream, so a carried layout, its locked targets, a multi-book intent's
//! `last_net` and a deposit with a contract on are all rebuilt from events alone. Every new
//! field is omitted when empty, so a game that never carries (American Roulette) serializes
//! exactly as before.
use edge_table_server::protocol::{
    AccountMove, EventBody, PublicBook, PublicEvent, Snapshot, EVENT_SCHEMA,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn events(bodies: Vec<EventBody>) -> Vec<PublicEvent> {
    bodies
        .into_iter()
        .enumerate()
        .map(|(n, body)| PublicEvent {
            v: EVENT_SCHEMA,
            seq: n as u64 + 1,
            body,
        })
        .collect()
}

fn book(pairs: &[(&str, i64)]) -> PublicBook {
    pairs.iter().map(|(t, s)| ((*t).to_owned(), *s)).collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn committed(intent: u64, stake: i64) -> EventBody {
    EventBody::Committed {
        intent,
        book: PublicBook::new(),
        stake,
        at: 0,
        rate: edge_table_server::protocol::Rate::Normal,
    }
}

fn settled(intent: u64, book_id: Option<&str>, gross: i64, net: i64) -> EventBody {
    EventBody::Settled {
        intent,
        book_id: book_id.map(str::to_owned),
        gross,
        paid_now: gross,
        queued: 0,
        net,
        reveal_at: None,
    }
}

fn carry(layout: PublicBook, locked: BTreeSet<String>, total_bet: i64, balance: i64) -> EventBody {
    EventBody::BookChanged {
        command: "carry".into(),
        book: layout,
        locked,
        total_bet,
        balance,
        reveal_at: None,
    }
}

#[test]
fn a_carried_layout_comes_back_after_credited_with_its_locked_targets() {
    let layout = book(&[("line", 500), ("line.odds", 500)]);
    let snapshot = Snapshot::fold(&events(vec![
        committed(1, 500),
        settled(1, None, 0, -500),
        EventBody::Credited {
            intent: 1,
            balance: 9_000,
            reveal_at: None,
        },
        carry(layout.clone(), set(&["line", "line.odds"]), 1_000, 9_000),
    ]));
    assert_eq!(snapshot.book, layout);
    assert_eq!(snapshot.locked, set(&["line", "line.odds"]));
    assert_eq!(snapshot.total_bet, 1_000);
    assert_eq!(snapshot.balance, 9_000);
    let served = serde_json::to_value(&snapshot).unwrap_or_default();
    assert_eq!(served["locked"], json!(["line", "line.odds"]));

    // Credited empties the book and its locks; nothing carried leaves them empty, and the
    // snapshot then omits `locked`.
    let after = Snapshot::fold(&events(vec![
        carry(layout, set(&["line"]), 500, 9_000),
        committed(2, 500),
        EventBody::Credited {
            intent: 2,
            balance: 9_800,
            reveal_at: None,
        },
    ]));
    assert!(after.locked.is_empty());
    assert!(after.book.is_empty());
    let served = serde_json::to_value(&after).unwrap_or_default();
    assert!(served.get("locked").is_none(), "{served}");
}

#[test]
fn last_net_sums_the_intents_settlements_and_resets_at_committed() {
    let snapshot = Snapshot::fold(&events(vec![
        committed(1, 1_100),
        settled(1, Some("7"), 1_000, 500),
        settled(1, Some("8"), 0, -100),
        settled(1, Some("9"), 0, -500),
        EventBody::Credited {
            intent: 1,
            balance: 9_900,
            reveal_at: None,
        },
    ]));
    assert_eq!(snapshot.last_net, Some(-100));
    let next = Snapshot::fold(&events(vec![
        committed(1, 500),
        settled(1, None, 1_000, 500),
        committed(2, 500),
    ]));
    assert_eq!(next.last_net, None, "reset at committed");
}

#[test]
fn a_deposit_with_a_contract_on_keeps_the_locked_stake_out_of_the_balance() {
    // 600 on the layout, 500 of it a locked contract already paid for: only the riding 100
    // is a reservation against the available balance.
    let snapshot = Snapshot::fold(&events(vec![
        carry(
            book(&[("line", 500), ("spot.6", 100)]),
            set(&["line"]),
            600,
            8_900,
        ),
        EventBody::Deposited(AccountMove {
            amount: 1_000,
            available: 10_000,
            wallet: 0,
            claimable: 0,
        }),
    ]));
    assert_eq!(snapshot.balance, 9_900);
    assert_eq!(snapshot.total_bet, 600);
}

#[test]
fn the_new_fields_are_omitted_when_empty() {
    let plain: Vec<Value> = events(vec![
        EventBody::BookChanged {
            command: "place".into(),
            book: book(&[("red", 100)]),
            locked: BTreeSet::new(),
            total_bet: 100,
            balance: 900,
            reveal_at: None,
        },
        settled(1, None, 200, 100),
    ])
    .iter()
    .map(|e| serde_json::to_value(e).unwrap_or_default())
    .collect();
    assert!(plain[0].get("locked").is_none(), "{}", plain[0]);
    assert!(plain[1].get("book_id").is_none(), "{}", plain[1]);
    let carried = serde_json::to_value(settled(1, Some("12"), 0, -5)).unwrap_or_default();
    assert_eq!(carried["book_id"], "12");
    // An event from a server before S5 still decodes.
    let old: PublicEvent = serde_json::from_value(json!({
        "v": 2, "seq": 1, "kind": "book_changed", "command": "place",
        "book": {"red": 100}, "total_bet": 100, "balance": 900
    }))
    .unwrap_or_else(|e| unreachable!("decode: {e}"));
    assert!(matches!(old.body, EventBody::BookChanged { ref locked, .. } if locked.is_empty()));
}
