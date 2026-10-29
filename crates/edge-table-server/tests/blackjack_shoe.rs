//! BJ-04: Blackjack's shoe on the server (ADR 0003; grill Q62-Q74, Q147, Q227; F13, F23; G1,
//! G6, G7), played in process through [`TableServer::execute`] on the seated local ledger.
//!
//! The crate deals its eight-deck shoe to the last card and reshuffles a fresh one at the draw
//! that finds it empty, usually inside a round. A twin of the table (the public table-chance
//! derivation, generation 0, and the rule crate's own `Table`) is played in lockstep with the
//! served session: the same books and the same decisions, so the twin is the rebuilt shoe every
//! claim is checked against, across successive shuffles from the same generator (F13).
use craps_terminal::{
    blackjack::rules::{score, Bet, Card, Decision, Phase as TablePhase, Table},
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
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    cards::{CardFamily, PublicCard, ShoeView},
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    games::blackjack::{offers::HandIds, roster, shoe, stage},
    protocol::Phase,
    seat::table_seed,
    seat::Step,
    server::{Command, Identity, TableServer},
};
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
use serde_json::Value;
use std::collections::VecDeque;

const GAME: &str = "blackjack";
const GENESIS: i64 = 1_792_000_000;
/// Blackjack's crate numbers its suits clubs first (seam S3).
const FAMILY: CardFamily = CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES;
/// An eight-deck shoe.
const SHOE: u32 = 416;

/// A book: the chip and how many of it on each spot's Main (spots from 0).
#[derive(Clone, Copy)]
struct Book {
    chip: i64,
    chips: u32,
    spots: &'static [usize],
}

/// One spot, 2.00 on its Main (S4's fixture book).
const ONE_SPOT: Book = Book {
    chip: 100,
    chips: 2,
    spots: &[0],
};
/// Five spots, 0.50 on each Main.
const FIVE_SPOTS: Book = Book {
    chip: 50,
    chips: 1,
    spots: &[0, 1, 2, 3, 4],
};

fn public(card: Card) -> PublicCard {
    FAMILY
        .card(card.rank, card.suit)
        .unwrap_or_else(|| unreachable!("a card"))
}

/// The cards still in `table`'s shoe.
fn remaining(table: &Table) -> u32 {
    table
        .unseen()
        .counts
        .iter()
        .flatten()
        .map(|&count| u32::from(count))
        .sum()
}

/// A full eight-deck composition.
fn fresh() -> ShoeState {
    ShoeState {
        counts: [[8; 4]; 13],
    }
}

/// The action word of a decision (BJ ADR 0001).
fn word(decision: Decision) -> &'static str {
    match decision {
        Decision::Hit => "hit",
        Decision::Stand => "stand",
        Decision::Double => "double",
        Decision::Split => "split",
        Decision::Insure => "insurance",
        Decision::DeclineInsurance => "no_insurance",
        Decision::CashOut => "cash_out",
    }
}

/// The base policy: insurance declined, hit below 17, otherwise stand.
fn basic(table: &Table) -> Decision {
    if table.phase == TablePhase::Insurance {
        return Decision::DeclineInsurance;
    }
    let (seat, hand) = table
        .turn
        .unwrap_or_else(|| unreachable!("a hand on its turn"));
    if score(&table.seats[seat].hands[hand].cards).0 < 17 {
        Decision::Hit
    } else {
        Decision::Stand
    }
}

/// The twin of the first table at `seed`.
fn twin(seed: &[u8; 32]) -> Table {
    let mut table = Table::new(table_seed(seed, DEVELOPMENT, GAME, 0));
    // The twin decides only which cards come; its money never limits a decision.
    table.balance = 1_000_000_000;
    table
}

/// Stakes and deals `book` on the twin.
fn twin_deal(table: &mut Table, book: Book) {
    for &seat in book.spots {
        table
            .place(seat, Bet::Main, book.chip * i64::from(book.chips))
            .unwrap_or_else(|e| unreachable!("the twin stakes: {e}"));
    }
    table
        .deal()
        .and_then(|()| table.reveal_opening())
        .unwrap_or_else(|e| unreachable!("the twin deals: {e}"));
}

/// Completes the twin's round once the players' turn is over, as the module does.
fn twin_settle(table: &mut Table) {
    if table.phase == TablePhase::Dealer {
        table
            .complete_dealer()
            .and_then(|()| table.settle())
            .unwrap_or_else(|e| unreachable!("the twin settles: {e}"));
    }
}

fn deciding(table: &Table) -> bool {
    matches!(table.phase, TablePhase::Insurance | TablePhase::Player)
}

/// A seated session and its twin.
struct Session {
    server: TableServer,
    journal: JournalHandle,
    twin: Table,
    requests: u32,
}

/// One round's replies: the commit's, then each decision's, with the decision taken.
struct Round {
    /// Cards in the twin's shoe before the round.
    before: u32,
    /// The twin's unseen composition before the round.
    unseen: ShoeState,
    /// The shoe view the snapshot showed at the commit.
    shown: ShoeView,
    /// The `quote` command's quote ID just before the commit, and the accepted one.
    quoted: String,
    accepted: String,
    /// The economy's book ID.
    book: String,
    replies: Vec<(Option<Decision>, Value)>,
}

impl Session {
    fn open(seed: [u8; 32]) -> Self {
        let clock = ScriptedClock::at(UnixTime(GENESIS));
        let mut ledger = LocalLedger::development(clock.clone(), seed)
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let seated = ledger
            .seat_for(DEVELOPMENT)
            .unwrap_or_else(|e| unreachable!("seat: {e}"));
        let journal = ledger.journal_handle();
        let server = TableServer::new(
            Box::new(seated),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "agent".into(),
            },
            Box::new(clock),
        );
        let mut session = Self {
            server,
            journal,
            twin: twin(&seed),
            requests: 0,
        };
        let opened = session.run(Command::OpenTable { game: GAME.into() });
        assert!(opened["ok"].is_object(), "{opened}");
        session
    }

    fn run(&mut self, command: Command) -> Value {
        self.server.execute("test", command).to_json()
    }

    fn state(&self) -> Value {
        serde_json::to_value(self.server.snapshot()).unwrap_or_default()
    }

    /// The shoe view the snapshot shows.
    fn shoe(&self) -> ShoeView {
        self.server
            .snapshot()
            .shoe
            .clone()
            .unwrap_or_else(|| unreachable!("a shoe view: {}", self.state()))
    }

    fn place(&mut self, book: Book) {
        let chosen = self.run(Command::SelectChip { value: book.chip });
        assert!(chosen["ok"].is_object(), "{chosen}");
        for &seat in book.spots {
            let placed = self.run(Command::Place {
                target: format!("hand-{}.main", seat + 1),
                chips: book.chips,
            });
            assert!(placed["ok"].is_object(), "{placed}");
        }
    }

    /// The `quote` command's quote ID for the book on the felt.
    fn quote_id(&mut self) -> String {
        let quoted = self.run(Command::Quote);
        quoted["ok"]["quote"]["quote_id"]
            .as_str()
            .unwrap_or_else(|| unreachable!("a quote: {quoted}"))
            .to_owned()
    }

    fn decide(&mut self, decision: Decision) -> Value {
        let action = word(decision);
        let snapshot = self.server.snapshot();
        let offer = snapshot
            .offers
            .iter()
            .find(|offer| offer.action == action)
            .unwrap_or_else(|| unreachable!("{action} is offered: {}", self.state()));
        let target = offer.target.clone();
        let revision = snapshot.offers_revision.unwrap_or_default();
        self.requests += 1;
        let request = RequestId::parse(&format!("req-{}", self.requests))
            .unwrap_or_else(|e| unreachable!("{e}"));
        self.run(Command::Decide(DecideArgs {
            action: action.into(),
            target,
            intent: self.server.snapshot().intent.unwrap_or_default(),
            revision,
            request,
        }))
    }

    /// Plays one round of `book` on the server and the twin, each decision chosen by
    /// `policy` on the twin.
    fn round(&mut self, book: Book, mut policy: impl FnMut(&Table) -> Decision) -> Round {
        let before = remaining(&self.twin);
        let unseen = self.twin.unseen();
        self.place(book);
        let shown = self.shoe();
        let quoted = self.quote_id();
        let committed = self.run(Command::Commit { quote_id: None });
        assert_eq!(kinds_of(&committed, "accepted"), 1, "{committed}");
        let accepted = events(&committed)
            .into_iter()
            .find(|e| e["kind"] == "accepted")
            .unwrap_or_default();
        let field = |name: &str| accepted[name].as_str().unwrap_or_default().to_owned();
        assert_eq!(
            self.ledger_quote_id(&field("book_id")),
            field("quote_id"),
            "the public acceptance is the economy's"
        );
        twin_deal(&mut self.twin, book);
        let mut replies = vec![(None, committed)];
        while deciding(&self.twin) {
            let decision = policy(&self.twin);
            self.twin
                .decide(decision)
                .unwrap_or_else(|e| unreachable!("the twin decides {decision:?}: {e}"));
            let reply = self.decide(decision);
            assert!(reply["ok"].is_object(), "{reply}");
            replies.push((Some(decision), reply));
        }
        twin_settle(&mut self.twin);
        assert_eq!(
            self.server.snapshot().phase,
            Phase::Open,
            "{}",
            self.state()
        );
        Round {
            before,
            unseen,
            shown,
            quoted,
            accepted: field("quote_id"),
            book: field("book_id"),
            replies,
        }
    }

    /// The ID of the quote the economy accepted book `book_id` on.
    fn ledger_quote_id(&self, book_id: &str) -> String {
        self.journal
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
        for envelope in self.journal.envelopes() {
            if let EconomicEvent::Accepted(accepted) = &envelope.event {
                if accepted.book.0.to_string() == book_id {
                    let request = QuoteRequest::from_terms(&accepted.quote.terms)
                        .unwrap_or_else(|e| unreachable!("from_terms: {e}"));
                    let TableState::Shoe { shoe } = request.table else {
                        unreachable!("not a shoe quote: {:?}", request.table)
                    };
                    return shoe;
                }
            }
        }
        unreachable!("no accepted book {book_id}")
    }
}

fn events(reply: &Value) -> Vec<Value> {
    reply["events"].as_array().cloned().unwrap_or_default()
}

fn kinds_of(reply: &Value, kind: &str) -> usize {
    events(reply).iter().filter(|e| e["kind"] == kind).count()
}

fn view_of(event: &Value) -> ShoeView {
    serde_json::from_value(event["view"].clone())
        .unwrap_or_else(|e| unreachable!("a shoe view in {event}: {e}"))
}

fn composition(view: &ShoeView) -> ShoeState {
    FAMILY
        .shoe_state(&view.unseen)
        .unwrap_or_else(|| unreachable!("a whole composition"))
}

// The view.

#[test]
fn the_table_opens_on_shoe_one_full_and_each_round_publishes_what_is_left() {
    let mut session = Session::open([0x41; 32]);
    let opened = session.shoe();
    assert_eq!(opened.decks, 8);
    assert_eq!(opened.remaining, SHOE);
    assert_eq!(opened.dealt, 0);
    assert_eq!(opened.burned, 0);
    assert_eq!(opened.burn_card, None);
    assert!(!opened.cut_reached);
    assert_eq!(opened.shoe, 1);
    assert_eq!(composition(&opened), fresh());

    let round = session.round(ONE_SPOT, basic);
    let view = session.shoe();
    let left = remaining(&session.twin);
    assert!(left < round.before, "the round drew cards");
    assert_eq!(view.remaining, left);
    assert_eq!(view.dealt, SHOE - left);
    assert_eq!(view.shoe, 1);
    assert_eq!(composition(&view), session.twin.unseen());
    let state = session.state();
    assert_eq!(state["game"]["shoe"], 1, "{state}");
    assert!(state["game"]["cut_reserve"].is_null(), "{state}");
    assert!(
        state["game"]
            .as_object()
            .is_some_and(|g| g.contains_key("cut_reserve")),
        "{state}"
    );
}

// The rebuilt shoe.

/// The served table's shoe rebuilt from its seed, independently of the crate's `Table`: eight
/// decks in rank-then-suit order shuffled by the same generator, and each later shoe shuffled
/// by that generator's continuation (F13). It walks the public stream: every draw takes its
/// next card, and a fresh shoe's `shoe` step must come exactly where it runs out.
struct Rebuilt {
    rng: StdRng,
    cards: VecDeque<Card>,
    number: u32,
    /// The face-down hole card and the shoe it came from.
    hole: Option<(Card, u32)>,
    /// The current shoe's composition less the cards from it seen face up, from the public
    /// stream alone: whatever the hole card is, this is the same (G1).
    public: ShoeState,
}

impl Rebuilt {
    fn new(seed: &[u8; 32]) -> Self {
        let mut shoe = Self {
            rng: StdRng::seed_from_u64(table_seed(seed, DEVELOPMENT, GAME, 0)),
            cards: VecDeque::new(),
            number: 1,
            hole: None,
            public: fresh(),
        };
        shoe.shuffle();
        shoe
    }

    fn shuffle(&mut self) {
        let mut cards = Vec::with_capacity(416);
        for _ in 0..8 {
            for rank in 1..=13 {
                for suit in 0..4 {
                    cards.push(Card { rank, suit });
                }
            }
        }
        cards.shuffle(&mut self.rng);
        self.cards = cards.into();
    }

    /// Walks one reply of a stage that followed `decision` (the deal's when `None`): the
    /// number of the stage's draws that came before a fresh shoe's step, if one came.
    fn walk(&mut self, decision: Option<Decision>, reply: &Value) -> Option<usize> {
        let mut draws = 0;
        let mut shuffled_after = None;
        // A split's first `dealt` moves the parent's second card (G7): not a draw.
        let mut moves = usize::from(decision == Some(Decision::Split));
        for event in events(reply) {
            match event["kind"].as_str().unwrap_or_default() {
                "shoe" => {
                    let view = view_of(&event);
                    if view.shoe == self.number {
                        assert_eq!(view.remaining as usize, self.cards.len(), "{event}");
                        // Between rounds an exactly empty shoe shows the fresh one dealt next
                        // (G6); otherwise the view is what the public stream leaves.
                        let expected = if view.remaining == 0 && self.hole.is_none() {
                            fresh()
                        } else {
                            self.public
                        };
                        assert_eq!(composition(&view), expected, "hole-safe unseen: {event}");
                        continue;
                    }
                    assert_eq!(view.shoe, self.number + 1, "shoes count up by one: {event}");
                    assert!(
                        self.cards.is_empty(),
                        "a new shoe while {} cards remain: {event}",
                        self.cards.len()
                    );
                    assert_eq!(view.remaining, SHOE, "{event}");
                    assert_eq!(view.dealt, 0, "{event}");
                    assert_eq!(composition(&view), fresh(), "{event}");
                    self.shuffle();
                    self.number += 1;
                    self.public = fresh();
                    shuffled_after = Some(draws);
                }
                "dealt" if moves > 0 => moves -= 1,
                "dealt" => {
                    let card = self.cards.pop_front().unwrap_or_else(|| {
                        unreachable!(
                            "a draw from an empty shoe with no shoe step before it: {event}"
                        )
                    });
                    if event["card"].is_null() {
                        self.hole = Some((card, self.number));
                    } else {
                        assert_eq!(
                            event["card"],
                            serde_json::to_value(public(card)).unwrap_or_default(),
                            "shoe order"
                        );
                        seen(&mut self.public, &event["card"]);
                    }
                    draws += 1;
                }
                "turned" => {
                    let (hole, from) = self
                        .hole
                        .take()
                        .unwrap_or_else(|| unreachable!("a hole card"));
                    assert_eq!(
                        event["card"],
                        serde_json::to_value(public(hole)).unwrap_or_default()
                    );
                    // A hole card from an earlier shoe is in neither shoe's view.
                    if from == self.number {
                        seen(&mut self.public, &event["card"]);
                    }
                }
                _ => {}
            }
        }
        shuffled_after
    }

    /// Walks a round: the draws across the round before a fresh shoe's step, if one came.
    fn round(&mut self, round: &Round) -> Option<usize> {
        let mut before = 0;
        let mut found = None;
        for (decision, reply) in &round.replies {
            let drawn = draws(*decision, reply);
            if let Some(at) = self.walk(*decision, reply) {
                assert!(found.is_none(), "one shuffle a round");
                found = Some(before + at);
            }
            before += drawn;
        }
        found
    }
}

/// Takes the face-up `card` out of `shoe`.
fn seen(shoe: &mut ShoeState, card: &Value) {
    let card: PublicCard =
        serde_json::from_value(card.clone()).unwrap_or_else(|e| unreachable!("a card: {e}"));
    let slot = &mut shoe.counts[usize::from(card.rank.number() - 1)]
        [usize::from(FAMILY.suit_index(card.suit))];
    *slot = slot
        .checked_sub(1)
        .unwrap_or_else(|| unreachable!("a card the shoe no longer holds: {card:?}"));
}

/// The draws a stage's reply carries (moves excluded).
fn draws(decision: Option<Decision>, reply: &Value) -> usize {
    kinds_of(reply, "dealt") - usize::from(decision == Some(Decision::Split))
}

// Where the shoe runs out.

/// The draw a reshuffle falls on in a one-spot round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Position {
    /// The round's first card: the shoe was exactly empty at the commit (G6).
    EmptyAtCommit,
    UpCard,
    /// The spot's second card.
    OpeningPlayerCard,
    HoleCard,
    Hit,
    Double,
    /// The split's first draw, the parent's second card.
    Split,
    /// The split's second draw, the new hand's second card, after the moved card.
    SplitSecondDraw,
    DealerDraw,
}

impl Position {
    /// The cards left in the shoe at the round's start.
    const fn left(self) -> u32 {
        match self {
            Self::EmptyAtCommit => 0,
            Self::UpCard => 1,
            Self::OpeningPlayerCard => 2,
            Self::HoleCard => 3,
            Self::Hit | Self::Double | Self::Split | Self::DealerDraw => 4,
            Self::SplitSecondDraw => 5,
        }
    }

    /// The first players' decision this round takes.
    const fn first(self) -> Option<Decision> {
        match self {
            Self::Hit => Some(Decision::Hit),
            Self::Double => Some(Decision::Double),
            Self::Split | Self::SplitSecondDraw => Some(Decision::Split),
            Self::DealerDraw => Some(Decision::Stand),
            _ => None,
        }
    }
}

/// The crossing round's policy: the position's first decision, then the base policy.
fn crossing(position: Position) -> impl FnMut(&Table) -> Decision {
    let mut first = position.first();
    move |table: &Table| {
        if table.phase == TablePhase::Player {
            if let Some(decision) = first.take() {
                return decision;
            }
        }
        basic(table)
    }
}

/// Plays `rounds` base-policy rounds of `book` on `table`, then reports whether the next round
/// starts with `position.left()` cards and reaches the position.
fn reaches(table: &mut Table, position: Position) -> Option<usize> {
    let mut rounds = 0;
    while remaining(table) > 12 {
        play_twin(table, ONE_SPOT, basic);
        rounds += 1;
    }
    while remaining(table) > position.left() {
        let before = remaining(table);
        play_twin(table, ONE_SPOT, basic);
        rounds += 1;
        if remaining(table) > before {
            // The shoe ran out at another draw.
            return None;
        }
    }
    if remaining(table) != position.left() {
        return None;
    }
    twin_deal(table, ONE_SPOT);
    if let Some(first) = position.first() {
        if table.phase == TablePhase::Insurance {
            table.decide(Decision::DeclineInsurance).ok()?;
        }
        if table.phase != TablePhase::Player || table.can_decide(first).is_err() {
            return None;
        }
        table.decide(first).ok()?;
        if position == Position::DealerDraw {
            if table.phase != TablePhase::Dealer {
                return None;
            }
            table.complete_dealer().ok()?;
            if table.dealer.len() < 3 {
                return None;
            }
        }
    }
    Some(rounds)
}

fn play_twin(table: &mut Table, book: Book, mut policy: impl FnMut(&Table) -> Decision) {
    twin_deal(table, book);
    while deciding(table) {
        let decision = policy(table);
        table
            .decide(decision)
            .unwrap_or_else(|e| unreachable!("the twin decides {decision:?}: {e}"));
    }
    twin_settle(table);
}

/// The first seed (bytes 0 and 1 varied) whose shoe runs out at `position`, and the base
/// rounds before that round.
fn seed_reaching(position: Position) -> ([u8; 32], usize) {
    for low in 0..=u8::MAX {
        for high in 0..=u8::MAX {
            let mut seed = [0x5b; 32];
            seed[0] = low;
            seed[1] = high;
            if let Some(rounds) = reaches(&mut twin(&seed), position) {
                return (seed, rounds);
            }
        }
    }
    unreachable!("no seed in 65536 reaches {position:?}")
}

/// Plays the base rounds and the crossing round of `position` on a served table, walking the
/// stream against the rebuilt shoe: the round in which the fresh shoe's step falls, and the
/// draws of that round before it.
fn cross(position: Position) -> (Session, Round, Option<usize>) {
    let (seed, rounds) = seed_reaching(position);
    let mut session = Session::open(seed);
    let mut shoe = Rebuilt::new(&seed);
    for n in 0..rounds {
        let round = session.round(ONE_SPOT, basic);
        assert_eq!(
            shoe.round(&round),
            None,
            "{position:?}: round {n} keeps the first shoe"
        );
    }
    let round = session.round(ONE_SPOT, crossing(position));
    assert_eq!(round.before, position.left(), "{position:?}");
    let at = shoe.round(&round);
    (session, round, at)
}

/// With `BJ04_EVIDENCE=<dir>`, writes the crossing round's public events as a journey log.
fn evidence(position: Position, round: &Round) {
    let Ok(dir) = std::env::var("BJ04_EVIDENCE") else {
        return;
    };
    let stages: Vec<Value> = round
        .replies
        .iter()
        .map(|(decision, reply)| {
            serde_json::json!({
                "decision": decision.map(word),
                "events": reply["events"],
            })
        })
        .collect();
    let log = serde_json::json!({
        "position": format!("{position:?}"),
        "cards_left_before_the_round": round.before,
        "stages": stages,
    });
    let path = format!("{dir}/crossing-{position:?}.json");
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&log).unwrap_or_default(),
    )
    .unwrap_or_else(|e| unreachable!("{path}: {e}"));
}

#[test]
fn a_reshuffle_at_each_draw_of_a_round_falls_at_that_exact_draw() {
    for position in [
        Position::UpCard,
        Position::OpeningPlayerCard,
        Position::HoleCard,
        Position::Hit,
        Position::Double,
        Position::Split,
        Position::SplitSecondDraw,
        Position::DealerDraw,
    ] {
        let (session, round, at) = cross(position);
        evidence(position, &round);
        assert_eq!(at, Some(position.left() as usize), "{position:?}");
        let view = session.shoe();
        assert_eq!(view.shoe, 2, "{position:?}");
        assert_eq!(view.remaining, remaining(&session.twin), "{position:?}");
        assert_eq!(session.state()["game"]["shoe"], 2, "{position:?}");
        // The fresh shoe's step comes before the card it deals, inside the stage that draws it.
        let (decision, _) = round
            .replies
            .iter()
            .find(|(_, reply)| {
                events(reply)
                    .iter()
                    .any(|e| e["kind"] == "shoe" && view_of(e).dealt == 0)
            })
            .unwrap_or_else(|| unreachable!("{position:?}: a stage with the fresh shoe"));
        let expected = position.first().filter(|_| position.left() >= 4);
        assert_eq!(*decision, expected, "{position:?}");
    }
}

#[test]
fn an_exactly_empty_shoe_at_the_commit_passes_and_shows_the_fresh_shoe_dealt_next() {
    let (session, round, at) = cross(Position::EmptyAtCommit);
    evidence(Position::EmptyAtCommit, &round);
    // G6: the view and the quote carry the fresh composition the deal's first draw takes.
    assert_eq!(round.shown.remaining, 0);
    assert_eq!(round.shown.shoe, 1);
    assert_eq!(composition(&round.shown), fresh());
    assert_eq!(
        round.quoted, round.accepted,
        "the commit is accepted on the quote shown"
    );
    // The economy re-derives the request from the live table, whose shoe is empty: pending
    // CR-BJ6 (see `the_economy_quotes_the_fresh_shoe_at_an_exactly_empty_commit`).
    assert_eq!(
        session.quoted_shoe(&round.book),
        round.unseen,
        "the economy's request"
    );
    assert_eq!(
        round.unseen,
        ShoeState {
            counts: [[0; 4]; 13]
        }
    );
    // The fresh shoe's step precedes the first card.
    assert_eq!(at, Some(0));
    let first = events(&round.replies[0].1)
        .into_iter()
        .position(|e| e["kind"] == "shoe" || e["kind"] == "dealt")
        .map(|at| events(&round.replies[0].1)[at]["kind"].clone());
    assert_eq!(first, Some(Value::from("shoe")));
    assert_eq!(session.shoe().shoe, 2);
}

#[test]
fn at_every_quote_the_view_is_the_crates_unseen_and_the_commit_carries_it() {
    let (seed, rounds) = seed_reaching(Position::Hit);
    let mut session = Session::open(seed);
    let mut all = Vec::new();
    for _ in 0..rounds {
        all.push(session.round(ONE_SPOT, basic));
    }
    all.push(session.round(ONE_SPOT, crossing(Position::Hit)));
    for _ in 0..3 {
        all.push(session.round(ONE_SPOT, basic));
    }
    for (n, round) in all.iter().enumerate() {
        assert_eq!(
            composition(&round.shown),
            round.unseen,
            "round {n}: the view is unseen()"
        );
        assert_eq!(round.shown.remaining, round.before, "round {n}");
        assert_eq!(
            round.quoted, round.accepted,
            "round {n}: accepted on the quote shown"
        );
        assert_eq!(
            session.quoted_shoe(&round.book),
            round.unseen,
            "round {n}: the request"
        );
    }
}

#[test]
#[ignore = "pending CR-BJ6: the economy's Blackjack request quotes an exactly empty shoe as empty"]
fn the_economy_quotes_the_fresh_shoe_at_an_exactly_empty_commit() {
    let (session, round, _) = cross(Position::EmptyAtCommit);
    assert_eq!(session.quoted_shoe(&round.book), fresh());
}

// The hidden-state probe.

#[test]
fn the_published_unseen_never_counts_the_hole_card_across_reshuffles() {
    // Every position puts the shoe's end somewhere else in a round: the hole card from the old
    // shoe (a decision or the dealer's draw reshuffles), from the new one (the deal does), or
    // the commit itself. Rounds after the crossing go on in the second shoe.
    for position in [
        Position::EmptyAtCommit,
        Position::UpCard,
        Position::HoleCard,
        Position::Hit,
        Position::Split,
        Position::DealerDraw,
    ] {
        let (seed, rounds) = seed_reaching(position);
        let mut session = Session::open(seed);
        let mut shoe = Rebuilt::new(&seed);
        for _ in 0..rounds {
            shoe.round(&session.round(ONE_SPOT, basic));
        }
        shoe.round(&session.round(ONE_SPOT, crossing(position)));
        for _ in 0..5 {
            shoe.round(&session.round(ONE_SPOT, basic));
        }
        assert_eq!(shoe.number, 2, "{position:?}");
    }
}

/// A whole shoe in an order of the test's own, as recorded cards: each card exactly once per deck.
fn recorded(seed: u64) -> Vec<Card> {
    let mut cards = Vec::with_capacity(416);
    for _ in 0..8 {
        for rank in 1..=13 {
            for suit in 0..4 {
                cards.push(Card { rank, suit });
            }
        }
    }
    cards.shuffle(&mut StdRng::seed_from_u64(seed));
    cards
}

/// The module's view of one spot's round dealt from `cards`, stage by stage while the hole card
/// is down: each stage's steps (cards, shoe views, stamped game state). The round hits below
/// 17 and then stands, so the dealer's turn never begins.
fn stages_while_hole_down(cards: Vec<Card>) -> Option<Vec<Vec<Step>>> {
    let mut table = Table::new(0);
    table.balance = 1_000_000_000;
    table.replay_cards(cards).ok()?;
    stages_of(table, 17)
}

/// The module's stages of one spot's round on `table` while the hole card is down, hitting
/// below `hit_below` and then standing; the shoe is counted from shoe 1.
fn stages_of(mut table: Table, hit_below: u8) -> Option<Vec<Vec<Step>>> {
    table.place(0, Bet::Main, 200).ok()?;
    let book = std::collections::BTreeMap::from([(roster::target_id(0, Bet::Main), 200)]);
    let mut count = shoe::Count::default();
    let before = shoe::remaining(&table);
    table.deal().and_then(|()| table.reveal_opening()).ok()?;
    if table.phase != TablePhase::Player {
        return None;
    }
    let ids = HandIds::dealt(&table);
    let mut steps = stage::deal(&table, &ids);
    steps.push(Step::GameState {
        state: stage::game_state(
            &table,
            &ids,
            &book,
            stage::View {
                hole_down: true,
                settled: None,
                shoe: 1,
            },
        ),
        offset_ms: Some(0),
    });
    count.stage(&table, before, 0, true, &mut steps);
    let mut stages = vec![steps];
    while table.phase == TablePhase::Player && score(&table.seats[0].hands[0].cards).0 < hit_below {
        let before = shoe::remaining(&table);
        table.decide(Decision::Hit).ok()?;
        if table.phase != TablePhase::Player {
            break;
        }
        let mut steps = stage::drawn(&table, &ids, (0, 0));
        steps.push(Step::GameState {
            state: stage::game_state(
                &table,
                &ids,
                &book,
                stage::View {
                    hole_down: true,
                    settled: None,
                    shoe: 1,
                },
            ),
            offset_ms: Some(0),
        });
        count.stage(&table, before, 0, false, &mut steps);
        stages.push(steps);
    }
    Some(stages)
}

#[test]
fn swapping_the_hole_card_for_another_rank_changes_nothing_published() {
    // One spot draws its card, the up card, its card, the hole card: index 3. The swap moves
    // the hole card deep into the shoe and brings a card of another rank into the hole.
    let mut compared = 0;
    for seed in 0..200 {
        let cards = recorded(seed);
        let Some(deep) = (40..416).find(|&at| cards[at].rank != cards[3].rank) else {
            continue;
        };
        let mut swapped = cards.clone();
        swapped.swap(3, deep);
        let (Some(original), Some(other)) = (
            stages_while_hole_down(cards),
            stages_while_hole_down(swapped),
        ) else {
            continue;
        };
        assert_eq!(
            original, other,
            "seed {seed}: the published stages differ by the hole card"
        );
        compared += 1;
    }
    assert!(
        compared >= 50,
        "only {compared} rounds kept the hole card down"
    );
}

// BJ-23: the swapped-hole probe across a reshuffle (Codex review of ffa4fa72).

/// Seeds searched for crossing pairs.
const CROSSING_SEEDS: u64 = 10_000;

/// The crate's table on `seed`, one spot standing each round (insurance declined), played
/// until a round would open on exactly three cards: that opening's first three cards come
/// from the old shoe and its hole card from the fresh one. `None` when the shoe ran out
/// elsewhere.
fn drained_to_three(seed: u64) -> Option<Table> {
    let mut table = Table::new(seed);
    table.balance = 1_000_000_000;
    loop {
        let left = shoe::remaining(&table);
        if left == 3 {
            return Some(table);
        }
        twin_deal(&mut table, ONE_SPOT);
        while deciding(&table) {
            let decision = if table.phase == TablePhase::Insurance {
                Decision::DeclineInsurance
            } else {
                Decision::Stand
            };
            table
                .decide(decision)
                .unwrap_or_else(|e| unreachable!("the drain decides: {e}"));
        }
        twin_settle(&mut table);
        if shoe::remaining(&table) > left {
            return None;
        }
    }
}

/// The opening `table` would deal next: spot 1's two cards and the dealer's up card, then the
/// hole card; `None` unless the players' turn follows with the hole down.
fn opening_of(mut peek: Table) -> Option<([(u8, u8); 3], Card)> {
    twin_deal(&mut peek, ONE_SPOT);
    if peek.phase != TablePhase::Player {
        return None;
    }
    let hand = &peek.seats[0].hands[0].cards;
    let face = |card: Card| (card.rank, card.suit);
    Some((
        [face(hand[0]), face(peek.dealer[0]), face(hand[1])],
        peek.dealer[1],
    ))
}

/// Seeds by the opening's three public cards, each with its hole card.
type Openings = std::collections::BTreeMap<[(u8, u8); 3], Vec<(u64, Card)>>;

#[test]
fn swapping_a_hole_card_drawn_from_a_fresh_shoe_changes_nothing_published() {
    // Tables whose old shoes end on the same three cards open identically; their fresh shoes
    // differ, so their hole cards do. Pair those whose holes differ in rank. The crate's
    // `Table` is not `Clone`: a seed's drain is replayed to play its crossing round.
    let mut openings: Openings = std::collections::BTreeMap::new();
    for seed in 0..CROSSING_SEEDS {
        if let Some((public, hole)) = drained_to_three(seed).and_then(opening_of) {
            openings.entry(public).or_default().push((seed, hole));
        }
    }
    let stages = |seed: u64| {
        drained_to_three(seed)
            .and_then(|table| stages_of(table, 0))
            .unwrap_or_else(|| unreachable!("seed {seed}: the hole stays down"))
    };
    let mut compared = 0;
    for tables in openings.values() {
        for (at, &(one, hole)) in tables.iter().enumerate() {
            for &(two, other) in &tables[at + 1..] {
                if hole.rank == other.rank {
                    continue;
                }
                let (original, swapped) = (stages(one), stages(two));
                assert_hole_from_the_fresh_shoe(one, &original);
                assert_hole_from_the_fresh_shoe(two, &swapped);
                assert_eq!(
                    original, swapped,
                    "seeds {one} and {two}: the published stages differ by the hole card"
                );
                compared += 1;
            }
        }
    }
    assert!(compared >= 5, "only {compared} crossing pairs");
}

/// The deal stage shows the old shoe's three cards, then the fresh shoe, then the hole card
/// face down: the fresh-shoe event fell at the hole card's draw.
fn assert_hole_from_the_fresh_shoe(seed: u64, stages: &[Vec<Step>]) {
    let deal = &stages[0];
    let at = deal
        .iter()
        .position(|step| matches!(step, Step::Dealt { spot, index: 1, .. } if spot == "dealer"))
        .unwrap_or_else(|| unreachable!("seed {seed}: the hole is dealt"));
    let draws_before = deal[..at]
        .iter()
        .filter(|step| matches!(step, Step::Dealt { .. }))
        .count();
    assert_eq!(
        draws_before, 3,
        "seed {seed}: three cards from the old shoe"
    );
    assert!(
        matches!(&deal[at - 1], Step::Shoe { view, .. }
            if view.shoe == 2 && view.remaining == SHOE && view.dealt == 0),
        "seed {seed}: the fresh shoe's event comes just before the hole: {deal:?}"
    );
    assert!(
        matches!(&deal[at], Step::Dealt { card: None, .. }),
        "seed {seed}: the hole is face down"
    );
}

// The reshuffle-frequency report (F23).

/// What a run of rounds showed about where the shoe ran out.
#[derive(Debug, Default)]
struct Frequency {
    rounds: usize,
    cards: usize,
    /// Rounds whose fresh shoe came after the round's first draw.
    inside: usize,
    /// Rounds whose fresh shoe came before the first card (the commit found it empty, G6).
    at_commit: usize,
    /// The reshuffles the cards each session drew must have made: one each time a session's
    /// draws pass a multiple of the shoe.
    expected: usize,
}

/// Plays `rounds` rounds of `book` in sessions of `per` rounds, each on its own seed.
fn frequency(book: Book, rounds: usize, per: usize) -> Frequency {
    let mut found = Frequency::default();
    for session_no in 0..rounds.div_ceil(per) {
        let mut seed = [0x77; 32];
        seed[0] = u8::try_from(session_no % 256).unwrap_or_default();
        seed[1] = u8::try_from(session_no / 256).unwrap_or_default();
        seed[2] = u8::try_from(book.spots.len()).unwrap_or_default();
        let mut session = Session::open(seed);
        let mut shoe = Rebuilt::new(&seed);
        let mut cards = 0;
        for _ in 0..per.min(rounds - found.rounds) {
            let round = session.round(book, basic);
            cards += round
                .replies
                .iter()
                .map(|(decision, reply)| draws(*decision, reply))
                .sum::<usize>();
            match shoe.round(&round) {
                Some(0) => found.at_commit += 1,
                Some(_) => found.inside += 1,
                None => {}
            }
            found.rounds += 1;
        }
        found.cards += cards;
        found.expected += cards.saturating_sub(1) / 416;
    }
    found
}

/// The report's line for one book.
fn line(spots: usize, found: &Frequency) -> String {
    #[expect(clippy::cast_precision_loss)]
    let per = |n: usize| n as f64 / found.rounds as f64;
    format!(
        "{{\"spots\": {spots}, \"rounds\": {}, \"cards\": {}, \"cards_per_round\": {:.2}, \"inside\": {}, \"inside_fraction\": {:.4}, \"at_commit\": {}, \"at_commit_fraction\": {:.4}, \"sessions_of\": 100}}",
        found.rounds,
        found.cards,
        per(found.cards),
        found.inside,
        per(found.inside),
        found.at_commit,
        per(found.at_commit),
    )
}

#[test]
#[ignore = "the F23 report: 2,000 rounds at each book; run with BJ04_REPORT=<path> to write it"]
fn reshuffle_frequency_over_two_thousand_rounds_at_five_spots_and_at_one() {
    let five = frequency(FIVE_SPOTS, 2_000, 100);
    let one = frequency(ONE_SPOT, 2_000, 100);
    if let Ok(path) = std::env::var("BJ04_REPORT") {
        let report = format!("[\n  {},\n  {}\n]\n", line(5, &five), line(1, &one));
        std::fs::write(&path, report).unwrap_or_else(|e| unreachable!("{path}: {e}"));
    }
    // Every time a session's draws pass the shoe's end, exactly one round shows a fresh shoe.
    for (spots, found) in [(5, &five), (1, &one)] {
        assert_eq!(
            found.inside + found.at_commit,
            found.expected,
            "{spots} spots over {} cards",
            found.cards
        );
    }
}

// The long-session cost of the native continuation (map.md's external condition): every accepted
// book carries every earlier round of the session and every native step replays them, so a
// round's cost grows with the session. Measured, not fixed: the economy lane owns the fix.

#[test]
#[ignore = "measurement: one long session; run with BJ04_COST=<path> [BJ04_COST_ROUNDS=<n>]"]
fn a_long_sessions_cost_per_round_grows_with_the_rounds_before_it() {
    let rounds: usize = std::env::var("BJ04_COST_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(400);
    let mut session = Session::open([0x5a; 32]);
    let mut lines = Vec::new();
    let mut seen = 0;
    let mut window = std::time::Duration::ZERO;
    let mut bytes = 0usize;
    let mut timed = 0u32;
    for n in 1..=rounds {
        let started = std::time::Instant::now();
        session.round(FIVE_SPOTS, basic);
        window += started.elapsed();
        timed += 1;
        let fresh = session.journal.envelopes_since(seen);
        seen += fresh.len();
        let accepted: usize = fresh
            .iter()
            .filter(|e| matches!(e.event, EconomicEvent::Accepted(_)))
            .map(|e| serde_json::to_vec(e).map(|v| v.len()).unwrap_or_default())
            .sum();
        bytes += fresh
            .iter()
            .map(|e| serde_json::to_vec(e).map(|v| v.len()).unwrap_or_default())
            .sum::<usize>();
        if n % 50 == 0 || n == 1 {
            let per = window / timed;
            lines.push(format!(
                "{{\"round\": {n}, \"ms_per_round_last_window\": {:.1}, \"accepted_event_bytes\": {accepted}, \"journal_bytes_total\": {bytes}}}",
                per.as_secs_f64() * 1000.0
            ));
            window = std::time::Duration::ZERO;
            timed = 0;
        }
    }
    if let Ok(path) = std::env::var("BJ04_COST") {
        std::fs::write(&path, format!("[\n  {}\n]\n", lines.join(",\n  ")))
            .unwrap_or_else(|e| unreachable!("{path}: {e}"));
    }
    assert!(!lines.is_empty());
}
