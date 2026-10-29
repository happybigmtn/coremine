//! DC-19 (review codex-4f780cd9 B1), the Lantern Wheel's committed Runs at the Table Server:
//! every Run round's Result stamp counts the bonus stops of that round, never the previous
//! round's, so each ×2/×7 stop lands after the Commit and the next round's slot follows the
//! chain's full reveal. Expected times come from the cadence bands (cadence-bands.json): a
//! first stop of 5.9–8.1 s, 6.327 + 6.134 = 12.461 s per bonus stop, a Run hold of 4.1 s.
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::GameRegistry,
    server::{Command, Identity, ProjectArgs, TableServer},
};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};

const START: UnixTime = UnixTime(1_792_000_000);
const T0: u64 = 1_792_000_000_000;
const STOP: (u64, u64) = (5_900, 8_100);
const CHAIN: u64 = 12_461;
const HOLD: u64 = 4_100;
/// Run length: A2's table-hour room (32,900.00 at the development house) admits 15 rounds of
/// 0.10 on 2, each able to profit up to the 20,000 to 1 cap.
const RUNS: u32 = 15;

struct Table {
    server: TableServer,
    economy: ScriptedClock,
    now: Rc<Cell<u64>>,
}

impl Table {
    /// The development seed of DC-01's skeleton: its ninth round is the first chain.
    fn new() -> Self {
        let economy = ScriptedClock::at(START);
        let ledger = LocalLedger::development(economy.clone(), [0x2a; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let now = Rc::new(Cell::new(T0));
        let clock = Rc::clone(&now);
        let projector = edge_table_server::projection::Projector::spawn(
            ledger.quote_service(),
            edge_table_server::projection::ProjectorConfig::default(),
        )
        .unwrap_or_else(|e| unreachable!("projector: {e}"));
        let server = TableServer::new(
            Box::new(ledger),
            GameRegistry::standard(),
            Identity {
                id: DEVELOPMENT,
                name: "dev".into(),
                label: "human".into(),
            },
            Box::new(economy.clone()),
        )
        .with_projection(projector, 600_000)
        .with_presentation_clock(Box::new(move || clock.get()));
        let mut table = Self {
            server,
            economy,
            now,
        };
        table.call(Command::OpenTable {
            game: "dream-catcher".into(),
        });
        table.call(Command::SelectChip { value: 10 });
        table
    }

    fn call(&mut self, command: Command) -> Value {
        self.server.execute("test", command).to_json()
    }

    fn place_two(&mut self) {
        self.call(Command::Place {
            target: "two".into(),
            chips: 1,
        });
    }

    /// Plays single rounds of 0.10 on 2 until one draws a chain; its outcome.
    fn single_rounds_until_a_chain(&mut self) -> Value {
        for _ in 0..30 {
            self.place_two();
            let reply = self.call(Command::Commit { quote_id: None });
            let events = reply["events"].as_array().cloned().unwrap_or_default();
            let outcome = events
                .iter()
                .find(|e| e["kind"] == "outcome_determined")
                .map_or_else(
                    || unreachable!("no outcome: {reply}"),
                    |e| e["outcome"].clone(),
                );
            self.now.set(self.now.get() + 60_000);
            if spins(&outcome) > 1 {
                // A fresh EDGE hour, so A2's table-hour room admits the Run that follows.
                self.economy.advance(3_600);
                return outcome;
            }
        }
        unreachable!("the seed draws a chain within 30 rounds")
    }

    /// Runs the 0.10 book on 2 for `runs` rounds, ticking at each round's slot; every event.
    fn run(&mut self, runs: u32) -> Vec<Value> {
        self.place_two();
        let reply = self.call(Command::Project(ProjectArgs { runs, book: None }));
        let projection_id = reply["ok"]["projection_id"]
            .as_str()
            .unwrap_or_else(|| unreachable!("no projection: {reply}"))
            .to_owned();
        let started = self.call(Command::Run {
            runs,
            projection_id,
        });
        assert!(started.get("ok").is_some(), "{started}");
        let mut events = Vec::new();
        for _ in 0..20_000 {
            let before = self.server.snapshot().seq;
            self.server.tick();
            let reply = self.call(Command::Events {
                since: Some(before),
            });
            let ticked = reply["events"].as_array().cloned().unwrap_or_default();
            let done = ticked.iter().any(|e| e["kind"] == "run_finished");
            events.extend(ticked);
            if done {
                return events;
            }
            let state = serde_json::to_value(self.server.snapshot()).unwrap_or_default();
            match state["run"]["next_at"].as_u64() {
                Some(next) if next > self.now.get() => self.now.set(next),
                _ => self.now.set(self.now.get() + 100),
            }
        }
        unreachable!("the Run never finished")
    }
}

fn spins(outcome: &Value) -> usize {
    outcome["spins"].as_array().map_or(0, Vec::len)
}

/// One Run round's times: its Commit, its Result stamp, its bonus stops and its next slot.
struct Played {
    stops: usize,
    at: u64,
    reveal_at: u64,
    next_at: u64,
}

fn played(events: &[Value]) -> Vec<Played> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut current: Option<(usize, u64)> = None;
    for e in events {
        match e["kind"].as_str() {
            Some("committed") => at = e["at"].as_u64().unwrap_or_default(),
            Some("outcome_determined") => {
                current = Some((
                    spins(&e["outcome"]),
                    e["reveal_at"].as_u64().unwrap_or_default(),
                ));
            }
            Some("run_round") => {
                let (stops, reveal_at) = current.take().unwrap_or_default();
                out.push(Played {
                    stops,
                    at,
                    reveal_at,
                    next_at: e["next_at"].as_u64().unwrap_or_default(),
                });
            }
            _ => {}
        }
    }
    out
}

/// Every round's first stop lands inside the stop band after its Commit, each later stop one
/// chain term on, and the next round waits for the Result plus the Run's hold; the Run holds
/// a chain followed by a plain round.
fn assert_each_round_keeps_its_own_reveal(rounds: &[Played]) {
    assert!(!rounds.is_empty());
    for (i, round) in rounds.iter().enumerate() {
        let bonus = u64::try_from(round.stops.saturating_sub(1)).unwrap_or_default();
        let offset = round.reveal_at.saturating_sub(round.at);
        let first = offset.checked_sub(bonus * CHAIN);
        assert!(
            first.is_some_and(|first| (STOP.0..=STOP.1).contains(&first)),
            "round {i}: {} stops, Result {offset} ms after the Commit: first stop at {first:?}",
            round.stops
        );
        if i + 1 < rounds.len() {
            assert_eq!(
                round.next_at,
                round.reveal_at + HOLD,
                "round {i}: the next round follows this one's full reveal"
            );
        }
    }
    assert!(
        rounds
            .windows(2)
            .any(|pair| pair[0].stops > 1 && pair[1].stops == 1),
        "the Run plays a chain and then a plain round: {:?}",
        rounds.iter().map(|r| r.stops).collect::<Vec<_>>()
    );
}

#[test]
fn a_fresh_run_times_a_chain_and_the_plain_round_after_it_by_their_own_stops() {
    let mut table = Table::new();
    let events = table.run(RUNS);
    assert_each_round_keeps_its_own_reveal(&played(&events));
}

#[test]
fn a_run_after_a_single_chain_times_its_plain_rounds_without_that_chain() {
    let mut table = Table::new();
    table.single_rounds_until_a_chain();
    let events = table.run(RUNS);
    assert_each_round_keeps_its_own_reveal(&played(&events));
}
