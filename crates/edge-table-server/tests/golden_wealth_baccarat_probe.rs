//! The boosted shoe adapter exposes only native public facts and preserves the native draw.
use craps_terminal::baccarat::rules::{Card, Hand};
use craps_terminal::boosted_baccarat::{
    economy,
    rules::{Bet, Round, Table},
};
use craps_terminal::economy::quote::{shoe::ShoeState, types::TableState};
use craps_terminal::golden_wealth_baccarat::rules::{Table as NativeTable, RULES};
use edge_table_server::games::golden_wealth_baccarat::boosted::shoe::{self, FAMILY};
use std::collections::BTreeMap;

fn cards(hand: &Hand) -> impl Iterator<Item = Card> + '_ {
    hand.player.iter().chain(&hand.banker).copied()
}

#[test]
fn five_hundred_coups_preserve_the_native_shoe_and_quote_composition() {
    let mut core = Table::new(0x172, &RULES);
    let mut native = NativeTable::new(0x172);
    let mut number = 1;
    let mut reshuffles = 0;
    let mut indicator = shoe::view(&core, number).burn_card;
    assert!(indicator.is_some(), "the opening indicator is public");
    let mut seen = ShoeState::fresh(8);
    let burn = indicator.unwrap_or_else(|| unreachable!("indicator"));
    seen = seen
        .seen(burn.rank.number(), FAMILY.suit_index(burn.suit))
        .unwrap_or_else(|| unreachable!("fresh indicator"));

    for coup in 0..500 {
        let before = shoe::view(&core, number);
        assert_eq!(FAMILY.shoe_state(&before.unseen), Some(seen), "coup {coup}");
        assert_eq!(
            before.burn_card, indicator,
            "one indicator throughout the shoe"
        );
        assert_eq!(
            before.remaining + before.dealt,
            416,
            "burns are included in native dealt"
        );
        assert_eq!(
            before.burned,
            u32::from(
                indicator
                    .unwrap_or_else(|| unreachable!("indicator"))
                    .rank
                    .number()
                    .min(10)
            )
        );
        let request = economy::request(&core, &BTreeMap::from([(Bet::Player, 100)]))
            .unwrap_or_else(|e| unreachable!("quote request: {e}"));
        let TableState::Shoe { shoe: quoted } = request.table else {
            unreachable!("a shared shoe quote")
        };
        assert_eq!(FAMILY.shoe_state(&before.unseen), Some(quoted));
        core.reshuffle_if_short();
        native.reshuffle_if_short();
        assert_eq!(
            shoe::view(&core, number),
            before,
            "pre-commit reshuffle is a no-op"
        );
        let round = core.next_round();
        let native_round = native.next_round();
        assert_eq!(round, native_round, "core and game constructor coup {coup}");
        for card in cards(&round.hand) {
            seen = seen
                .seen(card.rank, card.suit)
                .unwrap_or_else(|| unreachable!("dealt prefix"));
        }
        core.settle(round)
            .unwrap_or_else(|e| unreachable!("settlement: {e}"));
        native
            .settle(native_round)
            .unwrap_or_else(|e| unreachable!("native settlement: {e}"));
        let after = shoe::view(&core, number);
        assert_eq!(
            FAMILY.shoe_state(&after.unseen),
            Some(seen),
            "only native dealt cards leave unseen"
        );
        assert_eq!(after.burn_card, indicator);
        let short = after.remaining < 6;
        assert_eq!(after.cut_reached, short);
        core.reshuffle_if_short();
        native.reshuffle_if_short();
        if short {
            number += 1;
            reshuffles += 1;
            let fresh = shoe::view(&core, number);
            indicator = fresh.burn_card;
            let next = indicator.unwrap_or_else(|| unreachable!("new indicator"));
            seen = ShoeState::fresh(8);
            seen = seen
                .seen(next.rank.number(), FAMILY.suit_index(next.suit))
                .unwrap_or_else(|| unreachable!("fresh indicator"));
            assert_eq!(fresh.shoe, number);
            assert_eq!(FAMILY.shoe_state(&fresh.unseen), Some(seen));
        }
    }
    assert!(reshuffles >= 4, "the probe traverses several shoes");
}

#[test]
fn ten_thousand_seeded_native_coups_settle_without_failure() {
    for seed in 0..100_u64 {
        let mut table = Table::new(seed, &RULES);
        for _ in 0..100 {
            // Keep a valid native book independent of local-credit exhaustion.
            table.balance = 1_000_000;
            for bet in Bet::ALL {
                table.book.insert(bet, if bet.pair() { 100 } else { 500 });
            }
            let round = table.next_round();
            table
                .settle(round)
                .unwrap_or_else(|e| unreachable!("seed {seed}: {e}"));
            table.reshuffle_if_short();
        }
    }
}

use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::events::EconomicEvent,
    quote::types::QuoteRequest,
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    cards::{PublicCard, ShoeView},
    game::GameRegistry,
    protocol::{EventBody, PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GAME: &str = "golden-wealth-baccarat";
const SEED: [u8; 32] = [0x72; 32];

struct Probe {
    server: TableServer,
    ledger: edge_table_server::backend::local::JournalHandle,
    folded: Snapshot,
    events: Vec<PublicEvent>,
    clock: ScriptedClock,
}

impl Probe {
    fn new() -> Self {
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let ledger = LocalLedger::development(clock.clone(), SEED)
            .and_then(|ledger| ledger.with_house_donation(Cents(100_000_000_000_000)))
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        // Start the probe after the donation has entered the next hour's capacity.
        clock.advance(3_600);
        let handle = ledger.journal_handle();
        Self {
            server: TableServer::new(
                Box::new(ledger),
                GameRegistry::standard(),
                Identity {
                    id: DEVELOPMENT,
                    name: "dev".into(),
                    label: "agent".into(),
                },
                Box::new(clock.clone()),
            ),
            ledger: handle,
            folded: Snapshot::fold(&[]),
            events: Vec::new(),
            clock,
        }
    }

    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("probe", command).to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}"));
        for event in events {
            self.folded.apply(&event);
            self.events.push(event);
        }
        assert_eq!(
            &self.folded,
            self.server.snapshot(),
            "fold equals served after each command"
        );
        reply
    }

    /// Pick an admitted book from actual server responses, never from the reconstructed
    /// future hand. Pair-only books avoid the main law's costly enumeration until the
    /// native late-shoe rule requires main stakes.
    fn commit_coup(&mut self, late: bool, coup: usize) -> Value {
        self.clock.advance(3_600);
        self.run(Command::SelectChip { value: 100 });
        let targets: &[&str] = if late {
            &["player", "banker", "tie"]
        } else {
            &["player_pair", "banker_pair", "player", "banker", "tie"]
        };
        let mut refusals = Vec::new();
        for target in targets {
            let placed = self.run(Command::Place {
                target: (*target).into(),
                chips: 1,
            });
            assert!(
                placed["ok"].is_object(),
                "coup {coup}, place {target}: {placed}"
            );
            assert_eq!(
                placed["state"]["game"]["charged"],
                json!([]),
                "selection remains hidden before commit"
            );
            let before = placed["state"]["shoe"].clone();
            let reply = self.run(Command::Commit { quote_id: None });
            if reply["events"]
                .as_array()
                .is_some_and(|events| events.iter().any(|event| event["kind"] == "accepted"))
            {
                return reply;
            }
            assert!(
                ["A1", "A2", "A3", "A4", "A5", "A6", "A7"]
                    .iter()
                    .any(|rule| reply["refused"]["rule"] == *rule),
                "coup {coup}, unexpected refusal: {}",
                reply["refused"]
            );
            assert!(reply["events"].as_array().is_some_and(|events| events
                .iter()
                .all(|event| event["kind"] == "committed" || event["kind"] == "refused")));
            // A declined admission preserves both the shoe and the undisclosed selection.
            assert_eq!(reply["state"]["shoe"], before);
            assert_eq!(reply["state"]["game"]["charged"], json!([]));
            assert_eq!(reply["state"]["book"], placed["state"]["book"]);
            refusals.push(json!({"target":target, "refused":reply["refused"]}));
            self.run(Command::Clear);
        }
        unreachable!("coup {coup}: no target admitted: {refusals:?}")
    }
}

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

/// Card faces outside `charged`: a selection is virtual and never part of the shoe.
fn public_faces(value: &Value, out: &mut Vec<PublicCard>) {
    match value {
        Value::Object(map) => {
            if map.len() == 2 && map.contains_key("rank") && map.contains_key("suit") {
                if let Ok(card) = serde_json::from_value(value.clone()) {
                    out.push(card);
                }
            } else {
                for (key, child) in map {
                    if key != "charged" {
                        public_faces(child, out);
                    }
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| public_faces(v, out)),
        _ => {}
    }
}

fn assert_selection(events: &[Value], round: &Round, late_before: bool) {
    let committed_at = events
        .iter()
        .position(|e| e["kind"] == "committed")
        .unwrap_or_else(|| unreachable!("committed"));
    let outcome_at = events
        .iter()
        .position(|e| e["kind"] == "outcome_determined")
        .unwrap_or_else(|| unreachable!("outcome"));
    let selection = events
        .iter()
        .enumerate()
        .find(|(_, e)| {
            e["kind"] == "game_state"
                && e["state"]["charged"]
                    .as_array()
                    .is_some_and(|c| !c.is_empty())
        })
        .unwrap_or_else(|| unreachable!("selection"));
    assert!(selection.0 > committed_at, "selection follows commitment");
    let expected: Vec<Value> = round
        .lightning
        .iter()
        .map(|c| json!({"card":shoe::public(c.card), "charge":c.multiplier}))
        .collect();
    assert_eq!(
        selection.1["state"]["charged"],
        json!(expected),
        "selection is the rebuilt table's"
    );
    for event in &events[..outcome_at] {
        if event["kind"] == "game_state" {
            assert_eq!(
                event["state"]["late_shoe"], late_before,
                "late-shoe transition waits for the result"
            );
        }
    }
}

fn assert_dealt_and_turned(events: &[Value], hand: &Hand) {
    let order = deal_order(hand);
    let dealt: Vec<&Value> = events.iter().filter(|e| e["kind"] == "dealt").collect();
    let turned: Vec<&Value> = events.iter().filter(|e| e["kind"] == "turned").collect();
    assert_eq!(dealt.len(), order.len());
    assert_eq!(turned.len(), order.len());
    for ((spot, index, _), dealt) in order.iter().zip(dealt) {
        assert_eq!(dealt["spot"], *spot);
        assert_eq!(dealt["index"], *index);
    }
    let mut turns = order.clone();
    turns[..4].sort_by_key(|(spot, index, _)| (i32::from(*spot != "player"), *index));
    for ((spot, index, card), turned) in turns.iter().zip(turned) {
        assert_eq!(turned["spot"], *spot);
        assert_eq!(turned["index"], *index);
        assert_eq!(
            turned["card"],
            json!(shoe::public(*card)),
            "turned faces match rebuilt shoe"
        );
    }
}

fn assert_prefix(events: &[Value], dealt_prefix: &mut Vec<PublicCard>, number: u32, coup: usize) {
    // Check each event against the prefix as it is turned; outcomes may repeat those faces.
    for event in events {
        if event["kind"] == "turned" {
            dealt_prefix.push(
                serde_json::from_value(event["card"].clone())
                    .unwrap_or_else(|e| unreachable!("face: {e}")),
            );
        }
        if event["kind"] == "shoe" && event["view"]["shoe"].as_u64() != Some(u64::from(number)) {
            if let Ok(Some(card)) =
                serde_json::from_value::<Option<PublicCard>>(event["view"]["burn_card"].clone())
            {
                dealt_prefix.push(card);
            }
        }
        let mut faces = Vec::new();
        public_faces(event, &mut faces);
        for face in &faces {
            let shown = faces.iter().filter(|c| *c == face).count();
            let known = dealt_prefix.iter().filter(|c| *c == face).count();
            assert!(shown <= known, "coup {coup}: future face {face:?}: {event}");
        }
    }
}

fn assert_quoted_shoe(probe: &Probe, events: &[Value], before: &ShoeView) {
    let accepted = events
        .iter()
        .find(|e| e["kind"] == "accepted")
        .unwrap_or_else(|| unreachable!("accepted"));
    let book_id = accepted["book_id"].as_str().unwrap_or_default();
    let envelopes = probe.ledger.envelopes();
    let request = envelopes
        .iter()
        .find_map(|e| match &e.event {
            EconomicEvent::Accepted(a) if a.book.0.to_string() == book_id => Some(
                QuoteRequest::from_terms(&a.quote.terms)
                    .unwrap_or_else(|e| unreachable!("terms: {e}")),
            ),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("economy acceptance"));
    let TableState::Shoe { shoe: quoted } = request.table else {
        unreachable!("shoe quote")
    };
    assert_eq!(FAMILY.shoe_state(&before.unseen), Some(quoted));
}

fn record_progress(
    accepted: usize,
    shoe: u32,
    reshuffles: usize,
    late_changes: usize,
    elapsed: std::time::Duration,
) {
    if !accepted.is_multiple_of(25) {
        return;
    }
    // Outside the source tree: a run leaves nothing to commit. Progress is a convenience for
    // watching the long probe, so a failed write does not fail it.
    let progress = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("golden-wealth-baccarat-probe-progress.json");
    let _ = std::fs::write(
        progress,
        json!({
            "accepted_coups":accepted, "shoe":shoe, "reshuffles":reshuffles,
            "late_changes":late_changes, "elapsed_seconds":elapsed.as_secs(),
        })
        .to_string(),
    );
}

#[test]
fn five_hundred_streamed_coups_hide_future_cards_and_rebuild_the_same_selection() {
    let mut probe = Probe::new();
    let mut twin = NativeTable::new(table_seed(&SEED, DEVELOPMENT, GAME, 0));
    let mut core = Table::new(table_seed(&SEED, DEVELOPMENT, GAME, 0), &RULES);
    let mut number = 1;
    let opened = probe.run(Command::OpenTable { game: GAME.into() });
    assert!(opened["ok"].is_object(), "{opened}");
    assert_eq!(opened["state"]["game"]["charged"], json!([]));
    assert_eq!(
        opened["state"]["shoe"],
        serde_json::to_value(shoe::view(&twin, number)).unwrap_or_default()
    );
    let mut dealt_prefix: Vec<PublicCard> = Vec::new();
    // The burn indicator is intentionally public, including on later shoes.
    if let Some(card) = shoe::view(&twin, number).burn_card {
        dealt_prefix.push(card);
    }
    let started = std::time::Instant::now();
    let mut late_changes = 0;
    let mut reshuffles = 0;

    for n in 0..500 {
        let late_before = twin.cards_dealt >= 312;
        let before = shoe::view(&twin, number);
        twin.reshuffle_if_short();
        core.reshuffle_if_short();
        assert_eq!(
            shoe::view(&twin, number),
            before,
            "pre-commit reshuffle changes nothing"
        );
        let reply = probe.commit_coup(late_before, n);
        let round = twin.next_round();
        assert_eq!(
            round,
            core.next_round(),
            "both native constructors have identical sessions"
        );
        let events = reply["events"]
            .as_array()
            .unwrap_or_else(|| unreachable!("events"));
        assert_selection(events, &round, late_before);
        assert_dealt_and_turned(events, &round.hand);
        assert_prefix(events, &mut dealt_prefix, number, n);
        assert_quoted_shoe(&probe, events, &before);
        twin.settle(round.clone())
            .unwrap_or_else(|e| unreachable!("settle: {e}"));
        core.settle(round)
            .unwrap_or_else(|e| unreachable!("core settle: {e}"));
        let short = shoe::view(&twin, number).cut_reached;
        twin.reshuffle_if_short();
        core.reshuffle_if_short();
        if short {
            number += 1;
            reshuffles += 1;
        }
        let late_after = twin.cards_dealt >= 312;
        if late_before != late_after {
            late_changes += 1;
        }
        assert_eq!(reply["state"]["game"]["late_shoe"], late_after);
        assert_eq!(reply["state"]["game"]["charged"], json!([]));
        assert_eq!(reply["state"]["shoe"], json!(shoe::view(&twin, number)));
        let account = probe.run(Command::Account);
        assert_eq!(
            reply["state"]["balance"],
            account["ok"]["account"]["available"]
        );
        record_progress(n + 1, number, reshuffles, late_changes, started.elapsed());
    }
    assert!(
        late_changes >= 8,
        "both late-shoe transition directions are covered"
    );
    assert!(reshuffles >= 4);
    assert_eq!(Snapshot::fold(&probe.events), *probe.server.snapshot());
    assert!(probe
        .events
        .iter()
        .any(|e| matches!(e.body, EventBody::Credited { .. })));
}
