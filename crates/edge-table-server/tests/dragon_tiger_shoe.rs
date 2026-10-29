//! DT-02 settlement, shoe and public hidden-state checks at the server command seam.
//! Expected hands, compositions and returns come from the existing Rust rules.
use craps_terminal::baccarat::rules::Card;
use craps_terminal::{
    dragon_tiger::{
        economy,
        rules::{continuation::PreparedContinuation, settle_book, Bet, Round, Table},
    },
    economy::{
        clock::{ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
        quote::{types::QuoteRequest, QuoteService},
    },
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    cards::{CardFamily, PublicCard, ShoeView},
    game::GameRegistry,
    games::dragon_tiger::outcome,
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const GAME: &str = "dragon-tiger";
const NOW: i64 = 1_792_000_000;
const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

trait Must<T> {
    fn must(self, what: &str) -> T;
}
impl<T, E: std::fmt::Debug> Must<T> for Result<T, E> {
    fn must(self, what: &str) -> T {
        self.unwrap_or_else(|error| unreachable!("{what}: {error:?}"))
    }
}

struct Harness {
    server: TableServer,
    journal: JournalHandle,
    quotes: QuoteService,
}

fn harness(seed: [u8; 32]) -> Harness {
    let clock = ScriptedClock::at(UnixTime(NOW));
    let ledger = LocalLedger::development(clock.clone(), seed).must("development ledger");
    let journal = ledger.journal_handle();
    let quotes = ledger.quote_service();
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
    Harness {
        server,
        journal,
        quotes,
    }
}

fn command(h: &mut Harness, command: Command) -> Value {
    let reply = h.server.execute("shoe-test", command).to_json();
    assert!(reply.get("refused").is_none(), "{reply}");
    reply
}

fn open(h: &mut Harness) -> Value {
    command(h, Command::OpenTable { game: GAME.into() })
}

fn place(h: &mut Harness, bet: Bet) {
    let target = serde_json::to_value(bet).must("bet ID");
    command(
        h,
        Command::Place {
            target: target.as_str().unwrap_or_default().into(),
            chips: 1,
        },
    );
}

fn event<'a>(reply: &'a Value, kind: &str) -> &'a Value {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == kind)
        .unwrap_or_else(|| unreachable!("missing {kind}: {reply}"))
}

fn card(value: &Value) -> Card {
    let card: PublicCard = serde_json::from_value(value.clone()).must("public card");
    Card {
        rank: card.rank.number(),
        suit: FAMILY.suit_index(card.suit),
    }
}

fn check_settlement(reply: &Value, book: &BTreeMap<Bet, i64>) -> i64 {
    let determined = event(reply, "outcome_determined");
    let outcome = &determined["outcome"];
    let round = Round {
        dragon: card(&outcome["dragon"]),
        tiger: card(&outcome["tiger"]),
    };
    let rows = settle_book(book, round).must("Rust settlement");
    let gross: i64 = rows.iter().map(|row| row.gross).sum();
    let stake: i64 = book.values().sum();
    assert_eq!(
        outcome["total"],
        json!({"stake": stake, "gross": gross, "net": gross - stake})
    );
    for row in rows {
        let target = serde_json::to_value(row.bet).must("bet ID");
        let target = target.as_str().unwrap_or_default();
        assert_eq!(determined["returns"][target], row.gross);
        let served = outcome["settlement"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|served| served["target"] == target)
            .unwrap_or_else(|| unreachable!("missing settlement row: {outcome}"));
        assert_eq!(served["stake"], row.stake);
        assert_eq!(served["gross"], row.gross);
        assert_eq!(
            served["kind"],
            if row.half_return {
                "half_back"
            } else if row.gross > 0 {
                "win"
            } else {
                "lost"
            }
        );
    }
    assert_eq!(event(reply, "settled")["gross"], gross);
    gross
}

fn settled_gross(h: &Harness) -> Vec<i64> {
    h.journal
        .envelopes()
        .iter()
        .filter_map(|envelope| match &envelope.event {
            EconomicEvent::Settled(settled) => Some(settled.gross.0),
            _ => None,
        })
        .collect()
}

#[test]
fn one_thousand_seeded_full_books_match_rules_and_economic_settlement() {
    let book: BTreeMap<_, _> = Bet::ALL.into_iter().map(|bet| (bet, 50)).collect();
    for index in 0_u64..1_000 {
        let mut seed = [0x35; 32];
        seed[..8].copy_from_slice(&index.to_le_bytes());
        let mut h = harness(seed);
        open(&mut h);
        command(&mut h, Command::SelectChip { value: 50 });
        for bet in Bet::ALL {
            place(&mut h, bet);
        }
        let reply = command(&mut h, Command::Commit { quote_id: None });
        let gross = check_settlement(&reply, &book);
        assert_eq!(settled_gross(&h), [gross], "seed {index}");
    }
}

#[test]
fn worked_rank_and_suited_ties_keep_the_rules_half_return_and_overlap() {
    let book = BTreeMap::from([(Bet::Dragon, 500), (Bet::Tie, 100), (Bet::SuitedTie, 100)]);
    for (suit, gross, net) in [(0, 6_550, 5_850), (1, 1_450, 750)] {
        let round = Round {
            dragon: Card { rank: 9, suit: 0 },
            tiger: Card { rank: 9, suit },
        };
        let public = outcome::public(1, 1, round, &book).must("fixture outcome");
        assert_eq!(
            public["total"],
            json!({"stake": 700, "gross": gross, "net": net})
        );
        assert_eq!(public["settlement"][0]["kind"], "half_back");
        assert_eq!(public["settlement"][1]["kind"], "win");
        assert_eq!(
            public["settlement"][2]["kind"],
            if suit == 0 { "win" } else { "lost" }
        );
    }
}

#[test]
fn a_searched_seed_forces_a_suited_tie_through_the_economy() {
    let seed = (0_u64..10_000)
        .find_map(|index| {
            let mut seed = [0x77; 32];
            seed[..8].copy_from_slice(&index.to_le_bytes());
            let round = Table::new(table_seed(&seed, DEVELOPMENT, GAME, 0))
                .prepare_continuation()
                .must("searched stage")
                .round();
            (round.dragon == round.tiger).then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("no suited tie in searched seeds"));
    let mut h = harness(seed);
    open(&mut h);
    command(&mut h, Command::SelectChip { value: 100 });
    command(
        &mut h,
        Command::Place {
            target: "dragon".into(),
            chips: 5,
        },
    );
    place(&mut h, Bet::Tie);
    place(&mut h, Bet::SuitedTie);
    let reply = command(&mut h, Command::Commit { quote_id: None });
    let gross = check_settlement(
        &reply,
        &BTreeMap::from([(Bet::Dragon, 500), (Bet::Tie, 100), (Bet::SuitedTie, 100)]),
    );
    assert_eq!(
        event(&reply, "outcome_determined")["outcome"]["winner"],
        "suited_tie"
    );
    assert_eq!(gross, 6_550);
    assert_eq!(settled_gross(&h), [gross]);
}

// Red on the `Exact::decimal` overflow (hooks.rs, shared), held by S27 item 5: see seam/issues/27-s21-follow-ups-prices-and-fees.md; not this slot's.
#[test]
fn ten_thousand_hands_settle_without_an_internal_failure() {
    let book = BTreeMap::from([(Bet::Dragon, 50), (Bet::Tiger, 50)]);
    let mut hands = 0;
    // Independent bounded journals exercise 10,000 actual economic settlements while
    // each batch also crosses the 208-hand shoe boundary. The 500-hand probe below
    // separately verifies one continuous chain through multiple shoes and reopens.
    for batch in 0_u64..40 {
        let mut seed = [0x43; 32];
        seed[..8].copy_from_slice(&batch.to_le_bytes());
        let mut h = harness(seed);
        open(&mut h);
        command(&mut h, Command::SelectChip { value: 50 });
        let mut gross = Vec::with_capacity(250);
        for index in 0..250 {
            place(&mut h, Bet::Dragon);
            place(&mut h, Bet::Tiger);
            let reply = command(&mut h, Command::Commit { quote_id: None });
            gross.push(check_settlement(&reply, &book));
            if index == 207 {
                let closing: ShoeView =
                    serde_json::from_value(event(&reply, "shoe")["view"].clone())
                        .must("closing batch shoe");
                assert_eq!((closing.shoe, closing.remaining), (2, 416));
            }
            hands += 1;
        }
        assert_eq!(settled_gross(&h), gross, "batch {batch}");
    }
    assert_eq!(hands, 10_000);
}

/// Public JSON may repeat already revealed cards, but never a private continuation or a
/// not-yet-revealed card. Inspect each command's reply, snapshot and transcript record.
fn public_only(value: &Value, revealed: &BTreeSet<String>) {
    match value {
        Value::Object(object) => {
            for key in [
                "origin_seed",
                "dragon_continuation",
                "continuation",
                "quote_shoe",
                "seed",
                "shoe_order",
            ] {
                assert!(!object.contains_key(key), "private {key}: {value}");
            }
            if object.contains_key("rank") && object.contains_key("suit") {
                assert!(
                    revealed.contains(&value.to_string()),
                    "unrevealed card: {value}"
                );
            }
            for value in object.values() {
                public_only(value, revealed);
            }
        }
        Value::Array(array) => {
            for value in array {
                public_only(value, revealed);
            }
        }
        _ => {}
    }
}

fn inspect_public(h: &Harness, reply: &Value, revealed: &BTreeSet<String>) {
    public_only(reply, revealed);
    public_only(
        &serde_json::to_value(h.server.snapshot()).must("snapshot"),
        revealed,
    );
    public_only(
        &serde_json::to_value(h.server.transcript().last()).must("transcript record"),
        revealed,
    );
}

fn inspect_commit(
    h: &Harness,
    reply: &Value,
    prepared: &PreparedContinuation,
    revealed: &mut BTreeSet<String>,
) {
    let mut committed = false;
    for event in reply["events"].as_array().into_iter().flatten() {
        if event["kind"] == "committed" {
            committed = true;
        }
        if event["kind"] == "dealt" {
            assert!(event["card"].is_null(), "face-down dealt has no card");
        }
        if event["kind"] == "turned" {
            assert!(committed, "a card was turned before committed");
            let expected = if event["spot"] == "dragon" {
                prepared.round().dragon
            } else {
                prepared.round().tiger
            };
            assert_eq!(card(&event["card"]), expected);
            revealed.insert(event["card"].to_string());
        }
        public_only(event, revealed);
    }
    inspect_public(h, reply, revealed);
}

fn check_private_tail(prepared: &PreparedContinuation) {
    // The continuation itself is private test input, never a served value. Its tail is
    // the rule implementation's Dragon then Tiger pop order (except at a fresh shuffle).
    let private = serde_json::to_value(prepared.before()).must("private probe input");
    if let Some(cards) = private["shoe"].as_array().filter(|cards| cards.len() >= 2) {
        assert_eq!(
            serde_json::from_value::<Card>(cards[cards.len() - 1].clone()).must("last card"),
            prepared.round().dragon
        );
        assert_eq!(
            serde_json::from_value::<Card>(cards[cards.len() - 2].clone()).must("previous card"),
            prepared.round().tiger
        );
    }
}

fn check_boundary(index: usize, closing: &ShoeView, reply: &Value) {
    if index == 207 {
        assert_eq!(
            (
                closing.shoe,
                closing.remaining,
                closing.dealt,
                closing.cut_reached
            ),
            (2, 416, 0, true)
        );
    }
    if index == 208 {
        assert_eq!(
            (closing.shoe, closing.remaining, closing.dealt),
            (2, 414, 2)
        );
        let outcome = &event(reply, "outcome_determined")["outcome"];
        assert_eq!(
            (outcome["shoe"].as_u64(), outcome["hand"].as_u64()),
            (Some(2), Some(1))
        );
    }
}

fn check_economic_compositions(h: &Harness, seed: &[u8; 32], book: &BTreeMap<Bet, i64>) {
    let accepted: Vec<_> = h
        .journal
        .envelopes()
        .into_iter()
        .filter_map(|envelope| match envelope.event {
            EconomicEvent::Accepted(accepted) => Some(accepted),
            _ => None,
        })
        .collect();
    assert_eq!(accepted.len(), 500);
    let mut reconstructed = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    for accepted in accepted {
        let staged = reconstructed
            .prepare_continuation()
            .must("rebuild accepted quote");
        assert_eq!(
            QuoteRequest::from_terms(&accepted.quote.terms).must("accepted quote composition"),
            economy::request(book, staged.quote_shoe())
        );
        reconstructed
            .install_continuation(&staged)
            .must("rebuild accepted chain");
    }
}

#[test]
fn five_hundred_hands_share_the_staged_quote_shoe_and_rebuild_across_reopens() {
    let seed = [0x28; 32];
    let mut h = harness(seed);
    let mut rebuilt = Table::new(table_seed(&seed, DEVELOPMENT, GAME, 0));
    let mut revealed = BTreeSet::new();
    let opened = open(&mut h);
    inspect_public(&h, &opened, &revealed);
    let book = BTreeMap::from([(Bet::Dragon, 50), (Bet::Tiger, 50)]);
    for index in 0..500 {
        if index == 137 || index == 208 {
            let reopened = open(&mut h);
            inspect_public(&h, &reopened, &revealed);
        }
        command(&mut h, Command::SelectChip { value: 50 });
        let prepared = rebuilt
            .prepare_continuation()
            .must("stage reconstructed chain");
        let view: ShoeView = h
            .server
            .snapshot()
            .shoe
            .clone()
            .unwrap_or_else(|| unreachable!("open table has no shoe"));
        assert_eq!(
            view.unseen,
            FAMILY.unseen(&prepared.quote_shoe()),
            "hand {index}"
        );
        assert_eq!(
            FAMILY.shoe_state(&view.unseen),
            Some(rebuilt.next_coup_shoe())
        );
        for bet in [Bet::Dragon, Bet::Tiger] {
            let target = serde_json::to_value(bet).must("target");
            let placed = command(
                &mut h,
                Command::Place {
                    target: target.as_str().unwrap_or_default().into(),
                    chips: 1,
                },
            );
            inspect_public(&h, &placed, &revealed);
        }
        let request = economy::request(&book, prepared.quote_shoe());
        let expected_quote = h.quotes.quote(&request).must("quote staged shoe");
        let quoted = command(&mut h, Command::Quote);
        inspect_public(&h, &quoted, &revealed);
        assert_eq!(
            quoted["ok"]["quote"]["quote_id"],
            expected_quote.id.to_hex()
        );
        assert_eq!(
            QuoteRequest::from_terms(&expected_quote.terms).must("quote composition"),
            request
        );

        check_private_tail(&prepared);
        let reply = command(&mut h, Command::Commit { quote_id: None });
        inspect_commit(&h, &reply, &prepared, &mut revealed);
        check_settlement(&reply, &book);
        rebuilt
            .install_continuation(&prepared)
            .must("advance reconstructed chain");
        let closing: ShoeView =
            serde_json::from_value(event(&reply, "shoe")["view"].clone()).must("closing view");
        assert_eq!(closing.unseen, FAMILY.unseen(&rebuilt.next_coup_shoe()));
        check_boundary(index, &closing, &reply);
    }
    check_economic_compositions(&h, &seed, &book);
}
