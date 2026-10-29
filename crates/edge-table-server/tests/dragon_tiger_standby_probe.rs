//! DT-02 hidden-state probe at the `TableServer` command seam. The twin uses only the
//! public `TableChance` seed derivation and the Rust rules' opaque continuation API.
use craps_terminal::{
    dragon_tiger::rules::Table,
    economy::{
        clock::{ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
        quote::types::{QuoteRequest, TableState},
    },
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    cards::{CardFamily, ShoeView},
    game::GameRegistry,
    protocol::{PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;
const SEED: [u8; 32] = [0x5e; 32];

fn assert_private_fields_absent(value: &Value) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                assert!(
                    ![
                        "origin_seed",
                        "shuffle_generation",
                        "continuation",
                        "prepared",
                        "quote_shoe",
                        "before",
                        "after"
                    ]
                    .contains(&key.as_str()),
                    "private continuation field {key}: {value}"
                );
                assert_private_fields_absent(value);
            }
        }
        Value::Array(values) => values.iter().for_each(assert_private_fields_absent),
        _ => {}
    }
}

fn card_faces(value: &Value, faces: &mut Vec<Value>) {
    match value {
        Value::Object(fields) => {
            if fields.len() == 2 && fields.contains_key("rank") && fields.contains_key("suit") {
                faces.push(value.clone());
            } else {
                fields.values().for_each(|v| card_faces(v, faces));
            }
        }
        Value::Array(values) => values.iter().for_each(|v| card_faces(v, faces)),
        _ => {}
    }
}

struct Probe {
    server: TableServer,
    journal: JournalHandle,
    folded: Snapshot,
    faces: Vec<Value>,
}
impl Probe {
    fn new() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), SEED)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let journal = ledger.journal_handle();
        Self {
            server: TableServer::new(
                Box::new(ledger),
                GameRegistry::standard(),
                Identity {
                    id: DEVELOPMENT,
                    name: "dev".into(),
                    label: "agent".into(),
                },
                Box::new(clock),
            ),
            journal,
            folded: Snapshot::fold(&[]),
            faces: vec![],
        }
    }
    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("probe", command).to_json();
        assert_private_fields_absent(&reply);
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}"));
        for event in events {
            self.folded.apply(&event);
        }
        assert_eq!(&self.folded, self.server.snapshot(), "fold equals served");
        let mut faces = vec![];
        card_faces(&reply, &mut faces);
        for face in faces {
            assert!(
                self.faces.contains(&face),
                "an uncommitted card leaked: {face}"
            );
        }
        assert_private_fields_absent(
            &serde_json::to_value(self.server.transcript().last())
                .unwrap_or_else(|e| unreachable!("transcript: {e}")),
        );
        reply
    }
}

// Flaky on the `Exact::decimal` overflow (hooks.rs, shared; held by S27 item 5): whether it overflows depends on the
// measured pace, so on timing; see seam/issues/27-s21-follow-ups-prices-and-fees.md; not this slot's.
#[test]
fn five_hundred_hands_preserve_shoe_order_quote_composition_and_privacy_across_reopens() {
    let mut probe = Probe::new();
    let mut twin = Table::new(table_seed(&SEED, DEVELOPMENT, "dragon-tiger", 0));
    let opened = probe.run(Command::OpenTable {
        game: "dragon-tiger".into(),
    });
    assert!(opened["ok"].is_object(), "{opened}");
    for n in 0..500_u32 {
        if n == 100 || n == 300 {
            let reopened = probe.run(Command::OpenTable {
                game: "dragon-tiger".into(),
            });
            assert!(reopened["ok"].is_object(), "{reopened}");
        }
        let prepared = twin
            .prepare_continuation()
            .unwrap_or_else(|e| unreachable!("prepare: {e}"));
        let shown = probe
            .server
            .snapshot()
            .shoe
            .clone()
            .unwrap_or_else(|| unreachable!("shoe view at hand {n}"));
        assert_eq!(shown.decks, 8);
        assert_eq!(shown.burned, 0);
        assert!(shown.burn_card.is_none());
        assert_eq!(
            FAMILY.shoe_state(&shown.unseen),
            Some(prepared.quote_shoe()),
            "hand {n}"
        );
        assert_eq!(prepared.quote_shoe(), twin.next_coup_shoe());
        // A balanced main book keeps the final no-tie composition admissible: one
        // unhedged main has zero house mean and positive variance there (A5).
        probe.run(Command::SelectChip { value: 50 });
        for target in ["dragon", "tiger"] {
            let placed = probe.run(Command::Place {
                target: target.into(),
                chips: 1,
            });
            assert!(placed["ok"].is_object(), "hand {n}: {placed}");
        }
        let quoted = probe.run(Command::Quote);
        assert!(quoted["ok"].is_object(), "hand {n}: {quoted}");
        let round = prepared.round();
        let dragon = serde_json::to_value(FAMILY.card(round.dragon.rank, round.dragon.suit))
            .unwrap_or_else(|e| unreachable!("card: {e}"));
        let tiger = serde_json::to_value(FAMILY.card(round.tiger.rank, round.tiger.suit))
            .unwrap_or_else(|e| unreachable!("card: {e}"));
        probe.faces.extend([dragon.clone(), tiger.clone()]);
        let committed = probe.run(Command::Commit { quote_id: None });
        assert!(committed["ok"].is_object(), "hand {n}: {committed}");
        let events = committed["events"]
            .as_array()
            .unwrap_or_else(|| unreachable!("events"));
        let accepted_at = events
            .iter()
            .position(|e| e["kind"] == "accepted")
            .unwrap_or_else(|| unreachable!("hand {n}: {committed}"));
        let committed_at = events
            .iter()
            .position(|e| e["kind"] == "committed")
            .unwrap_or_else(|| unreachable!("commit"));
        assert!(committed_at < accepted_at);
        for event in &events[..committed_at] {
            let mut faces = vec![];
            card_faces(event, &mut faces);
            assert!(faces.is_empty(), "new card before committed: {event}");
        }
        let outcome = &events
            .iter()
            .find(|e| e["kind"] == "outcome_determined")
            .unwrap_or_else(|| unreachable!("outcome"))["outcome"];
        assert_eq!(
            outcome["dragon"], dragon,
            "Dragon pops the last remaining card"
        );
        assert_eq!(outcome["tiger"], tiger, "Tiger pops the previous card");
        assert_eq!(outcome["shoe"], n / 208 + 1);
        assert_eq!(outcome["hand"], n % 208 + 1);
        let book_id = events[accepted_at]["book_id"].as_str().unwrap_or_default();
        let envelopes = probe.journal.envelopes();
        let accepted = envelopes
            .iter()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::Accepted(a) if a.book.0.to_string() == book_id => Some(a),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("accepted quote"));
        let request = QuoteRequest::from_terms(&accepted.quote.terms)
            .unwrap_or_else(|e| unreachable!("quote: {e}"));
        assert_eq!(
            request.table,
            TableState::Shoe {
                shoe: prepared.quote_shoe()
            }
        );
        twin.install_continuation(&prepared)
            .unwrap_or_else(|e| unreachable!("install: {e}"));
        assert_closing(&mut probe, &committed, &twin, n);
    }
}

fn assert_closing(probe: &mut Probe, committed: &Value, twin: &Table, n: u32) {
    let closing = &committed["state"]["shoe"];
    assert_eq!(closing["shoe"], (n + 1) / 208 + 1);
    assert_eq!(closing["remaining"], 416 - ((n + 1) % 208) * 2);
    assert_eq!(closing["dealt"], ((n + 1) % 208) * 2);
    let view: ShoeView =
        serde_json::from_value(closing.clone()).unwrap_or_else(|e| unreachable!("closing: {e}"));
    assert_eq!(FAMILY.shoe_state(&view.unseen), Some(twin.next_coup_shoe()));
    let account = probe.run(Command::Account);
    let credited = committed["events"]
        .as_array()
        .unwrap_or_else(|| unreachable!("events"))
        .iter()
        .find(|e| e["kind"] == "credited")
        .unwrap_or_else(|| unreachable!("credited at hand {n}"));
    assert_eq!(credited["balance"], account["ok"]["account"]["available"]);
    assert_eq!(committed["state"]["balance"], credited["balance"]);
}
