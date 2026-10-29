//! DT-02's hidden-state, shoe and settlement probes drive commands and public journals.
//! The oracle is the existing Rust Table and its continuation, never copied draw rules.
use craps_terminal::baccarat::rules::Card;
use craps_terminal::{
    dragon_tiger::rules::{settle_book, Bet, Round, Table},
    economy::{
        clock::{ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
        quote::{
            shoe::ShoeState,
            types::{QuoteRequest, TableState},
        },
        units::Cents,
    },
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    cards::{CardFamily, PublicCard, ShoeView},
    game::GameRegistry,
    games::dragon_tiger::roster::target_id,
    protocol::{PublicEvent, Snapshot},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "dragon-tiger";
const SEED: [u8; 32] = [0x5e; 32];
const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;
const NOW: i64 = 1_792_000_000;

struct Probe {
    server: TableServer,
    ledger: JournalHandle,
    folded: Snapshot,
}

impl Probe {
    fn new(seed: [u8; 32]) -> Self {
        let clock = ScriptedClock::at(UnixTime(NOW));
        // Generous explicit qualification capital keeps the acceptance probe focused
        // on shoe/settlement truth; admission refusal has its own targeted journeys.
        let ledger = LocalLedger::development(clock.clone(), seed)
            .and_then(|ledger| ledger.with_house_donation(Cents(1_000_000_000)))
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
            folded: Snapshot::fold(&[]),
        }
    }

    fn run(&mut self, command: Command) -> Value {
        let reply = self.server.execute("probe", command).to_json();
        let events: Vec<PublicEvent> = serde_json::from_value(reply["events"].clone())
            .unwrap_or_else(|e| unreachable!("events: {e}: {reply}"));
        for event in events {
            self.folded.apply(&event);
        }
        assert_eq!(
            &self.folded,
            self.server.snapshot(),
            "fold equals served after every reply"
        );
        reply
    }

    fn open(&mut self) -> Value {
        let opened = self.run(Command::OpenTable { game: GAME.into() });
        self.run(Command::SelectChip { value: 100 });
        opened
    }

    fn place(&mut self, bet: Bet, chips: u32) -> Value {
        let reply = self.run(Command::Place {
            target: target_id(bet).into(),
            chips,
        });
        assert!(reply["ok"].is_object(), "{reply}");
        reply
    }

    fn commit(&mut self) -> Value {
        let reply = self.run(Command::Commit { quote_id: None });
        assert!(
            reply["events"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|e| e["kind"] == "accepted"),
            "{reply}"
        );
        assert!(
            reply["events"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|e| e["kind"] == "settled"),
            "no internal settle failure: {reply}"
        );
        reply
    }
}

fn public(card: Card) -> PublicCard {
    FAMILY
        .card(card.rank, card.suit)
        .unwrap_or_else(|| unreachable!("valid rule card"))
}

fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["kind"] == kind)
        .unwrap_or_else(|| unreachable!("missing {kind}: {reply}"))
}

fn assert_view(value: &Value, twin: &Table) {
    let prepared = twin
        .prepare_continuation()
        .unwrap_or_else(|e| unreachable!("twin: {e}"));
    let cursor = prepared.before();
    let exhausted = cursor.cards_dealt() == 416;
    let view: ShoeView = serde_json::from_value(value.clone())
        .unwrap_or_else(|e| unreachable!("view: {e}: {value}"));
    assert_eq!(view.decks, 8);
    assert_eq!(view.burned, 0);
    assert_eq!(view.burn_card, None);
    assert_eq!(
        u64::from(view.shoe),
        cursor.generation() + u64::from(exhausted)
    );
    let dealt = if exhausted { 0 } else { cursor.cards_dealt() };
    assert_eq!(usize::try_from(view.dealt).ok(), Some(dealt));
    assert_eq!(usize::try_from(view.remaining).ok(), Some(416 - dealt));
    assert_eq!(view.cut_reached, exhausted);
    assert_eq!(FAMILY.shoe_state(&view.unseen), Some(twin.next_coup_shoe()));
    assert_eq!(FAMILY.shoe_state(&view.unseen), Some(prepared.quote_shoe()));
}

/// Each independently rendered event/outcome/history/card object may show only already
/// committed cards. Private descriptors must never appear, even with numeric rule cards.
fn assert_public(value: &Value, committed: &BTreeMap<String, usize>) {
    fn visit(value: &Value, cards: &mut BTreeMap<String, usize>) {
        match value {
            Value::Object(map) => {
                for key in [
                    "origin_seed",
                    "generation",
                    "dragon_continuation",
                    "quote_shoe",
                    "before",
                    "after",
                ] {
                    assert!(
                        !map.contains_key(key),
                        "private continuation field {key}: {value}"
                    );
                }
                if map.contains_key("rank") && map.contains_key("suit") {
                    let card: PublicCard = serde_json::from_value(value.clone())
                        .unwrap_or_else(|e| unreachable!("non-public card: {e}: {value}"));
                    *cards.entry(format!("{card:?}")).or_default() += 1;
                } else {
                    map.values().for_each(|v| visit(v, cards));
                }
            }
            Value::Array(items) => items.iter().for_each(|v| visit(v, cards)),
            _ => {}
        }
    }
    let mut shown = BTreeMap::new();
    visit(value, &mut shown);
    for (card, count) in shown {
        assert!(
            committed.get(&card).copied().unwrap_or(0) >= count,
            "uncommitted card {card}: {value}"
        );
    }
}

fn assert_reply_public(reply: &Value, committed: &BTreeMap<String, usize>) {
    for part in reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .chain([
            &reply["ok"],
            &reply["state"]["cards"],
            &reply["state"]["game"],
        ])
        .chain(reply["state"]["history"].as_array().into_iter().flatten())
    {
        assert_public(part, committed);
    }
}

fn assert_settlement(reply: &Value, round: Round, book: &BTreeMap<Bet, i64>) {
    let expected =
        settle_book(book, round).unwrap_or_else(|e| unreachable!("rule settlement: {e}"));
    let outcome_event = event(reply, "outcome_determined");
    let outcome = &outcome_event["outcome"];
    assert_eq!(outcome["dragon"], json!(public(round.dragon)));
    assert_eq!(outcome["tiger"], json!(public(round.tiger)));
    let rows = outcome["settlement"]
        .as_array()
        .unwrap_or_else(|| unreachable!("{outcome}"));
    assert_eq!(rows.len(), expected.len());
    for expected in &expected {
        let target = target_id(expected.bet);
        let row = rows
            .iter()
            .find(|row| row["target"] == target)
            .unwrap_or_else(|| unreachable!("missing {target}: {outcome}"));
        assert_eq!(row["stake"], expected.stake);
        assert_eq!(row["gross"], expected.gross);
        assert_eq!(
            row["kind"],
            if expected.half_return {
                "half_back"
            } else if expected.gross > 0 {
                "win"
            } else {
                "lost"
            }
        );
        assert_eq!(outcome_event["returns"][target], expected.gross);
    }
    let stake: i64 = expected.iter().map(|row| row.stake).sum();
    let gross: i64 = expected.iter().map(|row| row.gross).sum();
    assert_eq!(
        outcome["total"],
        json!({"stake":stake,"gross":gross,"net":gross-stake})
    );
    assert_eq!(event(reply, "settled")["gross"], gross);
    assert_eq!(event(reply, "settled")["net"], gross - stake);
}

fn assert_committed_deal(reply: &Value, round: Round, committed: &mut BTreeMap<String, usize>) {
    let mut began = false;
    for e in reply["events"].as_array().into_iter().flatten() {
        if e["kind"] == "committed" {
            began = true;
            for card in [round.dragon, round.tiger] {
                *committed.entry(format!("{:?}", public(card))).or_default() += 1;
            }
        }
        assert_public(e, committed);
    }
    assert!(began);
    let dealt: Vec<_> = reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["kind"] == "dealt")
        .collect();
    assert_eq!(dealt.len(), 2);
    for (e, spot, card) in [
        (dealt[0], "dragon", round.dragon),
        (dealt[1], "tiger", round.tiger),
    ] {
        assert_eq!(e["spot"], spot);
        assert_eq!(e["index"], 0);
        assert_eq!(e["card"], Value::Null);
        let turned = reply["events"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|event| event["kind"] == "turned" && event["spot"] == spot)
            .unwrap_or_else(|| unreachable!("missing turn: {reply}"));
        assert_eq!(turned["index"], 0);
        assert_eq!(turned["card"], json!(public(card)));
    }
    assert!(dealt[0]["reveal_at"].as_u64() <= dealt[1]["reveal_at"].as_u64());
}

fn assert_economic_journal(
    probe: &Probe,
    quoted: &[ShoeState],
    gross_by_book: &BTreeMap<String, i64>,
) {
    let journal = probe.ledger.envelopes();
    let mut accepted_count = 0;
    let mut settled_count = 0;
    for envelope in journal {
        match envelope.event {
            EconomicEvent::Accepted(accepted) => {
                let request = QuoteRequest::from_terms(&accepted.quote.terms)
                    .unwrap_or_else(|e| unreachable!("{e}"));
                let TableState::Shoe { shoe } = request.table else {
                    unreachable!("Dragon shoe quote")
                };
                assert_eq!(shoe, quoted[accepted_count]);
                accepted_count += 1;
            }
            EconomicEvent::Settled(settled) => {
                assert_eq!(
                    Some(&settled.gross.0),
                    gross_by_book.get(&settled.book.0.to_string())
                );
                settled_count += 1;
            }
            _ => {}
        }
    }
    assert_eq!(accepted_count, 500);
    assert_eq!(settled_count, 500);
}

fn assert_transcript_public(probe: &Probe, origin: u64) {
    // A transcript is public transport output, inspected at each record's own commit
    // boundary so a future face cannot hide among previously authorized cards.
    let mut known = BTreeMap::new();
    let mut replay_twin = Table::new(origin);
    for record in probe.server.transcript() {
        for e in &record.events {
            let value = json!(e);
            if value["kind"] == "committed" {
                let prepared = replay_twin
                    .prepare_continuation()
                    .unwrap_or_else(|e| unreachable!("{e}"));
                for card in [prepared.round().dragon, prepared.round().tiger] {
                    *known.entry(format!("{:?}", public(card))).or_default() += 1;
                }
                replay_twin
                    .install_continuation(&prepared)
                    .unwrap_or_else(|e| unreachable!("{e}"));
            }
            assert_public(&value, &known);
        }
        assert_public(&json!(record.outcome), &known);
        assert_public(&json!(record.command), &known);
    }
}

#[test]
fn five_hundred_hands_preserve_hidden_shoe_order_quotes_and_reopen() {
    let mut probe = Probe::new(SEED);
    let origin = table_seed(&SEED, DEVELOPMENT, GAME, 0);
    let mut twin = Table::new(origin);
    let opened = probe.open();
    assert_view(&opened["state"]["shoe"], &twin);
    let mut committed = BTreeMap::new();
    assert_reply_public(&opened, &committed);
    let mut quoted = Vec::new();
    let mut gross_by_book = BTreeMap::new();

    for n in 0..500 {
        if n == 103 || n == 250 {
            // Rebuild from the origin and recovered chain, never a new table-chance seed.
            let after = twin
                .prepare_continuation()
                .unwrap_or_else(|e| unreachable!("{e}"))
                .before()
                .clone();
            twin = Table::new(origin);
            twin.restore_continuation(&after)
                .unwrap_or_else(|e| unreachable!("{e}"));
            let reopened = probe.open();
            assert_view(&reopened["state"]["shoe"], &twin);
            assert_reply_public(&reopened, &committed);
        }
        // A balanced main book cannot become player-favorable on a thin shoe;
        // arbitrary one-sided/tie books may correctly fail admission there.
        // The independent 1,000-seed campaign below covers all four target returns.
        for bet in [Bet::Dragon, Bet::Tiger] {
            let placed = probe.place(bet, 1);
            assert_reply_public(&placed, &committed);
        }
        let quote = probe.run(Command::Quote);
        assert!(quote["ok"].is_object(), "hand {n}: {quote}");
        assert_reply_public(&quote, &committed);
        assert_view(&quote["state"]["shoe"], &twin);
        let prepared = twin
            .prepare_continuation()
            .unwrap_or_else(|e| unreachable!("{e}"));
        quoted.push(prepared.quote_shoe());
        let round = prepared.round();
        let reply = probe.commit();
        assert_committed_deal(&reply, round, &mut committed);
        let book = BTreeMap::from([(Bet::Dragon, 100), (Bet::Tiger, 100)]);
        assert_settlement(&reply, round, &book);
        let accepted = event(&reply, "accepted");
        assert_eq!(accepted["quote_id"], quote["ok"]["quote"]["quote_id"]);
        gross_by_book.insert(
            accepted["book_id"].as_str().unwrap_or_default().to_owned(),
            event(&reply, "settled")["gross"]
                .as_i64()
                .unwrap_or_default(),
        );
        twin.install_continuation(&prepared)
            .unwrap_or_else(|e| unreachable!("{e}"));
        assert_view(&event(&reply, "shoe")["view"], &twin);
        assert_view(&reply["state"]["shoe"], &twin);
        if n == 207 {
            assert_eq!(event(&reply, "shoe")["view"]["shoe"], 2);
            assert_eq!(event(&reply, "shoe")["view"]["remaining"], 416);
        }
        if n == 208 {
            assert_eq!(event(&reply, "outcome_determined")["outcome"]["shoe"], 2);
            assert_eq!(event(&reply, "outcome_determined")["outcome"]["hand"], 1);
        }
        assert_reply_public(&reply, &committed);
        let account = probe.run(Command::Account);
        assert_eq!(
            event(&reply, "credited")["balance"],
            account["ok"]["account"]["available"]
        );
    }

    assert_economic_journal(&probe, &quoted, &gross_by_book);
    assert_transcript_public(&probe, origin);
}

fn seed_for(n: u64) -> [u8; 32] {
    let mut seed = [0x71; 32];
    seed[..8].copy_from_slice(&n.to_le_bytes());
    seed
}

#[test]
fn one_thousand_seeded_hands_pay_every_target_as_the_rust_rules_and_economy() {
    let book: BTreeMap<_, _> = Bet::ALL.into_iter().map(|bet| (bet, 100)).collect();
    let mut suited = 0;
    for n in 0..1_000 {
        let seed = seed_for(n);
        let twin = Table::new(table_seed(&seed, DEVELOPMENT, GAME, 0));
        let round = twin
            .prepare_continuation()
            .unwrap_or_else(|e| unreachable!("{e}"))
            .round();
        let mut probe = Probe::new(seed);
        probe.open();
        for bet in Bet::ALL {
            probe.place(bet, 1);
        }
        let reply = probe.commit();
        assert_settlement(&reply, round, &book);
        let gross = event(&reply, "settled")["gross"]
            .as_i64()
            .unwrap_or_default();
        let settled: Vec<_> = probe
            .ledger
            .envelopes()
            .into_iter()
            .filter_map(|envelope| {
                if let EconomicEvent::Settled(settled) = envelope.event {
                    Some(settled.gross.0)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            settled,
            [gross],
            "seed {n}: economy gross equals every target's summed return"
        );
        if round.dragon == round.tiger {
            suited += 1;
            assert_eq!(
                event(&reply, "outcome_determined")["outcome"]["winner"],
                "suited_tie"
            );
        }
    }
    assert!(
        suited > 0,
        "seed search must exercise a forced suited tie through the server"
    );
}

#[test]
fn worked_tie_fixtures_have_half_back_and_overlapping_tie_returns() {
    let book = BTreeMap::from([(Bet::Dragon, 500), (Bet::Tie, 100), (Bet::SuitedTie, 100)]);
    for (tiger, gross, net) in [
        (Card { rank: 9, suit: 0 }, 6_550, 5_850),
        (Card { rank: 9, suit: 1 }, 1_450, 750),
    ] {
        let round = Round {
            dragon: Card { rank: 9, suit: 0 },
            tiger,
        };
        let outcome = edge_table_server::games::dragon_tiger::outcome::public(1, 1, round, &book)
            .unwrap_or_else(|e| unreachable!("fixture: {e:?}"));
        assert_eq!(
            outcome["total"],
            json!({"stake":700,"gross":gross,"net":net})
        );
        let rows = outcome["settlement"]
            .as_array()
            .unwrap_or_else(|| unreachable!("{outcome}"));
        assert_eq!(rows[0]["target"], "dragon");
        assert_eq!(rows[0]["gross"], 250);
        assert_eq!(rows[0]["kind"], "half_back");
        assert_eq!(rows[1]["target"], "tie");
        assert_eq!(rows[1]["gross"], 1_200);
        assert_eq!(rows[1]["kind"], "win");
    }
}

// Red on the `Exact::decimal` overflow (hooks.rs, shared), held by S27 item 5: see seam/issues/27-s21-follow-ups-prices-and-fees.md; not this slot's.
#[test]
fn ten_thousand_server_hands_have_no_internal_settlement_failure() {
    // Batches bound transcript and ledger memory, and avoid quadratic journal scans.
    // Each batch still plays 200 consecutive hands on one identity's continuing shoe.
    let book = BTreeMap::from([(Bet::Dragon, 100), (Bet::Tiger, 100)]);
    let mut total = 0;
    for batch in 0..50 {
        let seed = seed_for(10_000 + batch);
        let mut probe = Probe::new(seed);
        let mut twin = Table::new(table_seed(&seed, DEVELOPMENT, GAME, 0));
        probe.open();
        for hand in 0..200 {
            if hand == 0 {
                probe.place(Bet::Dragon, 1);
                probe.place(Bet::Tiger, 1);
            } else {
                let repeated = probe.run(Command::Rebet);
                assert!(repeated["ok"].is_object(), "{repeated}");
            }
            let prepared = twin
                .prepare_continuation()
                .unwrap_or_else(|e| unreachable!("{e}"));
            let reply = probe.commit();
            assert_settlement(&reply, prepared.round(), &book);
            twin.install_continuation(&prepared)
                .unwrap_or_else(|e| unreachable!("{e}"));
            total += 1;
        }
        let settled = probe
            .ledger
            .envelopes()
            .into_iter()
            .filter(|envelope| matches!(envelope.event, EconomicEvent::Settled(_)))
            .count();
        assert_eq!(
            settled, 200,
            "batch {batch}: every accepted hand settled exactly once"
        );
    }
    assert_eq!(total, 10_000);
}
