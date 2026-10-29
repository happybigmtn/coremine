//! This table's hidden-state probe (LB-02, grill Q58): the private shoe and the charged
//! cards are rebuilt from the development seed with the public table-chance derivation and
//! the rule crate's own `Table::new`, a scripted session of 500 coups is played in process on
//! the local ledger, and every reply is checked against the twin:
//! - before a coup's `committed` no reply carries a charged card of it (every `game_state`
//!   and the snapshot's `game` show none), and every card in a whole reply is accounted for:
//!   the last coup on the felt (exactly the twin's) or an outcome already checked;
//! - the coup's cards land face down in the twin's deal order and are turned to the twin's
//!   faces; the charged cards are the twin's; the outcome repeats both;
//! - the shoe view is the twin's: what remains, and `unseen` is the twin's unseen
//!   composition, which is the fresh shoe less every card turned and the burn indicator;
//! - the folded stream is the served snapshot after every command, and the balance is the
//!   economy's.
use craps_terminal::baccarat::rules::Card;
use craps_terminal::boosted_baccarat::rules::{Round, Table};
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use craps_terminal::economy::quote::shoe::ShoeState;
use craps_terminal::lightning_baccarat::rules::RULES;
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    cards::ShoeView,
    game::GameRegistry,
    games::lightning_baccarat::{coup::deal_order, shoe::FAMILY},
    protocol::{PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GAME: &str = "lightning-baccarat";
const SEED: [u8; 32] = [0x6b; 32];
const COUPS: usize = 500;
/// Eight decks.
const SHOE: usize = 416;

struct Probe {
    server: TableServer,
    clock: ScriptedClock,
    folded: Snapshot,
}

impl Probe {
    fn new() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), SEED)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock.clone()),
        );
        Self {
            server,
            clock,
            folded: Snapshot::fold(&[]),
        }
    }

    /// Runs `command` and checks the fold of the stream against the served snapshot.
    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("probe", command).to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}"));
        for event in &events {
            self.folded.apply(event);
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
}

fn public(card: Card) -> Value {
    json!(FAMILY.card(card.rank, card.suit))
}

/// Every `{rank, suit}` object in `value`, however deep.
fn cards_in(value: &Value, out: &mut Vec<Value>) {
    match value {
        Value::Object(map) => {
            if map.len() == 2 && map.contains_key("rank") && map.contains_key("suit") {
                out.push(value.clone());
                return;
            }
            map.values().for_each(|v| cards_in(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| cards_in(v, out)),
        _ => {}
    }
}

fn count(value: &Value) -> usize {
    let mut out = Vec::new();
    cards_in(value, &mut out);
    out.len()
}

/// A reply before the Commit: no charged card, and every card it carries is the last coup on
/// the felt (exactly) or a checked outcome in the history.
fn assert_nothing_hidden(reply: &Value, felt: &[Value], outcomes: &[Value], at: &str) {
    for event in reply["events"].as_array().into_iter().flatten() {
        if event["kind"] == "game_state" {
            assert_eq!(event["state"]["charged"], json!([]), "{at}: {event}");
        }
        assert_ne!(event["kind"], "dealt", "{at}: {event}");
        assert_ne!(event["kind"], "turned", "{at}: {event}");
    }
    let state = &reply["state"];
    if !state["game"].is_null() {
        assert_eq!(state["game"]["charged"], json!([]), "{at}: {state}");
    }
    let mut on_felt = Vec::new();
    cards_in(&state["cards"], &mut on_felt);
    let key = |cards: &[Value]| {
        let mut keys: Vec<String> = cards.iter().map(Value::to_string).collect();
        keys.sort();
        keys
    };
    assert_eq!(key(&on_felt), key(felt), "{at}: the felt is the last coup");
    let mut accounted = on_felt.len();
    for entry in state["history"].as_array().into_iter().flatten() {
        assert!(
            outcomes.contains(entry),
            "{at}: an unchecked outcome {entry}"
        );
        accounted += count(entry);
    }
    // The burn indicator is public from its shuffle (Q22, Codex e62b2fd9): every shoe view in
    // the reply may carry it.
    accounted += count(&state["shoe"]["burn_card"]);
    for event in reply["events"].as_array().into_iter().flatten() {
        if event["kind"] == "shoe" {
            accounted += count(&event["view"]["burn_card"]);
        }
    }
    assert_eq!(
        count(reply),
        accounted,
        "{at}: a card outside the felt and the history"
    );
}

/// The shoe view is the twin's, and `unseen` is the fresh shoe less every card turned since
/// the shuffle and the burn indicator (the face-down burns stay unseen).
fn assert_view_is_the_twins(view: &Value, twin: &Table, number: u32, turned: &[Card]) {
    let shown: ShoeView =
        serde_json::from_value(view.clone()).unwrap_or_else(|e| unreachable!("view {e}"));
    assert_eq!(shown.shoe, number, "{view}");
    let remaining = SHOE - twin.cards_dealt;
    assert_eq!(shown.remaining as usize, remaining, "{view}");
    assert_eq!(shown.cut_reached, remaining < 6, "{view}");
    let unseen = FAMILY
        .shoe_state(&shown.unseen)
        .unwrap_or_else(|| unreachable!("a whole composition: {view}"));
    let twins = ShoeState::from_cards(twin.unseen_cards().map(|card| (card.rank, card.suit)))
        .unwrap_or_else(|| unreachable!("the twin's shoe"));
    assert_eq!(unseen, twins, "{view}");
    let mut fresh = ShoeState::fresh(8);
    let mut missing = Vec::new();
    for card in turned {
        let slot = &mut fresh.counts[usize::from(card.rank - 1)][usize::from(card.suit)];
        *slot -= 1;
    }
    for (rank, row) in fresh.counts.iter().enumerate() {
        for (suit, fresh) in row.iter().enumerate() {
            let left = unseen.counts[rank][suit];
            assert!(
                left <= *fresh,
                "{view}: more unseen than the fresh shoe less the turned"
            );
            for _ in left..*fresh {
                missing.push(FAMILY.card(
                    u8::try_from(rank + 1).unwrap_or(0),
                    u8::try_from(suit).unwrap_or(0),
                ));
            }
        }
    }
    assert_eq!(
        missing.len(),
        1,
        "{view}: only the burn indicator is seen besides the turned"
    );
    // That one card is the indicator, and the view shows its face (Q22; Codex e62b2fd9).
    assert_eq!(
        shown.burn_card, missing[0],
        "{view}: the burn indicator's face"
    );
    assert!(
        shown.burn_card.is_some(),
        "{view}: a shoe shows its indicator"
    );
}

/// The coup's events against the twin's round.
fn assert_coup_is_the_twins(events: &[Value], round: &Round) {
    let dealt: Vec<(String, u64)> = events
        .iter()
        .filter(|e| e["kind"] == "dealt")
        .map(|e| {
            assert!(e["card"].is_null(), "face down: {e}");
            (
                e["spot"].as_str().unwrap_or_default().to_owned(),
                e["index"].as_u64().unwrap_or(9),
            )
        })
        .collect();
    let order = deal_order(&round.hand);
    let expected: Vec<(String, u64)> = order
        .iter()
        .map(|(spot, index, _)| ((*spot).to_owned(), u64::from(*index)))
        .collect();
    assert_eq!(dealt, expected, "dealt in the twin's deal order");
    for turned in events.iter().filter(|e| e["kind"] == "turned") {
        let at = order
            .iter()
            .find(|(spot, index, _)| turned["spot"] == *spot && turned["index"] == *index)
            .unwrap_or_else(|| unreachable!("a turned card the twin did not deal: {turned}"));
        assert_eq!(turned["card"], public(at.2), "{turned}");
    }
    let charged: Vec<Value> = round
        .lightning
        .iter()
        .map(|lit| json!({"card": public(lit.card), "charge": lit.multiplier}))
        .collect();
    let first_state = events
        .iter()
        .find(|e| e["kind"] == "game_state")
        .unwrap_or_else(|| unreachable!("the charges"));
    assert_eq!(first_state["state"]["charged"], json!(charged));
    let outcome = &events
        .iter()
        .find(|e| e["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("an outcome"))["outcome"];
    assert_eq!(outcome["charged"], json!(charged));
    let hand = |cards: &[Card]| json!(cards.iter().map(|c| public(*c)).collect::<Vec<_>>());
    assert_eq!(outcome["player"], hand(&round.hand.player));
    assert_eq!(outcome["banker"], hand(&round.hand.banker));
}

/// The script's book for coup `n`: mostly Pairs (which the economy prices without the shoe's
/// exact law), a main bet every fifth coup, a main bet alone late in the shoe.
fn script(n: usize, late: bool) -> Vec<Vec<&'static str>> {
    let first = if late {
        vec![if n.is_multiple_of(2) {
            "player"
        } else {
            "banker"
        }]
    } else {
        match n % 5 {
            0 => vec!["player", "player_pair"],
            2 => vec!["banker"],
            4 => vec!["banker_pair", "player_pair"],
            _ => vec!["player_pair"],
        }
    };
    vec![first, vec!["banker"], vec!["player"], vec!["player_pair"]]
}

#[test]
fn five_hundred_coups_show_no_card_before_its_time_and_every_card_is_the_twins() {
    let mut probe = Probe::new();
    let opened = probe.run(Command::OpenTable { game: GAME.into() });
    assert_nothing_hidden(&opened, &[], &[], "opening");
    let mut twin = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, 0), &RULES);
    let mut number = 1_u32;
    let mut turned: Vec<Card> = Vec::new();
    assert_view_is_the_twins(&opened["state"]["shoe"], &twin, number, &turned);
    let chip = probe.run(Command::SelectChip { value: 100 });
    assert_nothing_hidden(&chip, &[], &[], "a chip");

    let mut felt: Vec<Value> = Vec::new();
    let mut outcomes: Vec<Value> = Vec::new();
    let mut refusals = 0;
    for n in 0..COUPS {
        // A coup an hour keeps the session inside A2's hourly profit allowance.
        probe.clock.advance(3_600);
        let late = probe
            .server
            .snapshot()
            .game
            .as_ref()
            .is_some_and(|g| g["late_shoe"] == true);
        let mut committed = None;
        for book in script(n, late) {
            for target in book {
                let placed = probe.run(Command::Place {
                    target: target.into(),
                    chips: 1,
                });
                assert!(placed["ok"].is_object(), "coup {n}: {placed}");
                assert_nothing_hidden(&placed, &felt, &outcomes, &format!("coup {n}, an edit"));
            }
            let quoted = probe.run(Command::Quote);
            assert_nothing_hidden(&quoted, &felt, &outcomes, &format!("coup {n}, a quote"));
            let reply = probe.run(Command::Commit { quote_id: None });
            if reply["ok"].is_object() {
                committed = Some(reply);
                break;
            }
            refusals += 1;
            // A `committed` clears the felt, refused or not.
            felt.clear();
            assert_nothing_hidden(&reply, &felt, &outcomes, &format!("coup {n}, a refusal"));
            probe.run(Command::Clear);
        }
        let reply = committed.unwrap_or_else(|| unreachable!("coup {n}: every book refused"));
        let events: Vec<Value> = reply["events"].as_array().cloned().unwrap_or_default();
        assert_eq!(events[0]["kind"], "committed", "coup {n}");

        twin.reshuffle_if_short();
        let round = twin.next_round();
        assert_coup_is_the_twins(&events, &round);
        let outcome = events
            .iter()
            .find(|e| e["kind"] == "outcome_determined")
            .map(|e| e["outcome"].clone())
            .unwrap_or_default();
        assert_eq!(outcome["shoe"], number, "coup {n}");
        outcomes.push(outcome);
        turned.extend(round.hand.player.iter().chain(&round.hand.banker));
        felt = round
            .hand
            .player
            .iter()
            .chain(&round.hand.banker)
            .map(|card| public(*card))
            .collect();
        twin.settle(round).unwrap_or_else(|e| unreachable!("{e}"));
        // The module makes the next coup's shoe ready (and shows it) before its quote.
        let before = twin.cards_dealt;
        twin.reshuffle_if_short();
        if twin.cards_dealt < before {
            number += 1;
            turned.clear();
        }
        let shoe = events
            .iter()
            .rev()
            .find(|e| e["kind"] == "shoe")
            .unwrap_or_else(|| unreachable!("coup {n}: the shoe after the coup"));
        assert_view_is_the_twins(&shoe["view"], &twin, number, &turned);
        assert_eq!(shoe["view"], reply["state"]["shoe"]);
        assert_eq!(
            events.last().map(|e| e["state"]["charged"].clone()),
            Some(json!([]))
        );
    }
    assert!(
        number >= 5,
        "500 coups run through several shoes ({number})"
    );
    assert!(refusals < 50, "{refusals} refused books");
    let balance = probe.server.snapshot().balance;
    assert_eq!(probe.available(), balance, "the balance is the economy's");
}
