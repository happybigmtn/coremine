//! LJ-15 on recorded decks (`Table::replay_cards`, server tests only, grill log Q149): the
//! hidden-state probe's counterfactual half (Q146 item 2, F4, G1, G9) and the pre-chance void
//! (Q59). No command installs a deck: a test hands the module its table and offer draw through
//! the table lineage of a registry it builds, so two whole Table Server sessions can differ in
//! one hidden thing only, and what they publish must not tell them apart:
//!
//! - the hole card, swapped for another rank with the same peek result: every reply is
//!   byte-identical until the first `turned`;
//! - the next undealt card at a split: everything up to the next card, the split's `advice` and
//!   every `jar` included, is byte-identical;
//! - the pending offer, each of the six sets, with and without a held charge: every reply,
//!   quote, refusal and the journal up to the economy's acceptance are byte-identical, and the
//!   offer published is the world's own.
//!
//! Over 500 hands of one seated table driven through the module seam, the hole card is swapped
//! for every other rank with the same peek result at every decision, and the published hand
//! state (hands, jars, walks, `advice`, `unavailable`), offers, shoe view and quote request do
//! not change.
use super::{
    book,
    module::{Kept, LeydenTable, Lineage, Retained, GAME, MAIN},
    offers, round,
};
use crate::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    decide::{DecideArgs, Offer, RequestId},
    game::{GameCommand, GameModule, GameRegistry, OpenContext},
    seat::Step,
    server::{Command, Identity, TableServer},
};
use craps_terminal::blackjack::rules::{score, Card, Table};
use craps_terminal::economy::{
    adapter::Wallet,
    clock::{ScriptedClock, UnixTime},
    journal::events::{EconomicEvent, TransferSource},
    units::Cents,
};
use craps_terminal::lightning_blackjack::rules::{Lightning, OFFER_SETS};
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};

/// 10:00 UTC of a day: the development ledger's genesis in these tests.
const GENESIS: i64 = 1_792_108_800 + 10 * 3_600;
const DAY: i64 = 86_400;
/// The journeys' development house donation (LJ-02): stock genesis admits no Main.
const DONATION: i64 = 1_000_000_000;
const LEDGER_SEED: [u8; 32] = [0x5a; 32];

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

/// A fresh eight-deck shoe in a seeded order.
fn deck(seed: u64) -> Vec<Card> {
    let mut cards: Vec<Card> = (0..8)
        .flat_map(|_| (1..=13).flat_map(|rank| (0..4).map(move |suit| Card { rank, suit })))
        .collect();
    cards.shuffle(&mut StdRng::seed_from_u64(seed));
    cards
}

fn ten(card: Card) -> bool {
    card.rank >= 10
}

/// Whether the dealer's up card and `hole` make a natural: the peek's result.
fn natural(up: Card, hole: Card) -> bool {
    score(&[up, hole]).0 == 21
}

/// Moves the first card past the opening for which `wanted` holds to `index`.
fn bring(cards: &mut [Card], index: usize, wanted: impl Fn(Card) -> bool) {
    if let Some(found) = (8..cards.len()).find(|at| wanted(cards[*at])) {
        cards.swap(index, found);
    }
}

/// The shoe with the card at `index` swapped for one far down the shoe, never dealt in a
/// hand, of another rank for which `keeps` holds; `None` when there is none.
fn swapped(cards: &[Card], index: usize, keeps: impl Fn(Card) -> bool) -> Option<Vec<Card>> {
    let far = (100..cards.len())
        .rev()
        .find(|at| cards[*at].rank != cards[index].rank && keeps(cards[*at]))?;
    let mut changed = cards.to_vec();
    changed.swap(index, far);
    Some(changed)
}

/// A table holding `cards` as its shoe, configured as the module configures it.
fn recorded(cards: &[Card]) -> Table {
    let (mut table, _) = book::configured(0);
    must(table.replay_cards(cards.to_vec()));
    table
}

/// An offer draw whose first draws are `draws`: a seed searched from table chance's form.
fn drawing(draws: &[[u8; 6]]) -> Lightning {
    (0..u64::MAX)
        .find_map(|seed| {
            let mut lightning = Lightning::new(seed);
            draws
                .iter()
                .all(|wanted| {
                    let drawn = lightning.pending_offer();
                    lightning.publish_offer();
                    drawn == *wanted
                })
                .then(|| Lightning::new(seed))
        })
        .unwrap_or_else(|| unreachable!("an offer draw for {draws:?}"))
}

/// One Table Server session on its own development ledger (the same ledger seed every time),
/// whose Leyden table is dealt `table` with `lightning`'s offers.
struct World {
    server: TableServer,
    journal: JournalHandle,
    wallet: Wallet,
    /// The table and offer draw the next opening of this table takes.
    lineage: Lineage,
}

impl World {
    fn new(table: Table, lightning: Lightning) -> Self {
        let clock = ScriptedClock::at(UnixTime(GENESIS));
        let ledger = must(
            LocalLedger::development(clock.clone(), LEDGER_SEED)
                .and_then(|ledger| ledger.with_house_donation(Cents(DONATION))),
        );
        let journal = ledger.journal_handle();
        let wallet = ledger
            .seat(DEVELOPMENT)
            .unwrap_or_else(|| unreachable!("the development seat"))
            .wallet()
            .clone();
        let lineage: Lineage = Rc::new(RefCell::new(Retained {
            kept: Some(Kept {
                table,
                lightning,
                owing: None,
                keeper: super::carry::Keeper::default(),
                unpublished: false,
            }),
            ..Retained::default()
        }));
        let handed = Rc::clone(&lineage);
        let mut games = GameRegistry::standard();
        let listing = games
            .listing(GAME)
            .cloned()
            .unwrap_or_else(|| unreachable!("the table is listed"));
        games.register(listing, move || {
            Box::new(LeydenTable::on_lineage(Rc::clone(&handed)))
        });
        let server = TableServer::new(
            Box::new(ledger),
            games,
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock.clone()),
        )
        .with_presentation_clock(Box::new(|| 1_800_000_000_000));
        let midnight = GENESIS - GENESIS.rem_euclid(DAY);
        clock.set(UnixTime(midnight + DAY + 12 * 3_600));
        let mut world = Self {
            server,
            journal,
            wallet,
            lineage,
        };
        for command in [Command::Account, Command::OpenTable { game: GAME.into() }] {
            let reply = world.run(command);
            assert!(reply["ok"].is_object(), "{reply}");
        }
        world
    }

    fn run(&mut self, command: Command) -> Value {
        self.server.execute("world", command).to_json()
    }

    /// Leaves the table and opens it again on a recorded shoe of `cards`, the offer draw kept:
    /// the replies of both openings.
    fn reopen(&mut self, cards: &[Card]) -> Vec<Value> {
        let away = self.run(Command::OpenTable {
            game: "american-roulette".into(),
        });
        if let Some(kept) = self.lineage.borrow_mut().kept.as_mut() {
            kept.table = recorded(cards);
        }
        let back = self.run(Command::OpenTable { game: GAME.into() });
        assert!(
            away["ok"].is_object() && back["ok"].is_object(),
            "{away} {back}"
        );
        vec![away, back]
    }

    /// Plays `script` and returns each reply in its wire form.
    fn play(&mut self, script: &[Command]) -> Vec<Value> {
        script
            .iter()
            .map(|command| self.run(command.clone()))
            .collect()
    }
}

/// A seeded player: a book of `chips` 1.00 chips, a quote, a stale DEAL and a DEAL on the
/// quote, then a decision on every offer until the hand is over (only standing, and declining
/// insurance, when `stand`). Returns the script and the replies of the world it was written in.
fn script(
    world: &mut World,
    chips: u32,
    chooser: &mut u64,
    stand: bool,
) -> (Vec<Command>, Vec<Value>) {
    let mut commands = vec![
        Command::SelectChip { value: 100 },
        Command::Place {
            target: MAIN.into(),
            chips,
        },
        Command::Quote,
    ];
    let mut replies = world.play(&commands);
    let quote = replies[2]["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("a quote: {}", replies[2]))
        .to_owned();
    for command in [
        Command::Commit {
            quote_id: Some("0".repeat(64)),
        },
        Command::Commit {
            quote_id: Some(quote),
        },
    ] {
        replies.push(world.run(command.clone()));
        commands.push(command);
    }
    assert_eq!(
        replies[3]["refused"]["rule"], "quote_changed",
        "{}",
        replies[3]
    );
    assert!(replies[4]["ok"].is_object(), "the DEAL: {}", replies[4]);
    if replies[replies.len() - 1]["state"]["phase"] == "deciding" {
        // While the hole is down: a quote and a decision the table does not offer, both
        // answered, and the state read.
        let revision = revision(&replies[replies.len() - 1]);
        for command in [
            Command::Quote,
            Command::Decide(DecideArgs {
                action: "cash_out".into(),
                target: None,
                intent: intent(&replies[replies.len() - 1]),
                revision,
                request: must(RequestId::parse("not-offered")),
            }),
            Command::State,
        ] {
            replies.push(world.run(command.clone()));
            commands.push(command);
        }
    }
    let mut request = 0;
    while replies[replies.len() - 1]["state"]["phase"] == "deciding" {
        request += 1;
        let command = decision(&replies[replies.len() - 1], chooser, stand, request);
        replies.push(world.run(command.clone()));
        commands.push(command);
    }
    (commands, replies)
}

/// The round a reply's state is in (`state.intent`), which a decision names (S4).
fn intent(reply: &Value) -> u64 {
    reply["state"]["intent"].as_u64().unwrap_or_default()
}

/// The decision revision a deciding reply names.
fn revision(reply: &Value) -> u32 {
    reply["state"]["offers_revision"]
        .as_u64()
        .and_then(|revision| u32::try_from(revision).ok())
        .unwrap_or_default()
}

/// A seeded choice among the deciding reply's available offers (only standing, and declining
/// insurance, when `stand`), as request `r<request>`.
fn decision(last: &Value, chooser: &mut u64, stand: bool, request: u32) -> Command {
    let available: Vec<&Value> = last["state"]["offers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|offer| offer["unavailable"].is_null())
        .collect();
    *chooser = chooser
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1);
    let pick = usize::try_from(*chooser >> 33).unwrap_or(0);
    let preferred: &[&str] = if stand {
        &["no_insurance", "stand"]
    } else {
        &[
            "split",
            "no_insurance",
            "insurance",
            "double",
            "hit",
            "stand",
        ]
    };
    let offered = |action: &&&str| available.iter().any(|offer| offer["action"] == **action);
    let action = preferred
        .iter()
        .filter(offered)
        .nth(pick % 2)
        .or_else(|| preferred.iter().find(offered))
        .unwrap_or_else(|| unreachable!("an available decision: {last}"));
    let offer = available
        .iter()
        .find(|offer| offer["action"] == *action)
        .unwrap_or_else(|| unreachable!("{action}"));
    Command::Decide(DecideArgs {
        action: (*action).to_owned(),
        target: offer["target"].as_str().map(str::to_owned),
        intent: intent(last),
        revision: revision(last),
        request: must(RequestId::parse(&format!("r{request}"))),
    })
}

/// `reply` with its presentation stamps (`at`, `reveal_at`, `next_at`) made relative to the
/// reply's earliest: the Commit's stamp is wall-clock time in every session (the core's
/// `presentation_ms`), while the gaps between beats, where a timing leak would show, stay.
fn relative(reply: &Value) -> Value {
    fn stamps(value: &Value, out: &mut Vec<u64>) {
        match value {
            Value::Object(fields) => {
                for (key, field) in fields {
                    match (key.as_str(), field.as_u64()) {
                        ("at" | "reveal_at" | "next_at", Some(stamp)) => out.push(stamp),
                        _ => stamps(field, out),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| stamps(item, out)),
            _ => {}
        }
    }
    fn shift(value: &mut Value, base: u64) {
        match value {
            Value::Object(fields) => {
                for (key, field) in fields.iter_mut() {
                    match (key.as_str(), field.as_u64()) {
                        ("at" | "reveal_at" | "next_at", Some(stamp)) => {
                            *field = json!(stamp - base);
                        }
                        _ => shift(field, base),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| shift(item, base)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    stamps(reply, &mut all);
    let mut relative = reply.clone();
    shift(&mut relative, all.into_iter().min().unwrap_or(0));
    relative
}

/// Asserts two worlds' replies are byte-identical up to the first event of `kind` (that
/// event included when `inclusive`): earlier replies whole, that reply's events up to it.
/// Returns how many replies were compared whole.
fn identical_until(a: &[Value], b: &[Value], kind: &str, inclusive: bool) -> usize {
    for (index, (left, right)) in a.iter().zip(b).enumerate() {
        let (left, right) = (&relative(left), &relative(right));
        let cut = |reply: &Value| {
            reply["events"]
                .as_array()
                .and_then(|events| events.iter().position(|event| event["kind"] == kind))
        };
        match (cut(left), cut(right)) {
            (None, None) => assert_eq!(
                left.to_string(),
                right.to_string(),
                "reply {index} differs before {kind}"
            ),
            (at_left, at_right) => {
                assert_eq!(at_left, at_right, "reply {index}: {kind} at another place");
                let at = at_left.unwrap_or_default() + usize::from(inclusive);
                let prefix = |reply: &Value| json!(reply["events"].as_array().map(|e| &e[..at]));
                assert_eq!(
                    prefix(left).to_string(),
                    prefix(right).to_string(),
                    "reply {index} differs before its {kind}"
                );
                return index;
            }
        }
    }
    a.len().min(b.len())
}

/// The journal up to and including the economy's last acceptance, as JSON lines.
fn journal_to_acceptance(world: &World) -> String {
    let envelopes = world.journal.envelopes();
    let accepted = envelopes
        .iter()
        .rposition(|envelope| matches!(envelope.event, EconomicEvent::Accepted(_)))
        .unwrap_or_else(|| unreachable!("an accepted book"));
    must(serde_json::to_string(&envelopes[..=accepted]))
}

/// The offer the deal's reply publishes right after `accepted`.
fn published_offer(replies: &[Value]) -> Value {
    replies
        .iter()
        .find_map(|reply| {
            let events = reply["events"].as_array()?;
            let at = events
                .iter()
                .position(|event| event["kind"] == "accepted")?;
            Some(events[at + 1]["state"]["offer"].clone())
        })
        .unwrap_or_else(|| unreachable!("a deal"))
}

/// How many shoes the session-level hole swap compares: 24 in the focused suite, more for a
/// soak (`EDGE_PROBE_SHOES=500`; each shoe opens two development ledgers).
fn shoes() -> u64 {
    std::env::var("EDGE_PROBE_SHOES")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(24)
}

#[test]
fn swapping_the_hole_card_changes_nothing_until_it_is_turned() {
    let mut chooser = 0x15;
    let mut compared = 0;
    let shoes = shoes();
    for scenario in 0..shoes {
        let mut cards = deck(scenario);
        match scenario % 4 {
            1 => bring(&mut cards, 1, |card| card.rank == 1),
            2 => {
                let first = cards[0].rank;
                bring(&mut cards, 2, |card| card.rank == first);
            }
            3 => bring(&mut cards, 1, ten),
            _ => {}
        }
        let up = cards[1];
        let peek = natural(up, cards[3]);
        let Some(other) = swapped(&cards, 3, |card| natural(up, card) == peek) else {
            continue;
        };
        let offers = || drawing(&[OFFER_SETS[usize::try_from(scenario % 6).unwrap_or(0)]]);
        let mut real = World::new(recorded(&cards), offers());
        let chips = 1 + u32::try_from(scenario % 3).unwrap_or(0);
        let (script, seen) = script(&mut real, chips, &mut chooser, false);
        let mut twin = World::new(recorded(&other), offers());
        let shown = twin.play(&script);
        assert_ne!(cards[3].rank, other[3].rank);
        // The book, its quote, the stale DEAL's refusal, the deal and every decision before
        // the hole turns are compared whole.
        assert!(identical_until(&seen, &shown, "turned", false) >= 4);
        compared += 1;
    }
    assert!(compared >= shoes * 5 / 6, "{compared} of {shoes}");
    if let Ok(dir) = std::env::var("EDGE_EVIDENCE_DIR") {
        let path = std::path::Path::new(&dir).join("hole-swap-sessions.txt");
        must(std::fs::write(
            path,
            format!("{compared} of {shoes} shoes compared\n"),
        ));
    }
}

#[test]
fn swapping_the_next_undealt_card_at_a_split_changes_nothing_until_it_is_dealt() {
    let mut chooser = 0x5;
    let mut splits = 0;
    for scenario in 0..40_u64 {
        let mut cards = deck(1_000 + scenario);
        let first = cards[0].rank;
        bring(&mut cards, 2, |card| card.rank == first);
        // An up card that asks no insurance and no natural, so the split comes first.
        bring(&mut cards, 1, |card| (2..=9).contains(&card.rank));
        if natural(cards[1], cards[3]) {
            continue;
        }
        let offers = || drawing(&[OFFER_SETS[1]]);
        let mut real = World::new(recorded(&cards), offers());
        let (script, seen) = script(&mut real, 1, &mut chooser, false);
        let split = seen.iter().position(|reply| {
            reply["events"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|event| event["kind"] == "stake_added" && event["stake_kind"] == "split")
        });
        let Some(split) = split else { continue };
        // The split drew the fifth and sixth cards; the seventh is the next undealt one.
        let Some(other) = swapped(&cards, 6, |_| true) else {
            continue;
        };
        let mut twin = World::new(recorded(&other), offers());
        let shown = twin.play(&script[..=split]);
        assert_eq!(
            identical_until(&seen[..split], &shown[..split], "turned", false),
            split
        );
        // The split's reply up to the next card: a split of aces completes the dealer, whose
        // draws begin with the swapped card after the hole turns.
        identical_until(&seen[split..=split], &shown[split..=split], "turned", false);
        let state = |reply: &Value| {
            reply["events"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|event| event["kind"] == "game_state")
                .map(|event| {
                    (
                        event["state"]["advice"].clone(),
                        event["state"]["hands"].clone(),
                    )
                })
        };
        assert_eq!(state(&seen[split]), state(&shown[split]), "advice and jars");
        splits += 1;
    }
    assert!(splits >= 10, "{splits}");
}

/// The replies of `replies` whose DEAL the economy accepted.
fn deals(replies: &[Value]) -> Vec<Value> {
    replies
        .iter()
        .filter(|reply| {
            reply["events"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|event| event["kind"] == "accepted")
        })
        .cloned()
        .collect()
}

/// The six worlds of one shoe whose offer draws differ only at hand `differ` (0 or 1); the
/// first hand wins by standing, so a second hand redeems a charge.
fn six_offers(differ: usize) {
    // Hand 1: player 10, 10 against 10 up, 7 down: stand, 20 beats 17 and keeps a charge.
    let mut cards = deck(77);
    for (at, rank) in [(0, 10), (1, 10), (2, 10), (3, 7)] {
        bring(&mut cards, at, |card| card.rank == rank);
    }
    let shared = OFFER_SETS[2];
    let mut worlds: Vec<(World, [u8; 6])> = OFFER_SETS
        .iter()
        .map(|offer| {
            let draws = if differ == 0 {
                vec![*offer]
            } else {
                vec![shared, *offer]
            };
            (World::new(recorded(&cards), drawing(&draws)), *offer)
        })
        .collect();
    let (first, own) = &mut worlds[0];
    let own = *own;
    let mut chooser = 0x6;
    let mut seen = Vec::new();
    let mut earlier = 0;
    // Every hand is dealt from a fresh shoe (the module checks it, F8): the second hand's is
    // recorded too, after the table is left and opened again.
    let second = deck(78);
    let mut scripts = Vec::new();
    for hand in 0..=differ {
        if hand > 0 {
            let reopened = first.reopen(&second);
            earlier += reopened.len();
            seen.extend(reopened);
        }
        let (script, replies) = script(first, 1, &mut chooser, hand < differ);
        if hand < differ {
            earlier += replies.len();
        }
        scripts.push(script);
        seen.extend(replies);
    }
    let journal = journal_to_acceptance(first);
    assert_eq!(published_offer(&deals(&seen)[differ..]), json!(own));
    let held = &seen[earlier.saturating_sub(1)]["state"]["game"]["carry"];
    assert_eq!(held.is_object(), differ == 1, "{held}");
    for (world, offer) in &mut worlds[1..] {
        let mut shown = Vec::new();
        for (hand, script) in scripts.iter().enumerate() {
            if hand > 0 {
                shown.extend(world.reopen(&second));
            }
            shown.extend(world.play(script));
        }
        // The hands before share their offer and are identical whole; the differing hand's
        // book, quote, refusal and DEAL up to its acceptance are identical too.
        for (left, right) in seen[..earlier].iter().zip(&shown[..earlier]) {
            assert_eq!(relative(left).to_string(), relative(right).to_string());
        }
        identical_until(&seen[earlier..], &shown[earlier..], "accepted", true);
        // The economy accepted the same request on the same terms: the quote never depended
        // on the hidden offer (F4).
        assert_eq!(journal_to_acceptance(world), journal, "offer {offer:?}");
        assert_eq!(published_offer(&deals(&shown)[differ..]), json!(offer));
    }
}

#[test]
fn the_six_offers_publish_identically_until_accepted() {
    six_offers(0);
}

#[test]
fn the_six_offers_publish_identically_until_accepted_with_a_held_charge() {
    six_offers(1);
}

/// A Leyden table seated directly at a donated development ledger (the module seam), after
/// the healthy close that anchors the donation, with funds for every hand.
fn seated() -> (LocalLedger, LeydenTable, Wallet) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger = must(
        LocalLedger::development(clock.clone(), LEDGER_SEED)
            .and_then(|ledger| ledger.with_house_donation(Cents(DONATION))),
    );
    let midnight = GENESIS - GENESIS.rem_euclid(DAY);
    clock.set(UnixTime(midnight + DAY + 12 * 3_600));
    let seat = ledger
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("the development seat"));
    let wallet = seat.wallet().clone();
    must(wallet.tick());
    let account = wallet.account();
    must(
        wallet
            .economy_mut()
            .deposit(account, Cents(10_000_000), TransferSource::External),
    );
    let mut table = LeydenTable::new(0);
    table.open(OpenContext {
        spendable: wallet.available().0,
        backend: "local".into(),
        unit: ledger.currency(),
        seat: Some(seat),
    });
    (ledger, table, wallet)
}

/// What the table publishes while its hand waits for a decision: the hand state (hands,
/// jars, walks, `advice`, `unavailable`), the offers, the shoe view and the quote request.
fn published(table: &mut LeydenTable) -> String {
    let state = table.in_hand_state(true);
    let room = match (&table.seat, &table.round) {
        (Some(seat), Some(round)) => seat.wallet().contingent_room(round.book).0,
        _ => 0,
    };
    let offers = offers::offers(&mut table.table, room);
    let shoe = round::shoe(&table.table, true);
    let quote = table.quote_request().map(|request| json!(request));
    json!({
        "state": state,
        "offers": offers,
        "shoe": shoe,
        "quote": quote.map_err(|refusal| json!(refusal)),
    })
    .to_string()
}

/// Swaps the hole card for every other rank with the same peek result: what the table
/// publishes stays the same. Returns the swaps made.
fn unchanged_by_the_hole(table: &mut LeydenTable) -> usize {
    let seen = published(table);
    let (up, hole) = (table.table.dealer[0], table.table.dealer[1]);
    let mut swaps = 0;
    for rank in (1..=13).filter(|rank| *rank != hole.rank) {
        let other = Card {
            rank,
            suit: hole.suit,
        };
        if natural(up, other) != natural(up, hole) {
            continue;
        }
        table.table.dealer[1] = other;
        let shown = published(table);
        table.table.dealer[1] = hole;
        assert_eq!(shown, seen, "the hole {hole:?} swapped for {other:?}");
        swaps += 1;
    }
    swaps
}

/// A seeded choice among `offers`' available decisions, splitting whenever offered.
fn choose(offers: &[Offer], chooser: &mut u64) -> Offer {
    *chooser = chooser
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1);
    let pick = usize::try_from(*chooser >> 33).unwrap_or(0);
    let available: Vec<&Offer> = offers
        .iter()
        .filter(|offer| offer.unavailable.is_none())
        .collect();
    available
        .iter()
        .find(|offer| offer.action == "split")
        .copied()
        .unwrap_or_else(|| available[pick % available.len()])
        .clone()
}

#[test]
fn over_500_hands_no_decision_publishes_the_hole_card() {
    let (_ledger, mut table, _wallet) = seated();
    let mut chooser = 0x500;
    let (mut decisions, mut swaps, mut split_decisions) = (0, 0, 0);
    for hand in 0..500_u32 {
        for command in [
            GameCommand::SelectChip { value: 100 },
            GameCommand::Place {
                target: MAIN.into(),
                chips: 1 + hand % 3,
            },
        ] {
            table
                .command(&command)
                .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        }
        table
            .commit()
            .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        let mut steps = table
            .play()
            .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        while let Some(offers) = steps.iter().find_map(|step| match step {
            Step::Offered { offers } => Some(offers.clone()),
            _ => None,
        }) {
            swaps += unchanged_by_the_hole(&mut table);
            decisions += 1;
            split_decisions += usize::from(table.table.seats[0].hands.len() == 2);
            let offer = choose(&offers, &mut chooser);
            steps = table
                .decide(&offer)
                .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        }
        assert!(
            steps
                .iter()
                .any(|step| matches!(step, Step::Settled { .. })),
            "hand {hand} settles: {steps:?}"
        );
        assert!(table.round.is_none(), "hand {hand} is over");
    }
    assert!(decisions >= 500, "{decisions}");
    assert!(split_decisions >= 20, "{split_decisions}");
    assert!(swaps >= decisions * 8, "{swaps}");
}

#[test]
fn a_pre_chance_void_restores_the_kept_charge_with_its_deadline() {
    // Hand 1: player 10, 10 against 10 up, 7 down: standing wins and keeps a charge.
    let mut cards = deck(59);
    for (at, rank) in [(0, 10), (1, 10), (2, 10), (3, 7)] {
        bring(&mut cards, at, |card| card.rank == rank);
    }
    let mut world = World::new(recorded(&cards), drawing(&[OFFER_SETS[2]]));
    let mut chooser = 0x59;
    let (_, replies) = script(&mut world, 1, &mut chooser, true);
    let won = &replies[replies.len() - 1];
    let held = world
        .wallet
        .open_carry()
        .unwrap_or_else(|| unreachable!("the win keeps a charge: {won}"));
    assert_eq!(won["state"]["game"]["carry"]["closes_left"], 7, "{won}");

    // The fault: the table is left and opened again on a recorded shoe of six cards. They
    // deal the next hand's opening, but no fresh eight-deck shoe holds six, so after the
    // economy accepted the book the module finds the shoe replaced (F8), before any card of
    // the hand is public.
    let reopened = world.reopen(&cards[4..10]);
    assert_eq!(
        reopened[1]["state"]["game"]["carry"],
        won["state"]["game"]["carry"]
    );
    for command in [
        Command::SelectChip { value: 100 },
        Command::Place {
            target: MAIN.into(),
            chips: 1,
        },
    ] {
        let reply = world.run(command);
        assert!(reply["ok"].is_object(), "{reply}");
    }
    let available = world.wallet.available().0;
    let journaled = world.journal.envelopes().len();
    let failed = world.run(Command::Commit { quote_id: None });
    let written: Vec<_> = world
        .journal
        .envelopes_since(journaled)
        .into_iter()
        .map(|envelope| envelope.event)
        .collect();
    assert!(
        matches!(
            written.as_slice(),
            [EconomicEvent::Accepted(_), .., EconomicEvent::Voided(_)]
        ),
        "accepted, then voided before any card: {written:?} {failed}"
    );
    // The void restores the charge the hand redeemed, once and with its deadline; the stake
    // and the fee come back; the refusal shows the charge.
    assert_eq!(failed["refused"]["rule"], "table_rule", "{failed}");
    assert_eq!(world.wallet.open_carry(), Some(held));
    assert_eq!(world.wallet.available().0, available);
    assert_eq!(
        failed["state"]["game"]["carry"], won["state"]["game"]["carry"],
        "{failed}"
    );
    let shown = world.run(Command::SelectChip { value: 100 });
    let game = &shown["state"]["game"];
    assert_eq!(game["carry"], won["state"]["game"]["carry"], "{shown}");
    assert!(
        game.get("notice").is_none(),
        "drawn again silently: {shown}"
    );
    assert!(game["offer"].is_null(), "{shown}");

    // LJ-23 (Codex 518956ab B2): the voided Main is the wager on the felt again, open, in the
    // table's own book, its game state and the public snapshot alike: its reservation and the
    // balance beside it are the wallet's; and the next DEAL plays it.
    for reply in [&failed, &shown] {
        let state = &reply["state"];
        assert_eq!(state["phase"], "open", "{reply}");
        assert_eq!(state["game"]["betting"]["main"], 100, "{reply}");
        assert_eq!(state["game"]["betting"]["cost"], 200, "{reply}");
        assert_eq!(state["book"], json!({ MAIN: 100 }), "{reply}");
        assert_eq!(state["total_bet"], 100, "{reply}");
        assert_eq!(state["balance"], available - 200, "{reply}");
    }
    // The snapshot reserves the stake; the fee is held back in the balance checked above.
    assert_eq!(world.server.snapshot().reserved(), 100);
    let dealt = world.run(Command::Commit { quote_id: None });
    assert!(dealt["ok"].is_object(), "the voided Main deals: {dealt}");
    assert!(
        world
            .journal
            .envelopes_since(journaled)
            .iter()
            .filter(|envelope| matches!(envelope.event, EconomicEvent::Accepted(_)))
            .count()
            == 2,
        "accepted again"
    );
}

/// A player natural against a dealer ace, answered with `action`, through the real module seam.
fn player_natural_peek(hole: &str, action: &str) -> Vec<Value> {
    let mut cards = deck(39);
    let opening = ["AC", "AS", "KC", hole].map(|card| must(Card::parse(card)).rank);
    for (index, rank) in opening.into_iter().enumerate() {
        bring(&mut cards, index, |card| card.rank == rank);
    }
    let mut world = World::new(recorded(&cards), drawing(&[OFFER_SETS[0]]));
    for command in [
        Command::SelectChip { value: 100 },
        Command::Place {
            target: MAIN.into(),
            chips: 1,
        },
    ] {
        let reply = world.run(command);
        assert!(reply["ok"].is_object(), "{reply}");
    }
    let dealt = world.run(Command::Commit { quote_id: None });
    assert!(dealt["ok"].is_object(), "{dealt}");
    assert_eq!(dealt["state"]["game"]["stage"], "insurance", "{dealt}");
    let answered = world.run(Command::Decide(DecideArgs {
        action: action.into(),
        target: None,
        intent: intent(&dealt),
        revision: revision(&dealt),
        request: must(RequestId::parse("player-natural-peek")),
    }));
    assert!(answered["ok"].is_object(), "{answered}");
    [dealt, answered]
        .into_iter()
        .map(|reply| {
            json!({
                "tool": if reply["events"].as_array().into_iter().flatten().any(|event| event["kind"] == "committed") { "commit" } else { "decide" },
                "events": reply["events"],
                "state": reply["state"],
            })
        })
        .collect()
}

#[test]
fn player_natural_publishes_the_peek_throughout_its_check() {
    let cases = [
        ("declined_player_natural", "5C", "no_insurance", false),
        ("insured_player_natural", "5C", "insurance", false),
        ("insured_both_natural", "TC", "insurance", true),
    ];
    let recorded = cases
        .into_iter()
        .map(|(name, hole, action, _)| (name, player_natural_peek(hole, action)))
        .collect::<Vec<_>>();
    for (name, hole, action, dealer_natural) in cases {
        let replies = &recorded
            .iter()
            .find(|(recorded_name, _)| recorded_name == &name)
            .unwrap_or_else(|| unreachable!("recorded case"))
            .1;
        let events = replies[1]["events"]
            .as_array()
            .unwrap_or_else(|| unreachable!("decision events"));
        let anchor = events
            .iter()
            .find(|event| event["kind"] == "decided")
            .and_then(|event| event["at"].as_u64())
            .unwrap_or_else(|| unreachable!("decision anchor"));
        let states = events
            .iter()
            .filter(|event| event["kind"] == "game_state")
            .take(2)
            .collect::<Vec<_>>();
        assert_eq!(states.len(), 2, "{name}: {action} against {hole}");
        for (index, event) in states.into_iter().enumerate() {
            assert_eq!(
                event["reveal_at"].as_u64(),
                Some(anchor + if index == 0 { 0 } else { 2_000 }),
                "{name}: check state {index}"
            );
            assert_eq!(
                event["state"]["peek_natural"], dealer_natural,
                "{name}: dealer-natural flag at {index}"
            );
            assert_eq!(
                event["state"]["peek_no_natural"], !dealer_natural,
                "{name}: no-natural flag at {index}, after {action} against {hole}"
            );
        }
    }
}
