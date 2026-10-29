//! LJ-15, the hidden-state probe at the Table Server's seam (spec "Testing Decisions"; grill
//! log Q146, F4, G1, G9; ADR 0003). One session plays 500 hands on the development ledger (a
//! manual clock, the journeys' donation) with seeded books and decisions, and the probe
//! rebuilds what is hidden from table chance alone: the rule crate's own table and offer draw
//! from the public derivation (the twin, which never reads the module) replay the same books
//! and decisions. It checks that
//!
//! 1. every card the stream deals or turns is the twin's next card, in shoe order, and the
//!    deal's `unseen` is the fresh shoe less the three face-up cards;
//! 2. the hole card is `null` until `turned`, in every event and snapshot;
//! 3. nothing published before a hand's `accepted` holds its offer: no event, snapshot, quote,
//!    error, statistic, transcript record, journal envelope or Debug rendering of a reply,
//!    including around refused commits (a stale quote, and a book the economy refuses after
//!    the module froze the offer, G1);
//! 4. the offer published at `accepted` equals the rebuilt pending offer, kept across refusals;
//! 5. `offer` is null between `credited` and the next `accepted`;
//! 6. the published carry equals `open_carry()` after every reply between hands;
//! 7. each winning hand's jar shown in the outcome equals its real settlement's category.
//!
//! The counterfactual half (the hole card, the next undealt card at a split and all six offers
//! swapped) needs a recorded deck inside the module, so it lives in the slot's `probe_tests.rs`.
mod lightning_blackjack_support;

use craps_terminal::blackjack::{
    economy::winning_category,
    rules::{Bet, Card, Decision, Phase, Table},
};
use craps_terminal::economy::{
    adapter::Wallet,
    clock::ScriptedClock,
    journal::events::{EconomicEvent, TransferSource},
    quote::shoe::ShoeState,
    units::Cents,
};
use craps_terminal::lightning_blackjack::rules::Lightning;
use edge_table_server::{
    backend::{
        local::{JournalHandle, DEVELOPMENT},
        LedgerBackend,
    },
    cards::CardFamily,
    decide::{DecideArgs, RequestId},
    server::{Command, Reply, TableServer},
};
use lightning_blackjack_support::{
    game, ledger, ledger_carry, must, noon_of, session, twin, GAME, MAIN,
};
use serde_json::{json, Value};

const HANDS: usize = 500;
const SEED: [u8; 32] = [0x9b; 32];
/// The player's funds for the campaign (a test deposit, not the economy's): far past any book.
const FUNDS: i64 = 10_000_000;
/// The largest book composed: inside what the donated ledger admits (22.00, LJ-15's evidence).
const LARGEST: i64 = 1_500;
/// A book the economy refuses after the module froze the hand's offer (G1).
const REFUSED_BOOK: i64 = 10_000;
const FAMILY: CardFamily = CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES;

/// Seeded choices (xorshift64*), so the hands cover insurance, splits and doubles.
struct Chooser(u64);

impl Chooser {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % bound
    }
}

#[derive(Debug, Default)]
struct Seen {
    hands: usize,
    deciding_replies: usize,
    insured: usize,
    splits: usize,
    doubles: usize,
    stale_quotes: usize,
    economy_refusals: usize,
    errors: usize,
    quotes: usize,
    statistics: usize,
    rebets: usize,
    covered_hands: usize,
    winning_jars: usize,
    window_replies: usize,
}

struct Probe {
    server: TableServer,
    wallet: Wallet,
    journal: JournalHandle,
    clock: ScriptedClock,
    day: i64,
    /// The twin's table and offer draw.
    table: Table,
    draw: Lightning,
    chooser: Chooser,
    requests: u64,
    seen: Seen,
}

fn card(card: Card) -> Value {
    json!(FAMILY.card(card.rank, card.suit))
}

fn spot(hand: usize) -> String {
    format!("hand-1/{}", hand + 1)
}

/// A card event as the probe compares them: `(kind, spot, index, card)`.
fn shown(kind: &str, spot: &str, index: usize, card: &Value) -> Value {
    json!([kind, spot, index, card])
}

/// The reply's card events, in order.
fn card_events(reply: &Value) -> Vec<Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| matches!(event["kind"].as_str(), Some("dealt" | "turned")))
        .map(|event| json!([event["kind"], event["spot"], event["index"], event["card"]]))
        .collect()
}

fn events<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}

/// Whether `value` holds `offer` anywhere, as a six-number array, outside `history` (the
/// snapshot's earlier outcomes, public since their own hands).
fn holds(value: &Value, offer: [u8; 6]) -> bool {
    match value {
        Value::Array(items) => {
            let equal = items.len() == 6
                && items
                    .iter()
                    .zip(offer)
                    .all(|(item, m)| item.as_u64() == Some(u64::from(m)));
            equal || items.iter().any(|item| holds(item, offer))
        }
        Value::Object(fields) => fields
            .iter()
            .any(|(key, field)| key != "history" && holds(field, offer)),
        _ => false,
    }
}

/// No `offer`, `round_offer` or `quotes` holds anything outside `history`.
fn offers_null(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().all(offers_null),
        Value::Object(fields) => fields.iter().all(|(key, field)| {
            key == "history"
                || (if matches!(key.as_str(), "offer" | "round_offer" | "quotes") {
                    field.is_null()
                } else {
                    offers_null(field)
                })
        }),
        _ => true,
    }
}

/// `value` without its `history` fields: the earlier outcomes a statistics read returns,
/// public since their own hands, whose offers may repeat this hand's.
fn without_history(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(without_history).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(key, _)| *key != "history")
                .map(|(key, field)| (key.clone(), without_history(field)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The offer written out as JSON and as Rust prints it, as a string field would carry it.
fn written(offer: [u8; 6]) -> [String; 2] {
    [json!(offer).to_string(), format!("{offer:?}")]
}

/// The two Debug renderings an offer would take in a trace: Rust's array and `serde_json`'s.
fn traces(offer: [u8; 6]) -> [String; 2] {
    [format!("{offer:?}"), format!("{:?}", json!(offer))]
}

impl Probe {
    fn new() -> Self {
        let (root, clock) = ledger(SEED);
        let wallet = root
            .seat(DEVELOPMENT)
            .unwrap_or_else(|| unreachable!("the development seat"))
            .wallet()
            .clone();
        let account = wallet.account();
        must(
            wallet
                .economy_mut()
                .deposit(account, Cents(FUNDS), TransferSource::External),
        );
        let journal = root.journal_handle();
        let server = session(root, "agent", &clock);
        let (table, draw) = twin(&SEED);
        let mut probe = Self {
            server,
            wallet,
            journal,
            clock,
            day: 1,
            table,
            draw,
            chooser: Chooser(0x159b_0000_0000_0001),
            requests: 0,
            seen: Seen::default(),
        };
        noon_of(&probe.clock, probe.day);
        for command in [Command::Account, Command::OpenTable { game: GAME.into() }] {
            let (reply, _) = probe.execute(command);
            assert!(reply["ok"].is_object(), "{reply}");
        }
        probe
    }

    /// How many envelopes the economy has journaled (without copying them).
    fn journaled(&self) -> usize {
        self.wallet.economy().log().len()
    }

    fn execute(&mut self, command: Command) -> (Value, Reply) {
        let reply = self.server.execute("probe", command);
        (reply.to_json(), reply)
    }

    /// A reply before the hand's `accepted`: it holds nothing of `offer`, in its wire form
    /// (events, snapshot, quote, refusal) or its Debug rendering; and between hands its
    /// carry is the ledger's.
    fn before_acceptance(&mut self, wire: &Value, reply: &Reply, offer: [u8; 6]) {
        self.seen.window_replies += 1;
        assert!(
            !holds(wire, offer),
            "offer {offer:?} before accepted: {wire}"
        );
        let text = without_history(wire).to_string();
        for written in written(offer) {
            assert!(
                !text.contains(&written),
                "offer as text before accepted: {wire}"
            );
        }
        assert!(offers_null(wire), "an offer field before accepted: {wire}");
        let outcome = reply.outcome.as_ref().map(without_history);
        let rendered = format!("{:?} {outcome:?}", reply.events);
        for trace in traces(offer) {
            assert!(!rendered.contains(&trace), "offer in a trace: {rendered}");
        }
        if wire["state"]["phase"] == "open" {
            assert_eq!(game(wire)["carry"], ledger_carry(&self.wallet), "{wire}");
        }
    }

    /// A betting command of the window: it may be refused (an error), never with the offer.
    fn betting(&mut self, command: Command, offer: [u8; 6]) -> Value {
        let (wire, reply) = self.execute(command);
        if wire["refused"].is_object() {
            self.seen.errors += 1;
        }
        self.before_acceptance(&wire, &reply, offer);
        wire
    }

    /// Composes a book of 1.00, 2.00 and 5.00 chips in a seeded order, at most `LARGEST`.
    fn compose(&mut self, offer: [u8; 6]) -> i64 {
        let mut main = 0;
        let mut placed = false;
        while !placed || (main < LARGEST - 500 && self.chooser.below(3) != 0) {
            let chip = [100, 200, 500][usize::try_from(self.chooser.below(3)).unwrap_or(0)];
            let chips = 1 + u32::try_from(self.chooser.below(2)).unwrap_or(0);
            if main + chip * i64::from(chips) > LARGEST {
                break;
            }
            self.betting(Command::SelectChip { value: chip }, offer);
            let placed_reply = self.betting(
                Command::Place {
                    target: MAIN.into(),
                    chips,
                },
                offer,
            );
            assert!(placed_reply["ok"].is_object(), "{placed_reply}");
            main += chip * i64::from(chips);
            placed = true;
        }
        main
    }

    /// The hand's betting window: errors, quotes, statistics, rebet, double, refused commits,
    /// then the accepted DEAL's reply and the book's Main.
    fn deal(&mut self, n: usize, offer: [u8; 6]) -> (Value, i64) {
        let journaled = self.journaled();
        let recorded = self.server.transcript().len();
        if n.is_multiple_of(13) {
            for command in [
                Command::Undo,
                Command::Place {
                    target: "hand-2.main".into(),
                    chips: 1,
                },
                Command::Commit { quote_id: None },
            ] {
                let refused = self.betting(command, offer);
                assert!(refused["refused"].is_object(), "{refused}");
            }
        }
        let rebet = n.is_multiple_of(7) && n > 0;
        let mut main = if rebet {
            let wire = self.betting(Command::Rebet, offer);
            assert!(wire["ok"].is_object(), "{wire}");
            self.seen.rebets += 1;
            wire["state"]["total_bet"].as_i64().unwrap_or_default()
        } else {
            self.compose(offer)
        };
        if n.is_multiple_of(11) && main * 2 <= LARGEST {
            let wire = self.betting(Command::Double, offer);
            assert!(wire["ok"].is_object(), "{wire}");
            main *= 2;
        }
        if n.is_multiple_of(4) {
            let wire = self.betting(
                Command::QuoteTarget {
                    target: MAIN.into(),
                },
                offer,
            );
            assert!(wire["ok"].is_object(), "{wire}");
            self.seen.quotes += 1;
        }
        if n.is_multiple_of(10) {
            let wire = self.betting(Command::Statistics { window: 50 }, offer);
            assert!(wire["ok"].is_object(), "{wire}");
            self.seen.statistics += 1;
        }
        if n.is_multiple_of(5) {
            let stale = self.betting(
                Command::Commit {
                    quote_id: Some("0".repeat(64)),
                },
                offer,
            );
            assert_eq!(stale["refused"]["rule"], "quote_changed", "{stale}");
            self.seen.stale_quotes += 1;
        }
        if n.is_multiple_of(9) {
            // The economy refuses a book far past the live limit after the module drew and
            // froze the hand's offer: it records only its own refusal (no money moves, the
            // carry stays open, Q67) and the offer stays hidden.
            let before = self.journaled();
            let carry = self.wallet.open_carry();
            self.betting(Command::Clear, offer);
            self.betting(
                Command::SelectChip {
                    value: REFUSED_BOOK,
                },
                offer,
            );
            self.betting(
                Command::Place {
                    target: MAIN.into(),
                    chips: 1,
                },
                offer,
            );
            let refused = self.betting(Command::Commit { quote_id: None }, offer);
            assert!(refused["refused"].is_object(), "{refused}");
            let written = self.journal.envelopes_since(before);
            assert!(
                written
                    .iter()
                    .all(|envelope| matches!(envelope.event, EconomicEvent::Refused(_))),
                "a refusal moves nothing: {written:?}"
            );
            assert_eq!(self.wallet.open_carry(), carry, "the carry stays open");
            self.seen.economy_refusals += 1;
            self.betting(Command::Clear, offer);
            main = self.compose(offer);
        }
        let quote_id = (n.is_multiple_of(3)).then(|| {
            let quoted = self.betting(Command::Quote, offer);
            self.seen.quotes += 1;
            quoted["ok"]["quote"]["quote_id"]
                .as_str()
                .unwrap_or_else(|| unreachable!("a quote id: {quoted}"))
                .to_owned()
        });
        let carry = self.server.snapshot().game.clone().unwrap_or_default()["carry"].clone();
        let (wire, reply) = self.execute(Command::Commit { quote_id });
        assert!(wire["ok"].is_object(), "hand {n}: {wire}");
        self.accepted(&wire, &reply, offer, &carry, main);
        self.window_records(journaled, recorded, offer);
        (wire, main)
    }

    /// The accepted DEAL: nothing before `accepted` holds the offer, which is published next
    /// with the charge the hand redeems.
    fn accepted(&mut self, wire: &Value, reply: &Reply, offer: [u8; 6], carry: &Value, main: i64) {
        let stream = wire["events"].as_array().cloned().unwrap_or_default();
        let at = stream
            .iter()
            .position(|event| event["kind"] == "accepted")
            .unwrap_or_else(|| unreachable!("accepted: {wire}"));
        for event in &stream[..=at] {
            assert!(!holds(event, offer) && offers_null(event), "{event}");
        }
        for (event, typed) in stream[..=at].iter().zip(&reply.events) {
            let rendered = format!("{typed:?}");
            for trace in traces(offer) {
                assert!(!rendered.contains(&trace), "offer in {event}");
            }
        }
        let published = &stream[at + 1];
        assert_eq!(published["kind"], "game_state", "{wire}");
        assert_eq!(
            published["state"]["offer"],
            json!(offer),
            "the rebuilt pending offer"
        );
        let consumed = &published["state"]["consumed"];
        if carry.is_object() {
            self.seen.covered_hands += 1;
            let covered = main.min(carry["limit"].as_i64().unwrap_or_default());
            assert_eq!(
                consumed,
                &json!({
                    "multiplier": carry["multiplier"],
                    "limit": carry["limit"],
                    "qualified": covered,
                    "ordinary": main - covered,
                }),
                "{wire}"
            );
        } else {
            assert!(consumed.is_null(), "{wire}");
        }
    }

    /// The transcript records and journal envelopes written before the hand's `accepted`
    /// hold nothing of its offer, as JSON lines or in Debug.
    fn window_records(&self, journaled: usize, recorded: usize, offer: [u8; 6]) {
        let records = &self.server.transcript()[recorded..];
        let (last, earlier) = records
            .split_last()
            .unwrap_or_else(|| unreachable!("the DEAL's record"));
        for record in earlier {
            let line = must(serde_json::to_value(record));
            assert!(!holds(&line, offer) && offers_null(&line), "{line}");
        }
        let at = last
            .events
            .iter()
            .position(|event| {
                matches!(
                    event.body,
                    edge_table_server::protocol::EventBody::Accepted { .. }
                )
            })
            .unwrap_or_else(|| unreachable!("the DEAL's accepted"));
        for event in &last.events[..=at] {
            let line = must(serde_json::to_value(event));
            assert!(!holds(&line, offer) && offers_null(&line), "{line}");
        }
        let envelopes = self.journal.envelopes_since(journaled);
        let accepted = envelopes
            .iter()
            .position(|envelope| matches!(envelope.event, EconomicEvent::Accepted(_)))
            .unwrap_or_else(|| unreachable!("the economy accepted the book"));
        for envelope in &envelopes[..=accepted] {
            let line = must(serde_json::to_value(envelope));
            assert!(!holds(&line, offer), "{line}");
            let rendered = format!("{envelope:?}");
            for trace in traces(offer) {
                assert!(!rendered.contains(&trace), "{rendered}");
            }
        }
    }

    /// The twin deals the same book from its own shoe and offer draw: the reply's cards are
    /// its first four, the hole face down, and the deal's `unseen` the fresh shoe less the
    /// three face-up cards.
    fn twin_deal(&mut self, wire: &Value, main: i64) -> Vec<Value> {
        must(self.table.clear());
        self.table.balance = 1_000_000_000;
        must(self.table.place(0, Bet::Main, main));
        let offer = self.draw.pending_offer();
        self.draw.freeze(&self.table, offer);
        self.draw.publish_offer();
        must(self.table.deal());
        must(self.table.reveal_opening());
        let hand = &self.table.seats[0].hands[0];
        let mut expected = vec![
            shown("dealt", &spot(0), 0, &card(hand.cards[0])),
            shown("dealt", "dealer", 0, &card(self.table.dealer[0])),
            shown("dealt", &spot(0), 1, &card(hand.cards[1])),
            shown("dealt", "dealer", 1, &Value::Null),
        ];
        let mut fresh = ShoeState::fresh(8);
        for face_up in [hand.cards[0], self.table.dealer[0], hand.cards[1]] {
            fresh.counts[usize::from(face_up.rank - 1)][usize::from(face_up.suit)] -= 1;
        }
        let shoe = events(wire, "shoe");
        assert_eq!(shoe.len(), 1, "one fresh shoe per deal: {wire}");
        assert_eq!(
            shoe[0]["view"]["unseen"],
            json!(FAMILY.unseen(&fresh)),
            "{wire}"
        );
        assert_eq!(shoe[0]["view"]["remaining"], 413, "{wire}");
        self.complete_if_over(&mut expected);
        expected
    }

    /// When the twin's hand needs no decision, its dealer completes: the hole turns, then
    /// the dealer's draws, in shoe order.
    fn complete_if_over(&mut self, expected: &mut Vec<Value>) {
        if matches!(self.table.phase, Phase::Insurance | Phase::Player) {
            return;
        }
        must(self.table.complete_dealer());
        expected.push(shown("turned", "dealer", 1, &card(self.table.dealer[1])));
        for (index, drawn) in self.table.dealer.iter().enumerate().skip(2) {
            expected.push(shown("dealt", "dealer", index, &card(*drawn)));
        }
    }

    /// The twin takes `decision`: the cards the reply must show for it, in shoe order.
    fn twin_decide(&mut self, decision: Decision) -> Vec<Value> {
        let turn = self.table.turn.map(|(_, hand)| hand);
        must(self.table.decide(decision));
        let hands = &self.table.seats[0].hands;
        let mut expected = Vec::new();
        match (decision, turn) {
            (Decision::Hit | Decision::Double, Some(hand)) => {
                let cards = &hands[hand].cards;
                expected.push(shown(
                    "dealt",
                    &spot(hand),
                    cards.len() - 1,
                    &card(cards[cards.len() - 1]),
                ));
            }
            (Decision::Split, Some(hand)) => {
                expected.push(shown(
                    "dealt",
                    &spot(hand + 1),
                    0,
                    &card(hands[hand + 1].cards[0]),
                ));
                expected.push(shown("dealt", &spot(hand), 1, &card(hands[hand].cards[1])));
                expected.push(shown(
                    "dealt",
                    &spot(hand + 1),
                    1,
                    &card(hands[hand + 1].cards[1]),
                ));
            }
            _ => {}
        }
        self.complete_if_over(&mut expected);
        expected
    }

    /// A seeded choice among the deciding round's available offers.
    fn choose(&mut self, wire: &Value) -> (String, Option<String>, Decision) {
        let available: Vec<&Value> = wire["state"]["offers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|offer| offer["unavailable"].is_null())
            .collect();
        let has = |action: &str| available.iter().any(|offer| offer["action"] == action);
        let total = game(wire)["hands"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|hand| Some(&hand["id"]) == Some(&game(wire)["turn"]))
            .and_then(|hand| hand["total"].as_u64())
            .unwrap_or(0);
        let action = if has("insurance") || has("no_insurance") {
            if has("insurance") && self.chooser.below(3) == 0 {
                "insurance"
            } else {
                "no_insurance"
            }
        } else if has("split") && self.chooser.below(4) != 0 {
            "split"
        } else if has("double") && self.chooser.below(4) == 0 {
            "double"
        } else {
            let hit = match total {
                0..=11 => true,
                12..=16 => self.chooser.below(2) == 0,
                _ => self.chooser.below(8) == 0,
            };
            if hit && has("hit") {
                "hit"
            } else {
                "stand"
            }
        };
        let offer = available
            .iter()
            .find(|offer| offer["action"] == action)
            .unwrap_or_else(|| unreachable!("{action} is offered: {wire}"));
        let decision = match action {
            "insurance" => Decision::Insure,
            "no_insurance" => Decision::DeclineInsurance,
            "split" => Decision::Split,
            "double" => Decision::Double,
            "hit" => Decision::Hit,
            _ => Decision::Stand,
        };
        (
            action.to_owned(),
            offer["target"].as_str().map(str::to_owned),
            decision,
        )
    }

    /// While the hand waits for a decision the hole card is face down everywhere and no
    /// card was turned.
    fn assert_hole_down(wire: &Value) {
        let dealer = &wire["state"]["cards"]["dealer"];
        assert_eq!(dealer.as_array().map(Vec::len), Some(2), "{wire}");
        assert!(dealer[1].is_null(), "the hole card before turned: {wire}");
        assert!(events(wire, "turned").is_empty(), "{wire}");
        for dealt in events(wire, "dealt") {
            if dealt["spot"] == "dealer" && dealt["index"] == 1 {
                assert!(dealt["card"].is_null(), "{wire}");
            }
        }
    }

    /// Plays hand `n` to its credit, checking every reply against the twin.
    fn hand(&mut self, n: usize) {
        let offer = self.draw.pending_offer();
        if n > 0 && n.is_multiple_of(25) {
            // A daily close between hands: the carry's life runs on the ledger's clock, and
            // the next request shows what the close did to it (ADR 0002).
            self.day += 1;
            noon_of(&self.clock, self.day);
            let read = self.betting(Command::SelectChip { value: 100 }, offer);
            assert!(read["ok"].is_object(), "{read}");
        }
        let (mut wire, main) = self.deal(n, offer);
        let expected = self.twin_deal(&wire, main);
        assert_eq!(card_events(&wire), expected, "hand {n}'s deal: {wire}");
        while wire["state"]["phase"] == "deciding" {
            self.seen.deciding_replies += 1;
            Self::assert_hole_down(&wire);
            let (action, target, decision) = self.choose(&wire);
            match decision {
                Decision::Insure => self.seen.insured += 1,
                Decision::Split => self.seen.splits += 1,
                Decision::Double => self.seen.doubles += 1,
                _ => {}
            }
            self.requests += 1;
            let revision = wire["state"]["offers_revision"]
                .as_u64()
                .and_then(|revision| u32::try_from(revision).ok())
                .unwrap_or_default();
            let (decided, _) = self.execute(Command::Decide(DecideArgs {
                action,
                target,
                intent: wire["state"]["intent"].as_u64().unwrap_or_default(),
                revision,
                request: must(RequestId::parse(&format!("p{}", self.requests))),
            }));
            assert!(decided["ok"].is_object(), "hand {n}: {decided}");
            let expected = self.twin_decide(decision);
            assert_eq!(card_events(&decided), expected, "hand {n}: {decided}");
            wire = decided;
        }
        self.settled(n, &wire, offer);
    }

    /// The settling reply: the outcome names the published offer and each winning hand's
    /// jar is its real settlement's category; then `offer` is null and the carry the ledger's.
    fn settled(&mut self, n: usize, wire: &Value, offer: [u8; 6]) {
        assert_eq!(wire["state"]["phase"], "open", "hand {n}: {wire}");
        let outcome = &events(wire, "outcome_determined")[0]["outcome"];
        assert_eq!(outcome["offer"], json!(offer), "{wire}");
        let results = self
            .table
            .projected_settlements()
            .unwrap_or_else(|| unreachable!("the twin's hand is complete"));
        for shown in outcome["hands"].as_array().into_iter().flatten() {
            let index = shown["id"]
                .as_str()
                .and_then(|id| id.strip_prefix("hand-1/"))
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| i.checked_sub(1))
                .unwrap_or_else(|| unreachable!("a hand id: {shown}"));
            let result = results
                .iter()
                .find(|result| result.hand == Some(index))
                .unwrap_or_else(|| unreachable!("the twin settles hand {index}"));
            assert_eq!(shown["base_gross"], result.gross, "{wire}");
            if let Some(category) = winning_category(std::slice::from_ref(result), &self.table) {
                assert_eq!(shown["jar"], category, "hand {n}: {wire}");
                self.seen.winning_jars += 1;
            }
        }
        let credited = wire["events"]
            .as_array()
            .into_iter()
            .flatten()
            .position(|event| event["kind"] == "credited")
            .unwrap_or_else(|| unreachable!("credited: {wire}"));
        for event in &wire["events"].as_array().cloned().unwrap_or_default()[credited..] {
            assert!(offers_null(event), "an offer after credited: {event}");
        }
        assert!(game(wire)["offer"].is_null(), "{wire}");
        assert!(game(wire)["consumed"].is_null(), "{wire}");
        assert_eq!(game(wire)["carry"], ledger_carry(&self.wallet), "{wire}");
        must(self.table.settle());
        self.seen.hands += 1;
    }
}

#[test]
fn five_hundred_hands_publish_nothing_hidden_and_every_card_in_shoe_order() {
    let mut probe = Probe::new();
    for n in 0..HANDS {
        probe.hand(n);
    }
    let seen = &probe.seen;
    assert_eq!(seen.hands, HANDS);
    assert!(seen.splits >= 10, "{seen:?}");
    assert!(seen.insured >= 5, "{seen:?}");
    assert!(seen.doubles >= 20, "{seen:?}");
    assert!(seen.covered_hands >= 100, "{seen:?}");
    assert!(
        seen.economy_refusals >= 50 && seen.stale_quotes >= 90,
        "{seen:?}"
    );
    if let Ok(dir) = std::env::var("EDGE_EVIDENCE_DIR") {
        let path = std::path::Path::new(&dir).join("probe.txt");
        must(std::fs::write(path, format!("{HANDS} hands: {seen:?}\n")));
    }
}
