//! The public records a deciding round leaves (S4): `offered {intent, offers, revision}`,
//! `decided {intent, action, target?, revision, at}` and `stake_added {intent, book_id,
//! amount, kind}`, their wire shapes, and how the snapshot folds them (`phase: deciding`,
//! `offers`, `offers_revision`, the balance falling by an added stake). `stake_added` is
//! derived from the native transition, the book's added principal before and after the
//! acknowledged decision, never asked for as a second debit.
use edge_table_server::{
    decide::{stake_added, Offer},
    protocol::{EventBody, Phase, PublicEvent, Snapshot, EVENT_SCHEMA},
};
use serde_json::json;

fn event(seq: u64, body: EventBody) -> PublicEvent {
    PublicEvent {
        v: EVENT_SCHEMA,
        seq,
        body,
    }
}

fn hit() -> Offer {
    Offer {
        action: "hit".into(),
        label: "HIT".into(),
        key: 'h',
        target: Some("hand-1/1".into()),
        stake: None,
        room: None,
        unavailable: None,
    }
}

fn double() -> Offer {
    Offer {
        action: "double".into(),
        label: "DOUBLE".into(),
        key: 'd',
        target: Some("hand-1/1".into()),
        stake: Some(1_000),
        room: Some(4_000),
        unavailable: None,
    }
}

#[test]
fn the_records_have_their_wire_shapes() {
    let offered = event(
        5,
        EventBody::Offered {
            intent: Some(1),
            offers: vec![hit(), double()],
            revision: 0,
        },
    );
    assert_eq!(
        serde_json::to_value(&offered).unwrap_or_default(),
        json!({"v": EVENT_SCHEMA, "seq": 5, "kind": "offered", "intent": 1, "revision": 0,
               "offers": [
                 {"action": "hit", "label": "HIT", "key": "h", "target": "hand-1/1"},
                 {"action": "double", "label": "DOUBLE", "key": "d", "target": "hand-1/1",
                  "stake": 1000, "room": 4000}]})
    );
    let decided = event(
        6,
        EventBody::Decided {
            intent: 1,
            action: "insurance".into(),
            target: None,
            revision: 0,
            at: 1_792_000_000_123,
        },
    );
    assert_eq!(
        serde_json::to_value(&decided).unwrap_or_default(),
        json!({"v": EVENT_SCHEMA, "seq": 6, "kind": "decided", "intent": 1,
               "action": "insurance", "revision": 0, "at": 1_792_000_000_123_u64})
    );
    let added = event(
        7,
        EventBody::StakeAdded {
            intent: 1,
            book_id: "42".into(),
            amount: 500,
            kind: "insurance".into(),
        },
    );
    assert_eq!(
        serde_json::to_value(&added).unwrap_or_default(),
        json!({"v": EVENT_SCHEMA, "seq": 7, "kind": "stake_added", "intent": 1,
               "book_id": "42", "amount": 500, "stake_kind": "insurance"})
    );
    for record in [offered, decided, added] {
        let text = serde_json::to_string(&record).unwrap_or_default();
        let back: PublicEvent = serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(back, record);
    }
}

#[test]
fn an_added_stake_is_the_native_added_principal_after_less_before() {
    let added = stake_added(1, "42", 0, 1_000, "double");
    assert_eq!(
        added,
        Ok(Some(EventBody::StakeAdded {
            intent: 1,
            book_id: "42".into(),
            amount: 1_000,
            kind: "double".into(),
        }))
    );
    // Hit and stand move no principal: nothing is emitted.
    assert_eq!(stake_added(1, "42", 1_000, 1_000, "double"), Ok(None));
    // Principal never falls on a decision: the transition is inconsistent.
    assert!(stake_added(1, "42", 1_000, 500, "split").is_err());
}

#[test]
fn the_snapshot_folds_a_deciding_round() {
    let committed = EventBody::Committed {
        intent: 1,
        book: [("hand-1.main".to_owned(), 1_000)].into(),
        stake: 1_000,
        at: 1,
        rate: edge_table_server::protocol::Rate::Normal,
    };
    let mut events = vec![
        event(1, committed),
        event(
            2,
            EventBody::Offered {
                intent: Some(1),
                offers: vec![hit(), double()],
                revision: 0,
            },
        ),
    ];
    let snapshot = Snapshot::fold(&events);
    assert_eq!(snapshot.phase, Phase::Deciding);
    assert_eq!(snapshot.offers.len(), 2);
    assert_eq!(snapshot.offers_revision, Some(0));

    events.push(event(
        3,
        EventBody::Decided {
            intent: 1,
            action: "double".into(),
            target: Some("hand-1/1".into()),
            revision: 0,
            at: 2,
        },
    ));
    let snapshot = Snapshot::fold(&events);
    assert!(
        snapshot.offers.is_empty(),
        "the bar empties while a decision plays"
    );
    assert_eq!(snapshot.phase, Phase::Committed);
    let before = snapshot.balance;
    let bet = snapshot.total_bet;

    events.push(event(
        4,
        EventBody::StakeAdded {
            intent: 1,
            book_id: "1".into(),
            amount: 1_000,
            kind: "double".into(),
        },
    ));
    let snapshot = Snapshot::fold(&events);
    assert_eq!(snapshot.balance, before - 1_000);
    assert_eq!(snapshot.total_bet, bet + 1_000);

    events.push(event(
        5,
        EventBody::Credited {
            intent: 1,
            balance: 9_000,
            reveal_at: None,
        },
    ));
    let snapshot = Snapshot::fold(&events);
    assert_eq!(snapshot.phase, Phase::Open);
    assert!(snapshot.offers.is_empty());
    assert_eq!(snapshot.offers_revision, None);
}

#[test]
fn a_snapshot_without_a_deciding_round_serialises_as_before() {
    let snapshot = serde_json::to_value(Snapshot::fold(&[])).unwrap_or_default();
    assert!(snapshot.get("offers").is_none(), "{snapshot}");
    assert!(snapshot.get("offers_revision").is_none(), "{snapshot}");
}

#[test]
fn between_round_offers_leave_the_phase_alone() {
    // `offered {intent: None}` (spec: Rounds that wait for the player): a table's
    // between-round offers, such as a standing toggle or a commission mode, carry no
    // intent on the wire and set the offers without changing the phase.
    let between = event(
        1,
        EventBody::Offered {
            intent: None,
            offers: vec![hit()],
            revision: 0,
        },
    );
    let wire = serde_json::to_value(&between).unwrap_or_default();
    assert_eq!(
        wire,
        json!({"v": EVENT_SCHEMA, "seq": 1, "kind": "offered", "revision": 0,
               "offers": [{"action": "hit", "label": "HIT", "key": "h", "target": "hand-1/1"}]})
    );
    let back: PublicEvent = serde_json::from_value(wire).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(back, between);

    let before = Snapshot::fold(&[]).phase;
    let snapshot = Snapshot::fold(&[between]);
    assert_eq!(snapshot.phase, before, "no round is deciding");
    assert_eq!(snapshot.offers.len(), 1);
    assert_eq!(snapshot.offers_revision, Some(0));

    // During a committed round a between-round offer does not make the round decide.
    let committed = EventBody::Committed {
        intent: 1,
        book: [("hand-1.main".to_owned(), 1_000)].into(),
        stake: 1_000,
        at: 1,
        rate: edge_table_server::protocol::Rate::Normal,
    };
    let snapshot = Snapshot::fold(&[
        event(1, committed),
        event(
            2,
            EventBody::Offered {
                intent: None,
                offers: vec![double()],
                revision: 0,
            },
        ),
    ]);
    assert_eq!(snapshot.phase, Phase::Committed);
    assert_eq!(snapshot.offers.len(), 1);
}
