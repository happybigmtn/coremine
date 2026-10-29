//! LJ-11: the statistics drawer's figures over 1,000 seeded hands, each count checked against
//! an independent fold of the public stream (the crate's result labels, the decisions this test
//! took, the `accepted` fees, the journal's booked carries and the module's `expired` notices),
//! never against the module's own arithmetic. A kept charge that runs out at the daily close is
//! counted when the module notices it.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::events::EconomicEvent,
    units::Cents,
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "lightning-blackjack";
const MAIN: i64 = 100;
const GENESIS: i64 = 1_792_000_000;

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

fn run(
    server: &mut TableServer,
    command: Command,
    stream: &mut Vec<Value>,
    clock: &ScriptedClock,
) -> Value {
    clock.advance(2);
    let reply = server.execute("statistics", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    stream.extend(reply["events"].as_array().into_iter().flatten().cloned());
    reply
}

fn open(seed: [u8; 32]) -> (TableServer, JournalHandle, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    // The stdio journey's public local-capacity fixture (`--house-donation`).
    let mut ledger = must(
        LocalLedger::development(clock.clone(), seed)
            .and_then(|ledger| ledger.with_house_donation(Cents(1_000_000_000))),
    );
    let seated = must(ledger.seat_for(DEVELOPMENT));
    let journal = ledger.journal_handle();
    let mut server = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    clock.advance(86_401);
    run(&mut server, Command::Account, &mut Vec::new(), &clock);
    run(
        &mut server,
        Command::OpenTable { game: GAME.into() },
        &mut Vec::new(),
        &clock,
    );
    run(
        &mut server,
        Command::SelectChip { value: MAIN },
        &mut Vec::new(),
        &clock,
    );
    (server, journal, clock)
}

/// A two-card 21 dealt, not split, read from the hand's public cards.
fn natural(hand: &Value) -> bool {
    let cards = hand["cards"].as_array().cloned().unwrap_or_default();
    let ranks: Vec<&str> = cards
        .iter()
        .filter_map(|card| card["rank"].as_str())
        .collect();
    let ten = |rank: &str| matches!(rank, "10" | "J" | "Q" | "K");
    hand["from_split"] == false
        && ranks.len() == 2
        && ranks.contains(&"A")
        && ranks.iter().any(|rank| ten(rank))
}

/// The independent tally: what the stream, the journal and this test's own decisions say.
#[derive(Default, Debug)]
struct Tally {
    hands: u64,
    wins: u64,
    losses: u64,
    pushes: u64,
    naturals: u64,
    busts: u64,
    doubles: u64,
    splits: u64,
    insurance_taken: u64,
    insurance_won: u64,
    fees: i64,
    earned: BTreeMap<u64, u64>,
    redeemed: u64,
    expired: u64,
    covered_wins: u64,
    boost: i64,
    highest: Option<u64>,
    offers: BTreeMap<u64, u64>,
}

impl Tally {
    fn outcome(&mut self, outcome: &Value) {
        for hand in outcome["hands"].as_array().into_iter().flatten() {
            self.hands += 1;
            match hand["result"].as_str() {
                Some("WIN") => self.wins += 1,
                Some("PUSH") => self.pushes += 1,
                Some("BUST") => {
                    self.losses += 1;
                    self.busts += 1;
                }
                Some("LOSS") => self.losses += 1,
                // The crate's natural label: a two-card 21 dealt, not split, by its cards.
                _ if natural(hand) && outcome["dealer"]["natural"] == false => {
                    self.wins += 1;
                    self.naturals += 1;
                }
                other => unreachable!("a crate label: {other:?}"),
            }
            let boost = hand["boost"].as_i64().unwrap_or_default();
            if boost > 0 {
                self.covered_wins += 1;
                self.boost += boost;
            }
        }
        if outcome["insurance"]["gross"].as_i64() > Some(0) {
            self.insurance_won += 1;
        }
        self.redeemed += u64::from(!outcome["consumed"].is_null());
        let top = outcome["offer"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .max()
            .unwrap_or_else(|| unreachable!("a revealed offer: {outcome}"));
        *self.offers.entry(top).or_default() += 1;
    }

    fn booked(&mut self, multiplier: u64) {
        *self.earned.entry(multiplier).or_default() += 1;
        self.highest = self.highest.max(Some(multiplier));
    }

    fn stream(&mut self, stream: &[Value]) {
        for event in stream {
            match event["kind"].as_str() {
                Some("outcome_determined") => self.outcome(&event["outcome"]),
                Some("accepted") => self.fees += event["fees"].as_i64().unwrap_or_default(),
                Some("game_state") if event["state"]["notice"]["kind"] == "expired" => {
                    self.expired += 1;
                }
                _ => {}
            }
        }
    }

    fn by_multiplier(map: &BTreeMap<u64, u64>) -> Value {
        json!(map
            .iter()
            .map(|(multiplier, count)| json!({"multiplier": multiplier, "count": count}))
            .collect::<Vec<_>>())
    }

    fn assert_matches(&self, figures: &Value) {
        let expected = json!({
            "hands": self.hands,
            "wins": self.wins,
            "losses": self.losses,
            "pushes": self.pushes,
            "naturals": self.naturals,
            "busts": self.busts,
            "doubles": self.doubles,
            "splits": self.splits,
            "insurance": {"taken": self.insurance_taken, "won": self.insurance_won},
            "fees": self.fees,
            "charges": {
                "earned": Self::by_multiplier(&self.earned),
                "redeemed": self.redeemed,
                "expired": self.expired,
                "kept": self.earned.values().sum::<u64>(),
                "highest": self.highest,
            },
            "covered": {"wins": self.covered_wins, "boost": self.boost},
            "offers": Self::by_multiplier(&self.offers),
        });
        for (field, value) in must(expected.as_object().ok_or("an object")) {
            assert_eq!(&figures[field], value, "{field}: {figures}");
        }
    }
}

/// The served offers' action for this hand: split a pair, take insurance on even rounds,
/// double one hand in three, else hit below 17 and stand.
fn choose(server: &TableServer, round: u32) -> (String, Option<String>) {
    let snapshot = server.snapshot();
    let offered = |action: &str| {
        snapshot
            .offers
            .iter()
            .find(|offer| offer.action == action && offer.unavailable.is_none())
            .map(|offer| (offer.action.clone(), offer.target.clone()))
    };
    let insurance = if round.is_multiple_of(2) {
        "insurance"
    } else {
        "no_insurance"
    };
    let total = snapshot
        .game
        .as_ref()
        .and_then(|game| {
            let turn = game["turn"].as_str()?;
            game["hands"]
                .as_array()?
                .iter()
                .find(|hand| hand["id"] == turn)?["total"]
                .as_u64()
        })
        .unwrap_or_default();
    let hit = if total < 17 { "hit" } else { "stand" };
    let double = round.is_multiple_of(3).then_some("double");
    [
        Some(insurance),
        Some("no_insurance"),
        Some("split"),
        double,
        Some(hit),
        Some("stand"),
    ]
    .into_iter()
    .flatten()
    .find_map(offered)
    .unwrap_or_else(|| unreachable!("an offer: {:?}", snapshot.offers))
}

fn play_hand(
    server: &mut TableServer,
    round: u32,
    tally: &mut Tally,
    clock: &ScriptedClock,
) -> Vec<Value> {
    let mut stream = Vec::new();
    run(
        server,
        Command::Place {
            target: "hand-1.main".into(),
            chips: 1,
        },
        &mut stream,
        clock,
    );
    run(
        server,
        Command::Commit { quote_id: None },
        &mut stream,
        clock,
    );
    let mut decisions = 0;
    while !server.snapshot().offers.is_empty() {
        let (action, target) = choose(server, round);
        match action.as_str() {
            "double" => tally.doubles += 1,
            "split" => tally.splits += 1,
            "insurance" => tally.insurance_taken += 1,
            _ => {}
        }
        decisions += 1;
        assert!(decisions < 20, "a bounded hand");
        let revision = server.snapshot().offers_revision.unwrap_or_default();
        let intent = server.snapshot().intent.unwrap_or_default();
        run(
            server,
            Command::Decide(DecideArgs {
                action,
                target,
                intent,
                revision,
                request: must(RequestId::parse(&format!("r{round}-{decisions}"))),
            }),
            &mut stream,
            clock,
        );
    }
    stream
}

fn booked_since(journal: &JournalHandle, records: usize, tally: &mut Tally) {
    for envelope in journal.envelopes_since(records) {
        if let EconomicEvent::CarryBooked(carry) = envelope.event {
            tally.booked(u64::from(carry.carry.multiplier.0));
        }
    }
}

fn statistics(server: &mut TableServer, clock: &ScriptedClock) -> Value {
    let reply = run(
        server,
        Command::Statistics { window: 500 },
        &mut Vec::new(),
        clock,
    );
    reply["ok"]["statistics"].clone()
}

/// Nothing in `statistics` carries the next hand's offer: the only offers are those of
/// revealed outcomes, each exactly as its `outcome_determined` showed it.
fn assert_no_pending_offer(figures: &Value, revealed: &[Value]) {
    let history = figures["history"].as_array().cloned().unwrap_or_default();
    let mut shown: Vec<Value> = history
        .iter()
        .map(|outcome| outcome["offer"].clone())
        .collect();
    shown.reverse();
    assert_eq!(shown, revealed, "history offers are the revealed ones");
    let mut without_history = figures.clone();
    without_history["history"] = Value::Null;
    let text = without_history.to_string();
    for key in ["\"offer\"", "\"quotes\"", "\"round_offer\"", "\"pending\""] {
        assert!(!text.contains(key), "{key} in statistics: {text}");
    }
}

#[test]
fn one_thousand_seeded_hands_count_as_a_fold_of_the_public_stream() {
    let mut paths = [0_u64; 6];
    for seed_number in 0..20_u64 {
        let mut seed = [0x11; 32];
        seed[..8].copy_from_slice(&seed_number.to_be_bytes());
        let (mut server, journal, clock) = open(seed);
        let mut tally = Tally::default();
        let mut revealed = Vec::new();
        for round in 0..50 {
            let records = journal.envelopes().len();
            let stream = play_hand(&mut server, round, &mut tally, &clock);
            tally.stream(&stream);
            booked_since(&journal, records, &mut tally);
            revealed.extend(
                stream
                    .iter()
                    .filter(|event| event["kind"] == "outcome_determined")
                    .map(|event| event["outcome"]["offer"].clone()),
            );
        }
        let figures = statistics(&mut server, &clock);
        assert_eq!(figures["rounds"], 50, "{figures}");
        // The shell's drawer frame counts the window by `spins` (S6's `StatisticsView`).
        assert_eq!(figures["spins"], 50, "{figures}");
        tally.assert_matches(&figures);
        assert_no_pending_offer(&figures, &revealed);
        for (index, count) in [
            tally.doubles,
            tally.splits,
            tally.insurance_won,
            tally.naturals,
            tally.covered_wins,
            tally.redeemed,
        ]
        .into_iter()
        .enumerate()
        {
            paths[index] += count;
        }
    }
    assert!(
        paths.iter().all(|count| *count > 0),
        "every path is exercised: {paths:?}"
    );
}

#[test]
fn a_kept_charge_that_runs_out_at_the_daily_close_is_counted_expired_once() {
    for seed_number in 0..40_u64 {
        let mut seed = [0x22; 32];
        seed[..8].copy_from_slice(&seed_number.to_be_bytes());
        let (mut server, journal, clock) = open(seed);
        let mut tally = Tally::default();
        let records = journal.envelopes().len();
        let mut stream = play_hand(&mut server, 1, &mut tally, &clock);
        booked_since(&journal, records, &mut tally);
        if tally.earned.is_empty() {
            continue;
        }
        // Eight daily closes: the charge's life (seven) runs out; the account read emits them.
        clock.advance(8 * 86_400);
        stream.extend(
            [
                Command::Account,
                Command::SelectChip { value: MAIN },
                Command::SelectChip { value: MAIN },
            ]
            .into_iter()
            .flat_map(|command| {
                let mut events = Vec::new();
                run(&mut server, command, &mut events, &clock);
                events
            }),
        );
        tally.stream(&stream);
        assert_eq!(tally.expired, 1, "one notice: {}", json!(stream));
        let figures = statistics(&mut server, &clock);
        assert_eq!(figures["charges"]["expired"], 1, "{figures}");
        assert_eq!(figures["charges"]["redeemed"], 0, "{figures}");
        assert!(
            server
                .snapshot()
                .game
                .as_ref()
                .is_some_and(|game| game["carry"].is_null()),
            "the keeper is empty"
        );
        return;
    }
    unreachable!("no seed earned a charge in its first hand");
}

/// LJ-24 (Codex 463d3036 B1): an expiry counts when its `expired` notice is public, once. A
/// refused edit after the close publishes nothing, so the statistics still count none; the
/// next accepted edit tells it, and counts it; nothing counts it again.
#[test]
fn an_expiry_counts_when_its_notice_is_published_never_at_a_refused_edit() {
    for seed_number in 0..40_u64 {
        let mut seed = [0x22; 32];
        seed[..8].copy_from_slice(&seed_number.to_be_bytes());
        let (mut server, journal, clock) = open(seed);
        let mut tally = Tally::default();
        let records = journal.envelopes().len();
        let mut stream = play_hand(&mut server, 1, &mut tally, &clock);
        booked_since(&journal, records, &mut tally);
        if tally.earned.is_empty() {
            continue;
        }
        clock.advance(8 * 86_400);
        let refused = server
            .execute("statistics", Command::SelectChip { value: 123 })
            .to_json();
        assert!(refused["refused"].is_object(), "{refused}");
        stream.extend(refused["events"].as_array().into_iter().flatten().cloned());
        let mut told = Tally::default();
        told.stream(&stream);
        assert_eq!(told.expired, 0, "the refusal tells nothing: {refused}");
        let figures = statistics(&mut server, &clock);
        assert_eq!(figures["charges"]["expired"], 0, "{figures}");
        for expected in [1, 1] {
            run(
                &mut server,
                Command::SelectChip { value: MAIN },
                &mut stream,
                &clock,
            );
            let mut told = Tally::default();
            told.stream(&stream);
            assert_eq!(told.expired, 1, "told once: {}", json!(stream));
            let figures = statistics(&mut server, &clock);
            assert_eq!(figures["charges"]["expired"], expected, "{figures}");
        }
        return;
    }
    unreachable!("no seed earned a charge in its first hand");
}
