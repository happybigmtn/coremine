//! Baccarat's hidden-state probe (seam S3; spec "Testing Decisions"): the private shoe is
//! rebuilt from the development seed with the public table-chance derivation and the rule
//! crate's own `Table::new`, a scripted session of 200 coups is played in process on the local
//! ledger, and every event and snapshot is checked against the twin:
//! - every card in a whole reply is one the twin dealt, in a field that carries cards (each
//!   checked exactly against the twin), and a card the twin still holds face down that the
//!   current shoe has not dealt appears nowhere;
//! - the cards are dealt in shoe order;
//! - a shoe whose cut card came out is reshuffled before the next coup's quote (D72);
//! - the shoe view is the twin's; every quote conditions on the shoe view's `unseen`, except
//!   that while the view shows the cut card out a quote prices the next shoe's fresh
//!   composition (the crate's `next_coup_shoe`), and a quote asked before the Commit is the
//!   very quote the coup is accepted on;
//! - the folded stream is the served snapshot, and the balance is the economy's.
use craps_terminal::{
    baccarat::rules::{Card, Hand, Table, DECKS, RESHUFFLE_BELOW},
    economy::{
        clock::{ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
        quote::{
            shoe::ShoeState,
            types::{QuoteRequest, TableState},
        },
    },
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    cards::{PublicCard, ShoeView},
    game::GameRegistry,
    games::baccarat::shoe::{public, FAMILY},
    protocol::{EventBody, PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "baccarat";
const SEED: [u8; 32] = [0x5e; 32];
const COUPS: usize = 200;
/// The coup after which the table is opened again: a new table takes the next generation.
const REOPEN_AFTER: usize = 100;

/// The books the script cycles through: (chip, target, chips) placements.
const BOOKS: [&[(i64, &str, u32)]; 4] = [
    &[(100, "player", 1)],
    &[(100, "player", 1), (100, "tie", 1)],
    &[(100, "banker", 1), (50, "perfect_pair", 1)],
    // Player 0.50 is a preview below the minimum: the submission releases it.
    &[(100, "banker", 1), (50, "player", 1)],
];

struct Probe {
    server: TableServer,
    ledger: edge_table_server::backend::local::JournalHandle,
    events: Vec<PublicEvent>,
    /// The stream folded so far, one event at a time.
    folded: Snapshot,
    /// The shoe view the folded snapshot showed just before each `accepted`, by book ID.
    shown_at_acceptance: BTreeMap<String, ShoeView>,
}

fn card_of(value: &Value) -> Option<PublicCard> {
    serde_json::from_value(value.clone()).ok()
}

/// Every object in `value` that carries a card's `rank` and `suit`, however deep and whatever
/// else it carries (a card with metadata still counts, Codex review of daf1081b).
fn cards_in(value: &Value, out: &mut Vec<PublicCard>) {
    match value {
        Value::Object(map) => {
            if let (Some(rank), Some(suit)) = (map.get("rank"), map.get("suit")) {
                if let Some(card) = card_of(&serde_json::json!({"rank": rank, "suit": suit})) {
                    out.push(card);
                }
            }
            map.iter()
                .filter(|(key, _)| key.as_str() != "rank" && key.as_str() != "suit")
                .for_each(|(_, v)| cards_in(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| cards_in(v, out)),
        _ => {}
    }
}

fn face(card: PublicCard) -> String {
    format!("{card:?}")
}

/// What the stream may show at a moment: the cards dealt face up since the current shoe's
/// shuffle (by face, as a multiset), the coup on the felt, every outcome already checked
/// against the twin, and cards the twin still holds face down (the dealt coup's unused
/// window and the next coup's cards).
#[derive(Default)]
struct Shown {
    shoe_dealt: BTreeMap<String, usize>,
    on_felt: Vec<PublicCard>,
    outcomes: Vec<Value>,
    hidden: Vec<PublicCard>,
}

impl Shown {
    /// A new shoe: nothing of it has been dealt.
    fn new_shoe(&mut self) {
        self.shoe_dealt.clear();
    }

    fn deal(&mut self, cards: &[PublicCard]) {
        for card in cards {
            *self.shoe_dealt.entry(face(*card)).or_default() += 1;
        }
        self.on_felt = cards.to_vec();
    }
}

/// Every card in the whole of `reply` is accounted for by a card the twin dealt: each
/// `turned` (checked against the twin's position by the coup checks), the round's cards
/// (the coup on the felt, exactly), each outcome and history entry (one already checked
/// against the twin's hand); `dealt` carries no card; no other field carries a card at
/// all. A card the twin still holds face down that this shoe has not dealt appears nowhere.
fn assert_only_dealt(reply: &Value, shown: &Shown, at: &str) {
    let mut all = Vec::new();
    cards_in(reply, &mut all);
    let mut accounted = 0;
    let mut in_history = Vec::new();
    for entry in reply["state"]["history"].as_array().into_iter().flatten() {
        assert!(
            shown.outcomes.contains(entry),
            "{at}: a history entry is no checked outcome: {entry}"
        );
        cards_in(entry, &mut in_history);
    }
    accounted += in_history.len();
    let mut on_felt = Vec::new();
    cards_in(&reply["state"]["cards"], &mut on_felt);
    let mut felt: Vec<String> = on_felt.iter().copied().map(face).collect();
    let mut expected: Vec<String> = shown.on_felt.iter().copied().map(face).collect();
    felt.sort();
    expected.sort();
    assert_eq!(
        felt, expected,
        "{at}: the round's cards are the coup on the felt"
    );
    accounted += on_felt.len();
    let mut live = on_felt;
    for event in reply["events"].as_array().into_iter().flatten() {
        match event["kind"].as_str() {
            Some("dealt") => assert_eq!(event["card"], Value::Null, "{at}: {event}"),
            Some("turned") => {
                let card = card_of(&event["card"])
                    .unwrap_or_else(|| unreachable!("{at}: a turned card: {event}"));
                assert!(
                    shown.shoe_dealt.contains_key(&face(card)),
                    "{at}: turned outside this shoe's dealt cards: {event}"
                );
                live.push(card);
                accounted += 1;
            }
            Some("outcome_determined") => {
                assert!(
                    shown.outcomes.contains(&event["outcome"]),
                    "{at}: an outcome no twin hand made: {event}"
                );
                cards_in(&event["outcome"], &mut live);
                let mut cards = Vec::new();
                cards_in(&event["outcome"], &mut cards);
                accounted += cards.len();
            }
            _ => {}
        }
    }
    assert_eq!(
        all.len(),
        accounted,
        "{at}: a card in a field that carries none: {reply}"
    );
    let live: Vec<String> = live.iter().copied().map(face).collect();
    let felt: Vec<String> = shown.on_felt.iter().copied().map(face).collect();
    for card in &shown.hidden {
        let card = face(*card);
        if !shown.shoe_dealt.contains_key(&card) && !felt.contains(&card) {
            assert!(!live.contains(&card), "{at}: shows the undealt {card}");
        }
    }
}

impl Probe {
    fn new() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), SEED)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let handle = ledger.journal_handle();
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock),
        );
        Self {
            server,
            ledger: handle,
            events: Vec::new(),
            folded: Snapshot::fold(&[]),
            shown_at_acceptance: BTreeMap::new(),
        }
    }

    /// Runs `command`; keeps its events; checks the fold of the stream against the served
    /// snapshot.
    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("probe", command).to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}"));
        for event in events {
            if let EventBody::Accepted { book_id, .. } = &event.body {
                if let Some(shoe) = &self.folded.shoe {
                    self.shown_at_acceptance
                        .insert(book_id.clone(), shoe.clone());
                }
            }
            self.folded.apply(&event);
            self.events.push(event);
        }
        assert_eq!(&self.folded, self.server.snapshot(), "fold equals served");
        reply
    }

    fn available(&mut self) -> i64 {
        let reply = self.server.execute("probe", Command::Account).to_json();
        reply["ok"]["account"]["available"]
            .as_i64()
            .unwrap_or_else(|| unreachable!("account: {reply}"))
    }

    /// The shoe the snapshot showed just before book `book_id` was accepted.
    fn shoe_before(&self, book_id: &str) -> ShoeView {
        self.shown_at_acceptance
            .get(book_id)
            .cloned()
            .unwrap_or_else(|| unreachable!("a shoe before {book_id}"))
    }

    /// The ID of the quote the economy accepted book `book_id` on.
    fn accepted_quote_id(&self, book_id: &str) -> String {
        self.ledger
            .envelopes()
            .iter()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::Accepted(accepted) if accepted.book.0.to_string() == book_id => {
                    Some(accepted.quote.id.to_hex())
                }
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("no accepted book {book_id}"))
    }

    /// The remaining-shoe composition the economy quoted book `book_id` on.
    fn quoted_shoe(&self, book_id: &str) -> ShoeState {
        for envelope in self.ledger.envelopes() {
            if let EconomicEvent::Accepted(accepted) = &envelope.event {
                if accepted.book.0.to_string() == book_id {
                    let request = QuoteRequest::from_terms(&accepted.quote.terms)
                        .unwrap_or_else(|e| unreachable!("from_terms: {e}"));
                    let TableState::Baccarat { shoe, .. } = request.table else {
                        unreachable!("not a shoe quote: {:?}", request.table)
                    };
                    return shoe;
                }
            }
        }
        unreachable!("no accepted book {book_id}")
    }
}

/// The twin's hand in deal order: P1, B1, P2, B2, then Player's and Banker's third cards.
fn deal_order(hand: &Hand) -> Vec<(&'static str, u32, Card)> {
    let mut order = vec![
        ("player", 0, hand.player[0]),
        ("banker", 0, hand.banker[0]),
        ("player", 1, hand.player[1]),
        ("banker", 1, hand.banker[1]),
    ];
    if let Some(card) = hand.player.get(2) {
        order.push(("player", 2, *card));
    }
    if let Some(card) = hand.banker.get(2) {
        order.push(("banker", 2, *card));
    }
    order
}

fn assert_view_is_the_twins(view: &Value, twin: &Table, number: u32) {
    assert_eq!(view["shoe"], number, "{view}");
    assert_eq!(view["remaining"], twin.shoe_remaining, "{view}");
    assert_eq!(view["dealt"], twin.cards_dealt, "{view}");
    assert_eq!(view["burn_card"], Value::Null);
    assert_eq!(
        view["cut_reached"],
        twin.shoe_remaining < RESHUFFLE_BELOW,
        "{view}"
    );
    let shown: ShoeView =
        serde_json::from_value(view.clone()).unwrap_or_else(|e| unreachable!("view: {e}"));
    assert_eq!(FAMILY.shoe_state(&shown.unseen), Some(twin.unseen()));
}

/// Places coup `n`'s book of the script, checking no reply shows an undealt card. `quote`:
/// hover each target and ask for the quote too.
fn place_book(probe: &mut Probe, n: usize, shown: &Shown, quote: bool) -> Option<String> {
    for (chip, target, chips) in BOOKS[n % BOOKS.len()] {
        let chosen = probe.run(Command::SelectChip { value: *chip });
        assert_only_dealt(&chosen, shown, &format!("coup {n}, a chip"));
        let placed = probe.run(Command::Place {
            target: (*target).into(),
            chips: *chips,
        });
        assert!(placed["ok"].is_object(), "coup {n}: {placed}");
        assert_only_dealt(&placed, shown, &format!("coup {n}, an edit"));
        if quote {
            let hover = probe.run(Command::QuoteTarget {
                target: (*target).into(),
            });
            assert_only_dealt(&hover, shown, &format!("coup {n}, a hover"));
        }
    }
    if !quote {
        return None;
    }
    let quoted = probe.run(Command::Quote);
    assert!(quoted["ok"]["quote"].is_object(), "coup {n}: {quoted}");
    assert_only_dealt(&quoted, shown, &format!("coup {n}, the quote"));
    quoted["ok"]["quote"]["quote_id"]
        .as_str()
        .map(str::to_owned)
}

/// The coup's `dealt` events are the twin's cards in deal order, each turned as the twin's.
fn assert_dealt_in_shoe_order(events: &[Value], order: &[(&'static str, u32, Card)], n: usize) {
    let dealt_events: Vec<(String, u64)> = events
        .iter()
        .filter(|e| e["kind"] == "dealt")
        .map(|e| {
            (
                e["spot"].as_str().unwrap_or_default().to_owned(),
                e["index"].as_u64().unwrap_or(99),
            )
        })
        .collect();
    let expected: Vec<(String, u64)> = order
        .iter()
        .map(|(spot, index, _)| ((*spot).to_owned(), u64::from(*index)))
        .collect();
    assert_eq!(dealt_events, expected, "coup {n}");
    for (spot, index, card) in order {
        let turned = events
            .iter()
            .find(|e| e["kind"] == "turned" && e["spot"] == *spot && e["index"] == *index)
            .unwrap_or_else(|| unreachable!("coup {n}: {spot} {index} not turned"));
        assert_eq!(card_of(&turned["card"]), public(*card), "coup {n}");
    }
}

/// The cards the twin's next coup would deal: the unused end of the coup just dealt and the
/// shoe positions after it.
fn next_hand(twin: &Table) -> Vec<PublicCard> {
    let mut ahead = twin.clone();
    let coup = ahead
        .prepare_coup()
        .unwrap_or_else(|e| unreachable!("twin: {e}"));
    let hand = ahead.deal_coup(coup);
    hand.player
        .iter()
        .chain(&hand.banker)
        .filter_map(|card| public(*card))
        .collect()
}

/// The shoe the snapshot shows at rest is the twin's, and the next coup is priced on it: its
/// `unseen`, or a fresh shoe while it shows the cut card out (the crate's `next_coup_shoe`).
fn assert_rest_view_prices_the_next_coup(probe: &Probe, twin: &Table, number: u32, n: usize) {
    let view = probe
        .folded
        .shoe
        .clone()
        .unwrap_or_else(|| unreachable!("coup {n}: no shoe"));
    assert_eq!(view.shoe, number, "coup {n}");
    assert_eq!(
        view.cut_reached,
        twin.shoe_remaining < RESHUFFLE_BELOW,
        "coup {n}"
    );
    let priced = if view.cut_reached {
        Some(ShoeState::fresh(DECKS))
    } else {
        FAMILY.shoe_state(&view.unseen)
    };
    assert_eq!(priced, Some(twin.next_coup_shoe()), "coup {n}");
}

/// Between the Commit and the acceptance (`window`): one new shoe when the coup reshuffled,
/// fresh and the twin's; none otherwise.
fn assert_reshuffle_before_the_quote(
    window: &[Value],
    reshuffled: bool,
    twin: &Table,
    number: u32,
    n: usize,
) {
    let between: Vec<&Value> = window.iter().filter(|e| e["kind"] == "shoe").collect();
    if reshuffled {
        assert_eq!(between.len(), 1, "coup {n}: {window:?}");
        let view = &between[0]["view"];
        assert_eq!(view["dealt"], 0);
        assert_view_is_the_twins(view, twin, number);
        let shown: ShoeView =
            serde_json::from_value(view.clone()).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(
            FAMILY.shoe_state(&shown.unseen),
            Some(ShoeState::fresh(DECKS))
        );
    } else {
        assert!(between.is_empty(), "coup {n}: no reshuffle, no shoe");
    }
}

/// The coup's outcome, its cards exactly the twin's hand, from shoe `number`.
fn the_twins_outcome(events: &[Value], hand: &Hand, number: u32, n: usize) -> Value {
    let outcome = events
        .iter()
        .find(|e| e["kind"] == "outcome_determined")
        .map_or_else(
            || unreachable!("coup {n}: no outcome"),
            |e| e["outcome"].clone(),
        );
    let spot = |of: &[Card]| json!(of.iter().filter_map(|c| public(*c)).collect::<Vec<_>>());
    assert_eq!(outcome["player"], spot(&hand.player), "coup {n}");
    assert_eq!(outcome["banker"], spot(&hand.banker), "coup {n}");
    assert_eq!(outcome["shoe"], number, "coup {n}");
    outcome
}

#[test]
fn two_hundred_coups_show_only_dealt_cards_in_shoe_order() {
    let mut probe = Probe::new();
    let mut generation = 0;
    let mut twin = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, generation));
    let mut number = 1_u32;
    let mut shown = Shown {
        hidden: next_hand(&twin),
        ..Shown::default()
    };
    let mut reshuffles = 0;
    let mut quote_next = true;

    let opened = probe.run(Command::OpenTable { game: GAME.into() });
    assert_view_is_the_twins(&opened["state"]["shoe"], &twin, number);
    assert_only_dealt(&opened, &shown, "the opening");

    for n in 0..COUPS {
        if n == REOPEN_AFTER {
            generation += 1;
            twin = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, generation));
            number = 1;
            shown.new_shoe();
            shown.on_felt.clear();
            shown.hidden = next_hand(&twin);
            let reopened = probe.run(Command::OpenTable { game: GAME.into() });
            assert_view_is_the_twins(&reopened["state"]["shoe"], &twin, number);
            assert_only_dealt(&reopened, &shown, "the reopening");
            quote_next = true;
        }
        assert_rest_view_prices_the_next_coup(&probe, &twin, number, n);
        // The economy's exact law takes a while in a debug build: a quote every fourth coup
        // and on the first coup of every shoe (every Commit is quoted, and its acceptance is
        // checked below on every coup).
        let quote_id = place_book(&mut probe, n, &shown, quote_next || n.is_multiple_of(4));

        let committed = probe.run(Command::Commit { quote_id: None });
        assert!(committed["ok"].is_object(), "coup {n}: {committed}");

        // The twin readies and deals the same coup.
        let reshuffled = twin.shoe_remaining < RESHUFFLE_BELOW;
        let coup = twin
            .prepare_coup()
            .unwrap_or_else(|e| unreachable!("twin: {e}"));
        let events = committed["events"].as_array().cloned().unwrap_or_default();
        let at = |kind: &str| events.iter().position(|e| e["kind"] == kind);
        let (Some(committed_at), Some(accepted_at)) = (at("committed"), at("accepted")) else {
            unreachable!("coup {n}: {committed}")
        };
        if reshuffled {
            reshuffles += 1;
            number += 1;
            shown.new_shoe();
        }
        assert_reshuffle_before_the_quote(
            &events[committed_at..accepted_at],
            reshuffled,
            &twin,
            number,
            n,
        );

        // A quote asked before the Commit (on a fresh shoe while the cut card was out) is
        // the quote the coup was accepted on.
        let book_id = events[accepted_at]["book_id"].as_str().unwrap_or_default();
        if let Some(quote_id) = quote_id {
            assert_eq!(quote_id, probe.accepted_quote_id(book_id), "coup {n}");
        }
        // The quote conditioned on the shoe view's unseen, as the snapshot showed it then.
        let shown_shoe = probe.shoe_before(book_id);
        assert_eq!(
            FAMILY.shoe_state(&shown_shoe.unseen),
            Some(probe.quoted_shoe(book_id)),
            "coup {n}: the quote's shoe is the shoe view's unseen"
        );

        let hand = twin.deal_coup(coup);
        // Dealt order is shoe order; the turned cards are the twin's.
        let order = deal_order(&hand);
        assert_dealt_in_shoe_order(&events, &order, n);
        let cards: Vec<PublicCard> = order
            .iter()
            .filter_map(|(_, _, card)| public(*card))
            .collect();
        shown.deal(&cards);
        shown
            .outcomes
            .push(the_twins_outcome(&events, &hand, number, n));

        // After the coup: the twin's shoe, its cut card announcing the next coup's reshuffle.
        let after: Vec<&Value> = events[accepted_at..]
            .iter()
            .filter(|e| e["kind"] == "shoe")
            .collect();
        assert_eq!(after.len(), 1, "coup {n}");
        assert_view_is_the_twins(&after[0]["view"], &twin, number);
        let cut = after[0]["view"]["cut_reached"] == json!(true);
        shown.hidden = next_hand(&twin);
        assert_only_dealt(&committed, &shown, &format!("coup {n}, the commit"));
        quote_next = cut;

        let mut in_game = Vec::new();
        cards_in(&committed["state"]["game"], &mut in_game);
        assert!(in_game.is_empty(), "the game state shows no card");

        // The balance is the economy's.
        let credited = events
            .iter()
            .find(|e| e["kind"] == "credited")
            .unwrap_or_else(|| unreachable!("coup {n}: {committed}"));
        let available = probe.available();
        assert_eq!(credited["balance"], available, "coup {n}");
        assert_eq!(committed["state"]["balance"], available, "coup {n}");
    }
    assert!(reshuffles >= 1, "the script passes a cut card");
    assert_eq!(
        &Snapshot::fold(&probe.events),
        probe.server.snapshot(),
        "the whole stream folds to the served snapshot"
    );
}

#[test]
fn the_detector_counts_a_card_that_carries_metadata() {
    let leaked = serde_json::json!({"note": {"rank": "K", "suit": "H", "position": 7}, "x": [{"rank": "A", "suit": "S"}]});
    let mut found = Vec::new();
    cards_in(&leaked, &mut found);
    assert_eq!(found.len(), 2, "{found:?}");
}
