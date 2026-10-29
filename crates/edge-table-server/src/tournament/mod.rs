//! Tournament Mode (spec `.scratch/games-local/tournament/spec.md`, generation T1): timed
//! buy-in tournaments on the casino's games, each on its own throwaway, donated development
//! ledger, scored with the edge added back (ADR TM-0001).
//!
//! One deep module owned by the node and run on the core thread in arrival order. Its
//! interface is small:
//!
//! - [`Tournaments::tick`] moves every instance through its states on the node's clocks:
//!   registration opens on the wall clock, and from the countdown every rule is judged on the
//!   tournament clock τ (monotonic milliseconds since the countdown opened), the horn
//!   included. The node calls it before every request with the request's dequeue time, and a
//!   ticker calls it with nobody connected at [`Tournaments::next_tick`]: the next deadline,
//!   each second of τ while an instance is live, never while the node is idle.
//! - [`Tournaments::register`] and [`Tournaments::unregister`]: the escrow moves, refusals as
//!   values.
//! - [`Tournaments::use_session`] and [`Tournaments::execute`]: the entrant's tournament
//!   session, `<identity>@<tournament-id>`, behind its allowlist and gate.
//! - [`Tournaments::listing`], [`Tournaments::standings`], [`Tournaments::results`] and
//!   [`Tournaments::status`]: reads.
//!
//! Inside: definitions and the schedule ([`definition`]), the sized ledger and the risk
//! measure ([`ledger`]), and the pure scoring functions ([`score`]). Everything a rival could
//! read before a reveal stays in memory until the tournament is final (F20).
pub mod definition;
pub mod ledger;
pub mod score;

use crate::{
    backend::{
        local::{seed_digest, EscrowHandle, LocalLedger, WalletMove},
        BackendRefusal, IdentityId,
    },
    game::GameRegistry,
    limits::Limits,
    protocol::{Budget, EventBody, Rate, Refusal, RiskFigures},
    server::{Command, Identity, Reply, TableServer},
    transcript::{self, Header},
};
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use definition::{Definition, S0};
use ledger::{Sizing, PACE_GAP_MS, T0_AFTER_D};
use rand::{rngs::OsRng, TryRngCore};
use score::{AddBack, SUB};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use std::{
    cell::Cell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

/// Where each tournament's records live, under the state directory.
pub const DIR: &str = "tournaments";

/// Where an instance is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Scheduled,
    Registering,
    Countdown,
    Running,
    Settling,
    Final,
    Cancelled,
    Voided,
}

impl State {
    fn ended(self) -> bool {
        matches!(self, Self::Final | Self::Cancelled | Self::Voided)
    }

    fn live(self) -> bool {
        matches!(self, Self::Countdown | Self::Running | Self::Settling)
    }
}

/// An identity entering a tournament.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entrant {
    #[serde(skip)]
    pub identity: IdentityId,
    pub name: String,
    /// `human` or `agent`, as declared by the host.
    pub label: String,
}

/// The node's wall clock as a function of its monotonic clock, so one injected `Instant`
/// fixes both: Unix milliseconds = `base_unix_ms` + (now − `base`).
#[derive(Clone, Copy, Debug)]
pub struct WallClock {
    pub base: Instant,
    pub base_unix_ms: u64,
}

impl WallClock {
    /// The system's clocks now.
    #[must_use]
    pub fn system() -> Self {
        let base_unix_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
            });
        Self {
            base: Instant::now(),
            base_unix_ms,
        }
    }

    /// Unix milliseconds at `now`.
    #[must_use]
    pub fn ms(&self, now: Instant) -> u64 {
        let since = now.saturating_duration_since(self.base).as_millis();
        self.base_unix_ms + u64::try_from(since).unwrap_or(u64::MAX / 2)
    }
}

/// A source of tournament seeds (the OS by default).
pub type Seeds = Box<dyn FnMut() -> [u8; 32]>;

/// The OS's entropy, as the seed of a tournament ledger (drawn when registration opens).
#[must_use]
pub fn os_seeds() -> Seeds {
    Box::new(|| {
        let mut seed = [0_u8; 32];
        if OsRng.try_fill_bytes(&mut seed).is_err() {
            // No entropy: a fixed seed would be predictable, so make each one distinct and
            // unguessable from the clock at least; the digest is still published first.
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            seed[..16].copy_from_slice(&nanos.to_le_bytes());
        }
        seed
    })
}

/// One settled book's effect on the score, entering the standings at its reveal.
#[derive(Clone, Copy, Debug)]
struct Fold {
    /// The reveal time ρ, in τ.
    at: u64,
    net: i64,
    /// c = ⌊C·10¹⁸⌋.
    c: i128,
}

/// A book the session has open: accepted, not yet credited.
#[derive(Clone, Debug)]
struct OpenBook {
    book_id: String,
    cost: String,
    risk: i64,
    reveal: Option<u64>,
    net: i64,
}

/// One entrant's seat: its tournament session and what the module keeps of it.
struct Seat {
    entrant: Entrant,
    session: String,
    server: TableServer,
    /// A second handle on the entrant's seat, for its add-back credits and balance.
    ledger: LocalLedger,
    addback: AddBack,
    folds: Vec<Fold>,
    open: BTreeMap<u64, OpenBook>,
    /// The risk the gate measured for the commit it let through, frozen at acceptance.
    measured: Option<i64>,
    /// The latest reveal time the session has emitted, in τ.
    last_reveal: Option<u64>,
    commits: u64,
    /// Each caller's last tournament time, for the standings changes on its replies.
    cursors: BTreeMap<String, u64>,
}

impl Seat {
    /// The exact score at τ: (S0 + Σ net)·10¹⁸ + Σ c over the books revealed by τ.
    fn score(&self, tau: u64) -> i128 {
        self.folds
            .iter()
            .filter(|fold| fold.at <= tau)
            .fold(i128::from(S0) * SUB, |score, fold| {
                score + i128::from(fold.net) * SUB + fold.c
            })
    }

    /// Σ c over the books revealed by τ.
    fn added_back(&self, tau: u64) -> i128 {
        self.folds
            .iter()
            .filter(|fold| fold.at <= tau)
            .map(|fold| fold.c)
            .sum()
    }

    fn open_risk(&self) -> i64 {
        self.open.values().map(|book| book.risk).sum()
    }
}

/// A countdown, running or settling tournament.
struct Play {
    /// τ = 0: the countdown opened, at the scheduled start S.
    anchor: Instant,
    t0: u64,
    horn: u64,
    clock: ScriptedClock,
    day: i64,
    ledger: LocalLedger,
    sizing: Sizing,
    /// The presentation clock every seat stamps reveals on: S + τ.
    presentation: Rc<Cell<u64>>,
    seats: Vec<Seat>,
}

impl Play {
    fn tau(&self, now: Instant) -> u64 {
        u64::try_from(now.saturating_duration_since(self.anchor).as_millis()).unwrap_or(u64::MAX)
    }

    /// Sets the seats' clocks to τ: the presentation clock at S + τ and the economic clock
    /// at D + 60 s plus the whole seconds since T0.
    fn at(&self, slot: u64, tau: u64) {
        self.presentation.set(slot + tau);
        let after = i64::try_from(tau.saturating_sub(self.t0) / 1_000).unwrap_or(0);
        self.clock
            .set(UnixTime(self.day + T0_AFTER_D + after).max(self.clock_now()));
    }

    fn clock_now(&self) -> UnixTime {
        use craps_terminal::economy::clock::Clock as _;
        self.clock.now()
    }

    fn settled(&self, tau: u64) -> bool {
        tau >= self.horn
            && self.seats.iter().all(|seat| {
                seat.open.is_empty() && seat.last_reveal.is_none_or(|reveal| reveal <= tau)
            })
    }
}

/// One tournament.
struct Instance {
    id: String,
    definition: Definition,
    /// The scheduled start S, Unix ms.
    slot: u64,
    state: State,
    seed: [u8; 32],
    digest: String,
    entrants: Vec<Entrant>,
    play: Option<Play>,
    /// The final (or cancelled) results.
    results: Option<Value>,
    /// The tournament's transcript, in memory until final.
    transcript: Vec<Value>,
    /// Why it was cancelled or voided.
    reason: Option<String>,
}

impl Instance {
    fn pool(&self) -> i64 {
        self.definition.buy_in * i64::try_from(self.entrants.len()).unwrap_or(i64::MAX)
    }

    fn entered(&self, identity: IdentityId) -> bool {
        self.entrants.iter().any(|e| e.identity == identity)
    }

    fn tau(&self, now: Instant) -> Option<u64> {
        self.play.as_ref().map(|play| play.tau(now))
    }

    /// Every entrant's exact score at τ, in registration order (S0 before the start).
    fn scores(&self, tau: u64) -> Vec<i128> {
        match &self.play {
            Some(play) => play.seats.iter().map(|seat| seat.score(tau)).collect(),
            None => vec![i128::from(S0) * SUB; self.entrants.len()],
        }
    }
}

/// The amount in points or CMLOC, written with two decimals.
fn hundredths(atomic: i64) -> String {
    let sign = if atomic < 0 { "-" } else { "" };
    let atomic = atomic.unsigned_abs();
    format!("{sign}{}.{:02}", atomic / 100, atomic % 100)
}

/// ⌊score / 10¹⁸⌋ atomic.
fn floor_atomic(sub: i128) -> i64 {
    i64::try_from(sub.div_euclid(SUB)).unwrap_or(i64::MAX)
}

fn refusal(rule: &str, reason: impl Into<String>) -> Refusal {
    Refusal::new(rule, reason, None)
}

fn not_found(id: &str) -> Refusal {
    refusal(
        "tournament_closed",
        format!("There is no tournament {id} open for registration"),
    )
}

/// What every command of a tournament session may do (F38): `Ok` for the allowlist, the
/// named refusal otherwise.
fn allowlist(command: &Command) -> Result<(), Refusal> {
    match command {
        Command::ListTables
        | Command::OpenTable { .. }
        | Command::State
        | Command::Events { .. }
        | Command::Account
        | Command::SelectChip { .. }
        | Command::Place { .. }
        | Command::PlaceNeighbours { .. }
        | Command::Remove { .. }
        | Command::Undo
        | Command::Clear
        | Command::Rebet
        | Command::Double
        | Command::Quote
        | Command::QuoteTarget { .. }
        | Command::Commit { .. } => Ok(()),
        Command::Deposit { .. } | Command::Withdraw { .. } | Command::Claim => Err(refusal(
            "tournament_account",
            "Not available in tournaments: points stay at the table, and only the edge \
             add-back moves them outside play",
        )),
        Command::SetRate { .. } => Err(refusal(
            "tournament_rate",
            "Turbo · tournament pace: every tournament table plays at Turbo",
        )),
        Command::Run { .. }
        | Command::PauseRun
        | Command::ResumeRun
        | Command::FinishRun
        | Command::StopRun
        | Command::RunStep { .. } => Err(refusal(
            "tournament_runs",
            "Not available in tournaments: committed Runs and Ultra are refused",
        )),
        _ => Err(refusal(
            "tournament_command",
            "Not available in tournaments",
        )),
    }
}

/// `m:ss` of a number of milliseconds, rounded up to the second.
fn clock_text(ms: u64) -> String {
    let seconds = ms.div_ceil(1_000);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn sha256_hex(bytes: &[u8]) -> String {
    crate::hex(&Sha256::digest(bytes))
}

/// What the module was given to run.
pub struct Config {
    /// The state directory (`tournaments.json` and `tournaments/<id>/`).
    pub dir: PathBuf,
    pub definitions: Vec<Definition>,
    /// Definitions refused at load, with their reasons.
    pub errors: Vec<String>,
    /// The casino ledger's wallets, where buy-ins, prizes and refunds move.
    pub escrow: EscrowHandle,
    pub wall: WallClock,
    pub seeds: Seeds,
}

impl Config {
    /// The definitions in `dir` (the shipped default without a file), the escrow on the
    /// casino ledger's wallets, the system's clocks and OS seeds.
    #[must_use]
    pub fn load(dir: &Path, escrow: EscrowHandle) -> Self {
        let (definitions, errors) = definition::load(dir);
        Self {
            dir: dir.to_path_buf(),
            definitions,
            errors,
            escrow,
            wall: WallClock::system(),
            seeds: os_seeds(),
        }
    }
}

/// Every tournament of one Table Server.
pub struct Tournaments {
    dir: PathBuf,
    definitions: Vec<Definition>,
    errors: Vec<String>,
    escrow: EscrowHandle,
    wall: WallClock,
    seeds: Seeds,
    instances: Vec<Instance>,
    /// Tournament sessions' own command-rate buckets (F40).
    limits: Limits,
    /// The node-wide sequence of tournament transcript lines.
    sequence: u64,
    /// The last failure writing a record, for `/status`.
    write_error: Option<String>,
    /// Invariants that failed: escrow reconciliations, failed module-made economy calls and
    /// stack = score (F22; TM-02 turns these into voids), for `/status`.
    faults: Vec<String>,
}

impl Tournaments {
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            dir: config.dir,
            definitions: config.definitions,
            errors: config.errors,
            escrow: config.escrow,
            wall: config.wall,
            seeds: config.seeds,
            instances: Vec::new(),
            limits: Limits::default(),
            sequence: 0,
            write_error: None,
            faults: Vec::new(),
        }
    }

    /// Reconciles instance `index`'s escrow with its entrants after an event: N buy-ins while
    /// it holds them, zero once it has paid out or refunded (Q20). A mismatch is recorded.
    fn reconcile(&mut self, index: usize) -> bool {
        let instance = &self.instances[index];
        let held = if instance.state.ended() {
            0
        } else {
            instance.pool()
        };
        let escrow = self.escrow.escrow(&instance.id);
        if escrow == held {
            return true;
        }
        let fault = format!(
            "{}: the escrow holds {escrow}, not {held} ({:?})",
            instance.id, instance.state
        );
        self.faults.push(fault);
        false
    }

    /// Checks stack = score on seat `at` at τ when it has no unrevealed book (spec
    /// "Identity", F22). A mismatch, or a balance the economy cannot report, is recorded.
    fn check_stack(&mut self, index: usize, at: usize, tau: u64) {
        let instance = &self.instances[index];
        let Some(seat) = instance.play.as_ref().map(|play| &play.seats[at]) else {
            return;
        };
        if !seat.open.is_empty() || seat.last_reveal.is_some_and(|reveal| reveal > tau) {
            return;
        }
        let fault = match seat.ledger.spendable(seat.entrant.identity) {
            Ok(spendable) => {
                score::stack_fault(spendable, seat.addback.remainder(), seat.score(tau))
            }
            Err(error) => Some(format!(
                "the spendable balance could not be read: {error:?}"
            )),
        };
        if let Some(fault) = fault {
            let fault = format!("{}: seat {at} at τ {tau}: {fault}", instance.id);
            self.faults.push(fault);
        }
    }

    /// Unix milliseconds at `now`.
    #[must_use]
    pub fn wall_ms(&self, now: Instant) -> u64 {
        self.wall.ms(now)
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.instances.iter().position(|i| i.id == id)
    }

    fn log(&mut self, index: usize, mut line: Value) {
        self.sequence += 1;
        line["seq"] = json!(self.sequence);
        if let Some(instance) = self.instances.get_mut(index) {
            instance.transcript.push(line);
        }
    }

    /// Moves every instance as far as `now` allows: opens registration for each definition's
    /// current slot, then starts, cancels, runs, sounds the horn and finalizes in order.
    /// Returns whether anything changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let wall = self.wall.ms(now);
        let mut changed = false;
        let slots: Vec<(Definition, u64)> = self
            .definitions
            .iter()
            .filter_map(|d| d.open_slot(wall).map(|slot| (d.clone(), slot)))
            .collect();
        for (definition, slot) in slots {
            let id = definition::instance_id(&definition.id, slot);
            if self.find(&id).is_none() {
                let seed = (self.seeds)();
                self.instances.push(Instance {
                    digest: seed_digest(&seed),
                    seed,
                    id,
                    definition,
                    slot,
                    state: State::Registering,
                    entrants: Vec::new(),
                    play: None,
                    results: None,
                    transcript: Vec::new(),
                    reason: None,
                });
                changed = true;
            }
        }
        let mut index = 0;
        while index < self.instances.len() {
            changed |= self.advance(index, now, wall);
            if self.instances[index].state == State::Cancelled
                && self.instances[index].entrants.is_empty()
            {
                // An instance nobody entered leaves no record.
                let id = self.instances.remove(index).id;
                let _ = std::fs::remove_dir_all(self.dir.join(DIR).join(id));
                continue;
            }
            index += 1;
        }
        changed
    }

    /// When [`Self::tick`] next has work, on or after `now` (`now` itself when something is
    /// already due); `None` with no definitions. The runtime's ticker sleeps until then, so
    /// an idle node does not wake: a registering instance's next transition is its scheduled
    /// start S, and the next registration opens on its definition's schedule. A countdown,
    /// running or settling instance is ticked on each whole second of τ (T0 and the horn
    /// are whole seconds), so the horn's actions run and prizes are paid with nobody
    /// connected, and consecutive ticks stay within the spec's 2 s stall bound (F21).
    #[must_use]
    pub fn next_tick(&self, now: Instant) -> Option<Instant> {
        let wall = self.wall.ms(now);
        let at_wall = |ms: u64| {
            self.wall.base + Duration::from_millis(ms.saturating_sub(self.wall.base_unix_ms))
        };
        let opens = self.definitions.iter().map(|definition| {
            let due = definition.open_slot(wall).is_some_and(|slot| {
                self.find(&definition::instance_id(&definition.id, slot))
                    .is_none()
            });
            if due {
                now
            } else {
                at_wall(definition.scheduled_slot(wall) - definition.lead_minutes * 60_000)
            }
        });
        let moves =
            self.instances
                .iter()
                .filter_map(|instance| match (instance.state, &instance.play) {
                    (State::Registering, _) => Some(at_wall(instance.slot)),
                    (state, Some(play)) if state.live() => {
                        let second = (play.tau(now) / 1_000 + 1) * 1_000;
                        Some(play.anchor + Duration::from_millis(second))
                    }
                    _ => None,
                });
        opens.chain(moves).min().map(|at| at.max(now))
    }

    /// One instance's transitions due by `now`, in order.
    fn advance(&mut self, index: usize, now: Instant, wall: u64) -> bool {
        let mut changed = false;
        loop {
            let instance = &self.instances[index];
            let tau = instance.tau(now);
            let next = match (instance.state, tau, &instance.play) {
                (State::Registering, _, _) if wall >= instance.slot => {
                    self.start(index, now, wall);
                    true
                }
                (State::Countdown, Some(tau), Some(play)) if tau >= play.t0 => {
                    self.enter(index, State::Running, play.t0);
                    true
                }
                (State::Running, Some(tau), Some(play)) if tau >= play.horn => {
                    // The horn: an ordered event at H, before any command dequeued at or
                    // after it.
                    self.enter(index, State::Settling, play.horn);
                    true
                }
                (State::Settling, Some(tau), Some(play)) if play.settled(tau) => {
                    let at = play
                        .seats
                        .iter()
                        .filter_map(|seat| seat.last_reveal)
                        .max()
                        .unwrap_or(play.horn)
                        .max(play.horn);
                    let seats = play.seats.len();
                    for seat in 0..seats {
                        self.check_stack(index, seat, at);
                    }
                    self.finalize(index, at);
                    true
                }
                _ => false,
            };
            if !next {
                return changed;
            }
            changed = true;
        }
    }

    fn enter(&mut self, index: usize, state: State, tau: u64) {
        self.instances[index].state = state;
        self.log(index, json!({"tau": tau, "tick": state}));
    }

    /// The scheduled start S: cancel with refunds below `n_min`, otherwise build the sized
    /// ledger, seat everyone, freeze the payout and open the countdown.
    fn start(&mut self, index: usize, now: Instant, wall: u64) {
        let instance = &self.instances[index];
        let n = instance.entrants.len();
        if n == 0 {
            self.instances[index].state = State::Cancelled;
            return;
        }
        if n < instance.definition.n_min {
            let reason = format!(
                "cancelled: {n} entered, fewer than the {} it needs",
                instance.definition.n_min
            );
            self.end_unplayed(index, State::Cancelled, &reason);
            return;
        }
        let definition = instance.definition.clone();
        let identities: Vec<IdentityId> = instance.entrants.iter().map(|e| e.identity).collect();
        let built = ledger::build(
            instance.seed,
            instance.slot,
            &identities,
            &definition.games(),
            definition.sigma_max,
            definition.duration_s * 1_000,
            definition.s0,
        );
        let built = match built {
            Ok(built) => built,
            Err(error) => {
                let reason = format!("voided: the tournament ledger could not open ({error})");
                self.end_unplayed(index, State::Voided, &reason);
                return;
            }
        };
        let anchor = now
            .checked_sub(Duration::from_millis(wall.saturating_sub(instance.slot)))
            .unwrap_or(now);
        let presentation = Rc::new(Cell::new(instance.slot));
        let seats = instance
            .entrants
            .iter()
            .zip(built.seats)
            .map(|(entrant, seat)| {
                let session = format!("{}@{}", entrant.name, instance.id);
                let clock = Rc::clone(&presentation);
                let module = seat.sibling();
                let server = TableServer::new(
                    Box::new(seat),
                    GameRegistry::standard(),
                    Identity {
                        id: entrant.identity,
                        name: session.clone(),
                        label: entrant.label.clone(),
                    },
                    Box::new(built.clock.clone()),
                )
                .with_presentation_clock(Box::new(move || clock.get()))
                .with_rate(Rate::Turbo);
                Seat {
                    entrant: entrant.clone(),
                    session,
                    server,
                    ledger: module,
                    addback: AddBack::default(),
                    folds: Vec::new(),
                    open: BTreeMap::new(),
                    measured: None,
                    last_reveal: None,
                    commits: 0,
                    cursors: BTreeMap::new(),
                }
            })
            .collect();
        let countdown = definition.countdown_s * 1_000;
        let play = Play {
            anchor,
            t0: countdown,
            horn: countdown + definition.duration_s * 1_000,
            clock: built.clock,
            day: built.day,
            ledger: built.ledger,
            sizing: built.sizing,
            presentation,
            seats,
        };
        let instance = &mut self.instances[index];
        instance.play = Some(play);
        instance.state = State::Countdown;
        self.log(index, json!({"tau": 0, "tick": State::Countdown}));
        self.reconcile(index);
        self.write_started(index);
    }

    /// Refunds every buy-in in full and ends an instance that never played.
    fn end_unplayed(&mut self, index: usize, state: State, reason: &str) {
        let refunds = self.refund_all(index);
        let instance = &mut self.instances[index];
        instance.state = state;
        instance.reason = Some(reason.to_owned());
        let results = json!({
            "tournament": instance.id,
            "state": state,
            "reason": reason,
            "entrants": instance.entrants.len(),
            "buy_in": instance.definition.buy_in,
            "pool": instance.pool(),
            "refunds": refunds,
            "seed": crate::hex(&instance.seed),
            "seed_digest": instance.digest,
            "escrow": self.escrow.escrow(&instance.id),
        });
        instance.results = Some(results);
        self.log(index, json!({"tick": state, "reason": reason}));
        self.reconcile(index);
        self.write_final(index);
    }

    fn refund_all(&mut self, index: usize) -> Vec<Value> {
        let instance = &self.instances[index];
        instance
            .entrants
            .iter()
            .map(|entrant| {
                let paid = self.escrow.transfer(
                    entrant.identity,
                    WalletMove::Refund,
                    instance.definition.buy_in,
                    &instance.id,
                );
                json!({
                    "name": entrant.name,
                    "amount": instance.definition.buy_in,
                    "wallet": paid.ok(),
                })
            })
            .collect()
    }

    /// The standings are final at τ = `at`: pay the pool by rank (ties split), publish the
    /// seed, write the records and let the sessions go.
    fn finalize(&mut self, index: usize, at: u64) {
        let rows = self.rows(index, at);
        let instance = &self.instances[index];
        let ranked = score::rank(&instance.scores(at));
        let prizes = score::prizes(&ranked, &score::winner_takes_pool(instance.pool()));
        let mut paid = Vec::new();
        for (entrant, prize) in instance.entrants.iter().zip(&prizes) {
            if *prize > 0 {
                let wallet = self
                    .escrow
                    .transfer(entrant.identity, WalletMove::Prize, *prize, &instance.id)
                    .ok();
                paid.push(json!({"name": entrant.name, "prize": prize, "wallet": wallet}));
            }
        }
        let escrow = self.escrow.escrow(&instance.id);
        let results = json!({
            "tournament": instance.id,
            "state": State::Final,
            "entrants": instance.entrants.len(),
            "buy_in": instance.definition.buy_in,
            "pool": instance.pool(),
            "final_at": at,
            "rows": rows,
            "prizes": paid,
            "seed": crate::hex(&instance.seed),
            "seed_digest": instance.digest,
            "escrow": escrow,
            "conserved": escrow == 0,
        });
        let instance = &mut self.instances[index];
        instance.state = State::Final;
        instance.results = Some(results);
        self.log(index, json!({"tau": at, "tick": State::Final}));
        self.reconcile(index);
        self.write_final(index);
        // A final tournament's sessions leave memory once its records are written.
        self.instances[index].play = None;
    }

    /// The standings rows at τ, best first.
    fn rows(&self, index: usize, tau: u64) -> Vec<Value> {
        let instance = &self.instances[index];
        let scores = instance.scores(tau);
        let ranked = score::rank(&scores);
        let prizes = score::prizes(&ranked, &score::winner_takes_pool(instance.pool()));
        let n = instance.entrants.len();
        ranked
            .iter()
            .map(|r| {
                let entrant = &instance.entrants[r.index];
                let added = instance
                    .play
                    .as_ref()
                    .map_or(0, |play| play.seats[r.index].added_back(tau));
                json!({
                    "place": r.place,
                    "tied": r.tied,
                    "name": entrant.name,
                    "label": entrant.label,
                    "score": floor_atomic(scores[r.index]),
                    "score_text": format!("{} pts", hundredths(floor_atomic(scores[r.index]))),
                    "score_exact": scores[r.index].to_string(),
                    "edge_added_back": floor_atomic(added),
                    "percentile_tenths": score::percentile_tenths(r.place, r.tied, n),
                    "projected_payout": prizes[r.index],
                })
            })
            .collect()
    }

    // ----- registration -----

    /// Pays `who`'s buy-in into tournament `id`'s escrow.
    ///
    /// # Errors
    /// `tournament_closed`, `tournament_registered`, `tournament_label`, `tournament_full`,
    /// `tournament_overlap` or `wallet_balance` (with the wallet's room).
    pub fn register(&mut self, who: &Entrant, id: &str) -> Result<Value, Refusal> {
        let index = self.find(id).ok_or_else(|| not_found(id))?;
        let instance = &self.instances[index];
        if instance.state != State::Registering {
            return Err(refusal(
                "tournament_closed",
                format!(
                    "Registration for {id} has closed: it is {:?}",
                    instance.state
                )
                .to_lowercase(),
            ));
        }
        if instance.entered(who.identity) {
            return Err(refusal(
                "tournament_registered",
                format!("You are already entered in {id}: one entry per tournament"),
            ));
        }
        if !instance.definition.label.admits(&who.label) {
            return Err(refusal(
                "tournament_label",
                format!(
                    "{} is for {:?} entrants only (labels are declared by the host)",
                    instance.definition.name, instance.definition.label
                )
                .to_lowercase(),
            ));
        }
        if instance.entrants.len() >= instance.definition.n_max {
            let mut full = refusal(
                "tournament_full",
                format!("{id} is full: {} entrants", instance.definition.n_max),
            );
            full.live_limit = Some(0);
            return Err(full);
        }
        let (from, to) = instance.definition.span(instance.slot);
        if let Some(other) = self.instances.iter().find(|other| {
            other.id != id && !other.state.ended() && other.entered(who.identity) && {
                let (a, b) = other.definition.span(other.slot);
                a < to && from < b
            }
        }) {
            return Err(refusal(
                "tournament_overlap",
                format!(
                    "You are entered in {}, whose window overlaps {id}: one tournament at a time",
                    other.id
                ),
            ));
        }
        let buy_in = instance.definition.buy_in;
        let wallet = self
            .escrow
            .transfer(who.identity, WalletMove::BuyIn, buy_in, id)
            .map_err(
                |BackendRefusal {
                     reason,
                     rule,
                     live_limit,
                 }| { Refusal::new(&rule, reason, live_limit) },
            )?;
        let instance = &mut self.instances[index];
        instance.entrants.push(who.clone());
        let (entrants, pool) = (instance.entrants.len(), instance.pool());
        self.log(index, json!({"register": who.name}));
        self.write_registration(index);
        self.reconcile(index);
        Ok(json!({"registered": {
            "tournament": id,
            "buy_in": buy_in,
            "entrants": entrants,
            "pool": pool,
            "wallet": wallet,
            "escrow": self.escrow.escrow(id),
        }}))
    }

    /// Takes `who`'s buy-in back in full before the start.
    ///
    /// # Errors
    /// `tournament_not_registered`, or `tournament_closed` once it has started.
    pub fn unregister(&mut self, who: &Entrant, id: &str) -> Result<Value, Refusal> {
        let index = self.find(id).ok_or_else(|| not_found(id))?;
        let instance = &self.instances[index];
        if !instance.entered(who.identity) {
            return Err(refusal(
                "tournament_not_registered",
                format!("You are not entered in {id}"),
            ));
        }
        if instance.state != State::Registering {
            return Err(refusal(
                "tournament_closed",
                format!("{id} has started: its buy-ins are the prize pool"),
            ));
        }
        let buy_in = instance.definition.buy_in;
        let wallet = self
            .escrow
            .transfer(who.identity, WalletMove::Refund, buy_in, id)
            .map_err(
                |BackendRefusal {
                     reason,
                     rule,
                     live_limit,
                 }| { Refusal::new(&rule, reason, live_limit) },
            )?;
        let instance = &mut self.instances[index];
        instance.entrants.retain(|e| e.identity != who.identity);
        let (entrants, pool) = (instance.entrants.len(), instance.pool());
        self.log(index, json!({"unregister": who.name}));
        self.write_registration(index);
        self.reconcile(index);
        Ok(json!({"unregistered": {
            "tournament": id,
            "refund": buy_in,
            "entrants": entrants,
            "pool": pool,
            "wallet": wallet,
            "escrow": self.escrow.escrow(id),
        }}))
    }

    /// The tournament session `who` takes in `id`: from its countdown until it is final.
    ///
    /// # Errors
    /// `tournament_not_registered`, `tournament_not_started` before the countdown,
    /// `tournament_over` once final (pointing to its results).
    pub fn use_session(&self, who: &Entrant, id: &str) -> Result<String, Refusal> {
        let instance = self
            .find(id)
            .map(|index| &self.instances[index])
            .ok_or_else(|| {
                refusal(
                    "tournament_not_registered",
                    format!("You are not entered in {id}"),
                )
            })?;
        if !instance.entered(who.identity) {
            return Err(refusal(
                "tournament_not_registered",
                format!("You are not entered in {id}"),
            ));
        }
        match instance.state {
            State::Registering | State::Scheduled => Err(refusal(
                "tournament_not_started",
                format!("Your seat in {id} opens at its countdown"),
            )),
            State::Final | State::Cancelled | State::Voided => Err(Self::over(id)),
            State::Countdown | State::Running | State::Settling => Ok(format!("{}@{id}", who.name)),
        }
    }

    fn over(id: &str) -> Refusal {
        refusal(
            "tournament_over",
            format!("{id} is over: read its results with results({{tournament: \"{id}\"}})"),
        )
    }

    /// The refusal for a command routed to a tournament session that has left memory.
    #[must_use]
    pub fn session_over(session: &str) -> Refusal {
        Self::over(session.split_once('@').map_or(session, |(_, id)| id))
    }

    /// Whether `session` names a live tournament session of `identity`.
    #[must_use]
    pub fn owns(&self, identity: IdentityId, session: &str) -> bool {
        self.seat(session).is_some_and(|(index, seat)| {
            self.instances[index]
                .play
                .as_ref()
                .is_some_and(|play| play.seats[seat].entrant.identity == identity)
        })
    }

    /// The instance and seat index of a live tournament session.
    fn seat(&self, session: &str) -> Option<(usize, usize)> {
        let (_, id) = session.split_once('@')?;
        let index = self.find(id)?;
        let play = self.instances[index].play.as_ref()?;
        let seat = play.seats.iter().position(|seat| seat.session == session)?;
        Some((index, seat))
    }

    // ----- the tournament session -----

    /// Answers `caller` on tournament session `session` with `outcome` (a tournament tool's
    /// result), unrecorded, with the tournament view; the outcome back when the session is
    /// not live.
    ///
    /// # Errors
    /// The session is not live: the outcome, to be answered elsewhere.
    pub fn answer(
        &mut self,
        session: &str,
        caller: &str,
        outcome: Result<Value, Refusal>,
        now: Instant,
    ) -> Result<Reply, Result<Value, Refusal>> {
        let Some((index, at)) = self.seat(session) else {
            return Err(outcome);
        };
        let Some(play) = self.instances[index].play.as_mut() else {
            return Err(outcome);
        };
        let tau = play.tau(now);
        let mut reply = play.seats[at].server.answer(caller, outcome);
        reply.tournament = Some(self.view(index, at, caller, tau));
        Ok(reply)
    }

    /// Executes `command` from `actor` (the entrant) on its tournament session `session` at
    /// `now`: the session's own rate bucket, then the allowlist and the gate, then the
    /// session; settled books are credited their add-back, and the reply carries the
    /// tournament view. `None` when the session is not live.
    pub fn execute(
        &mut self,
        session: &str,
        actor: &Identity,
        caller: &str,
        command: Command,
        now: Instant,
    ) -> Option<Reply> {
        let (index, at) = self.seat(session)?;
        let slot = self.instances[index].slot;
        let play = self.instances[index].play.as_ref()?;
        if play.seats[at].entrant.identity != actor.id {
            return None;
        }
        let tau = play.tau(now);
        play.at(slot, tau);
        if let Err(limited) = self.limits.command(actor.id, now) {
            let play = self.instances[index].play.as_mut()?;
            let seat = &mut play.seats[at];
            let mut reply = seat.server.refuse(caller, limited);
            reply.tournament = Some(self.view(index, at, caller, tau));
            return Some(reply);
        }
        let gate = self.gate(index, at, &command, tau);
        let cap = self.instances[index].definition.sigma_max;
        let play = self.instances[index].play.as_mut()?;
        let seat = &mut play.seats[at];
        let emitted = seat.server.events().len();
        let mut reply = if gate.is_none() && command == Command::Account {
            let view = Self::account(seat, cap, tau);
            seat.server.execute_answered(actor, caller, command, view)
        } else {
            seat.server.execute_as(actor, caller, command, gate)
        };
        self.follow(index, at, caller, &mut reply, emitted, slot);
        self.check_stack(index, at, tau);
        let record = self.instances[index]
            .play
            .as_ref()
            .and_then(|play| play.seats[at].server.transcript().last().cloned());
        let presentation = slot + tau;
        self.log(
            index,
            json!({"tau": tau, "presentation_ms": presentation, "session": session, "record": record}),
        );
        reply.tournament = Some(self.view(index, at, caller, tau));
        Some(reply)
    }

    /// The account view of a tournament session (F20): points, spendable, open books at
    /// face, the score and the edge added back at τ, and the risk used and room. No house
    /// band, no capacity, no EDGE.
    fn account(seat: &Seat, cap: i64, tau: u64) -> Result<Value, Refusal> {
        let spendable = seat
            .ledger
            .spendable(seat.entrant.identity)
            .map_err(|error| ledger::refusal(&error))?;
        let open = seat.open_risk();
        let books: Vec<Value> = seat
            .open
            .iter()
            .map(|(intent, book)| json!({"intent": intent, "book_id": book.book_id}))
            .collect();
        let score = seat.score(tau);
        Ok(json!({"account": {
            "unit": {"symbol": crate::backend::local::POINTS, "atomic_per_unit": 100},
            "spendable": spendable,
            "open_books": books,
            "score": floor_atomic(score),
            "score_exact": score.to_string(),
            "edge_added_back": floor_atomic(seat.added_back(tau)),
            "uncredited": seat.addback.remainder().to_string(),
            "risk": {"open": open, "cap": cap, "room": cap - open},
        }}))
    }

    /// The gate (spec "The gate"), for the checks of this slice: 0 the allowlist, 1 not
    /// started, 2 over, 3 pace, 5 excluded games, the books budget, and 8 risk. The first
    /// failing check refuses the whole command.
    fn gate(&mut self, index: usize, at: usize, command: &Command, tau: u64) -> Option<Refusal> {
        if let Err(refused) = allowlist(command) {
            return Some(refused);
        }
        let instance = &self.instances[index];
        let games = instance.definition.games();
        let play = instance.play.as_ref()?;
        let seat = &play.seats[at];
        if let Command::OpenTable { game } = command {
            if !games.contains(game) {
                return Some(refusal(
                    "tournament_excluded",
                    "Not in tournaments yet: only American Roulette plays in this slice",
                ));
            }
        }
        if !matches!(command, Command::Commit { .. }) {
            return None;
        }
        if tau < play.t0 {
            return Some(refusal(
                "tournament_not_started",
                format!(
                    "Starts in {} — compose your first bet",
                    clock_text(play.t0 - tau)
                ),
            ));
        }
        if tau >= play.horn {
            return Some(refusal("tournament_over", "The horn has sounded"));
        }
        if let Some(reveal) = seat.last_reveal {
            let opens = reveal + PACE_GAP_MS;
            if tau < opens {
                let wait = opens - tau;
                return Some(Refusal::new(
                    "tournament_pace",
                    format!(
                        "One round at a time: the next opens 1.5 s after this result ({}.{} s)",
                        wait / 1_000,
                        wait % 1_000 / 100
                    ),
                    Some(0),
                ));
            }
        }
        // No table or no book: the session refuses it as it would anywhere.
        let Ok((game, request, rules)) = seat.server.felt() else {
            return None;
        };
        if !games.contains(&game) {
            return Some(refusal(
                "tournament_excluded",
                "Not in tournaments yet: only American Roulette plays in this slice",
            ));
        }
        if seat.commits >= play.sizing.commits {
            return Some(Refusal::budget(Budget {
                rule: "books_per_tournament".into(),
                used: seat.commits,
                remaining: 0,
                resets_at: None,
            }));
        }
        let cap = instance.definition.sigma_max;
        let open = seat.open_risk();
        // An unpriceable book is the session's to refuse, as a value (F22).
        let Ok(book) = ledger::risk(&play.ledger, &request, rules) else {
            return None;
        };
        if open + book > cap {
            return Some(Self::over_the_cap(
                play, seat, &request, rules, open, book, cap,
            ));
        }
        if let Some(play) = self.instances[index].play.as_mut() {
            play.seats[at].measured = Some(book);
        }
        None
    }

    /// `tournament_risk` (F39): the reason with the figures, the `risk` field, and for a
    /// one-target book the largest stake that fits as `live_limit`.
    fn over_the_cap(
        play: &Play,
        seat: &Seat,
        request: &craps_terminal::economy::quote::types::QuoteRequest,
        rules: &dyn craps_terminal::economy::quote::validate::ValidateBook,
        open: i64,
        book: i64,
        cap: i64,
    ) -> Refusal {
        let room = (cap - open).max(0);
        let quantum = seat
            .server
            .snapshot()
            .table
            .as_ref()
            .map_or(1, |table| table.limits.stake_quantum);
        let live_limit = (request.legs.len() == 1).then(|| {
            let stake = request.legs[0].stake.0;
            ledger::largest_stake(&play.ledger, request, rules, room, quantum, stake).0
        });
        let mut refused = Refusal::new(
            "tournament_risk",
            format!(
                "Risk {} is over the cap of {} (open {} + this book {}); room {}",
                hundredths(open + book),
                hundredths(cap),
                hundredths(open),
                hundredths(book),
                hundredths(room)
            ),
            live_limit,
        );
        refused.risk = Some(Box::new(RiskFigures {
            open,
            book,
            cap,
            room,
        }));
        refused
    }

    /// Follows the events a command emitted: books open at acceptance with their frozen risk,
    /// reveals set the pace gate, and each settled book is credited its add-back, published
    /// as `added_back` after the book's settlement with its reveal time.
    fn follow(
        &mut self,
        index: usize,
        at: usize,
        caller: &str,
        reply: &mut Reply,
        emitted: usize,
        slot: u64,
    ) {
        let id = self.instances[index].id.clone();
        let Some(play) = self.instances[index].play.as_mut() else {
            return;
        };
        let seat = &mut play.seats[at];
        let events: Vec<EventBody> = seat.server.events()[emitted..]
            .iter()
            .map(|event| event.body.clone())
            .collect();
        for body in events {
            match body {
                EventBody::Accepted {
                    intent,
                    book_id,
                    expected_cost,
                    ..
                } => {
                    seat.commits += 1;
                    let risk = seat.measured.take().unwrap_or(0);
                    seat.open.insert(
                        intent,
                        OpenBook {
                            book_id,
                            cost: expected_cost,
                            risk,
                            reveal: None,
                            net: 0,
                        },
                    );
                }
                EventBody::OutcomeDetermined {
                    intent, reveal_at, ..
                } => {
                    let reveal = reveal_at.saturating_sub(slot);
                    seat.last_reveal = Some(seat.last_reveal.map_or(reveal, |r| r.max(reveal)));
                    if let Some(book) = seat.open.get_mut(&intent) {
                        book.reveal = Some(reveal);
                    }
                }
                EventBody::Settled { intent, net, .. } => {
                    if let Some(book) = seat.open.get_mut(&intent) {
                        book.net = net;
                    }
                }
                EventBody::Credited { intent, .. } => {
                    let Some(book) = seat.open.remove(&intent) else {
                        continue;
                    };
                    // Every admitted book is exactly priced; an inexact cost or a failed
                    // economy call is a fault (F22), and the entrant is answered as usual.
                    let identity = seat.entrant.identity;
                    let ledger = &seat.ledger;
                    let score::Credit { c, moved, fault } = seat
                        .addback
                        .credit(&book.cost, |due| ledger.add_back(identity, due));
                    if let Some(fault) = fault {
                        self.faults
                            .push(format!("{id}: seat {at} book {}: {fault}", book.book_id));
                    }
                    let reveal = book.reveal.unwrap_or_default();
                    seat.folds.push(Fold {
                        at: reveal,
                        net: book.net,
                        c,
                    });
                    let balance = seat
                        .ledger
                        .spendable(seat.entrant.identity)
                        .unwrap_or_default();
                    seat.server.follow_up(
                        caller,
                        reply,
                        EventBody::AddedBack {
                            intent,
                            book_id: book.book_id,
                            cost: book.cost,
                            credited: moved,
                            balance,
                            reveal_at: slot + reveal,
                        },
                    );
                }
                EventBody::Refused {
                    intent: Some(intent),
                    ..
                } => {
                    seat.open.remove(&intent);
                    seat.measured = None;
                }
                _ => {}
            }
        }
    }

    /// The tournament view on a reply to `caller` on seat `at`: the clock, your row and the
    /// standings changes revealed since the caller's previous reply.
    fn view(&mut self, index: usize, at: usize, caller: &str, tau: u64) -> Value {
        let since = self.instances[index].play.as_mut().map_or(0, |play| {
            play.seats[at]
                .cursors
                .insert(caller.to_owned(), tau)
                .unwrap_or(0)
        });
        let instance = &self.instances[index];
        let name = &instance.entrants[at].name;
        let rows = self.rows(index, tau);
        let you = rows.iter().find(|row| row["name"] == *name).cloned();
        json!({
            "id": instance.id,
            "state": instance.state,
            "clock": self.clock(index, tau),
            "you": you,
            "changes": self.changes(index, since, tau),
        })
    }

    fn clock(&self, index: usize, tau: u64) -> Value {
        let instance = &self.instances[index];
        match &instance.play {
            Some(play) => json!({
                "tau": tau,
                "t0": play.t0,
                "horn": play.horn,
                "left_ms": play.horn.saturating_sub(tau.max(play.t0)),
                "presentation_ms": instance.slot + tau,
            }),
            None => json!({
                "starts_at": instance.slot,
            }),
        }
    }

    /// Every score change revealed in (`since`, `tau`], in reveal order: the entrant's score
    /// and edge added back after it.
    fn changes(&self, index: usize, since: u64, tau: u64) -> Vec<Value> {
        let instance = &self.instances[index];
        let Some(play) = &instance.play else {
            return Vec::new();
        };
        let mut changes: Vec<(u64, Value)> = play
            .seats
            .iter()
            .flat_map(|seat| {
                seat.folds
                    .iter()
                    .filter(|fold| since < fold.at && fold.at <= tau)
                    .map(|fold| {
                        (
                            fold.at,
                            json!({
                                "at": fold.at,
                                "name": seat.entrant.name,
                                "score": floor_atomic(seat.score(fold.at)),
                                "edge_added_back": floor_atomic(seat.added_back(fold.at)),
                            }),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        changes.sort_by_key(|(at, _)| *at);
        changes.into_iter().map(|(_, change)| change).collect()
    }

    // ----- reads -----

    /// `tournaments`: each definition with its live and next instances, as `who` sees them.
    #[must_use]
    pub fn listing(&self, who: Option<IdentityId>, now: Instant) -> Value {
        let wall = self.wall.ms(now);
        let definitions: Vec<Value> = self
            .definitions
            .iter()
            .map(|definition| {
                let instances: Vec<Value> = self
                    .instances
                    .iter()
                    .filter(|i| i.definition.id == definition.id && !i.state.ended())
                    .map(|i| Self::instance_view(i, who, now))
                    .collect();
                let next = definition.scheduled_slot(wall);
                json!({
                    "definition": definition,
                    "instances": instances,
                    "next": {
                        "id": definition::instance_id(&definition.id, next),
                        "state": State::Scheduled,
                        "registration_opens_at": next - definition.lead_minutes * 60_000,
                        "starts_at": next,
                    },
                })
            })
            .collect();
        json!({
            "now": wall,
            "definitions": definitions,
            "invalid": self.errors,
            "rules": RULES,
        })
    }

    fn instance_view(instance: &Instance, who: Option<IdentityId>, now: Instant) -> Value {
        let games: Vec<Value> = GameRegistry::standard()
            .listings()
            .map(|listing| {
                let available = instance.definition.games().contains(&listing.game);
                json!({
                    "game": listing.game,
                    "name": listing.name,
                    "available": available,
                    "reason": (!available).then_some("Not in tournaments yet"),
                })
            })
            .collect();
        let start = instance.slot;
        let countdown = instance.definition.countdown_s * 1_000;
        json!({
            "id": instance.id,
            "name": instance.definition.name,
            "state": instance.state,
            "registration_opens_at": start - instance.definition.lead_minutes * 60_000,
            "starts_at": start,
            "t0_at": start + countdown,
            "horn_at": start + countdown + instance.definition.duration_s * 1_000,
            "tau": instance.tau(now),
            "buy_in": instance.definition.buy_in,
            "entrants": instance.entrants.len(),
            "n_min": instance.definition.n_min,
            "n_max": instance.definition.n_max,
            "pool": instance.pool(),
            "payout": {
                "places_paid": 1,
                "rule": "the whole pool to first; entrants tied share it, the leftover atomic units one each in registration order",
            },
            "sigma_max": instance.definition.sigma_max,
            "s0": instance.definition.s0,
            "label": instance.definition.label,
            "games": games,
            "seed_digest": instance.digest,
            "registered": who.is_some_and(|id| instance.entered(id)),
            "session": who
                .and_then(|id| instance.entrants.iter().find(|e| e.identity == id))
                .map(|e| format!("{}@{}", e.name, instance.id)),
        })
    }

    /// `standings`: tournament `id` (or the one `who` is in, else the first live one) at
    /// `now`, with the changes revealed after τ = `since`.
    ///
    /// # Errors
    /// No such tournament.
    pub fn standings(
        &self,
        id: Option<&str>,
        who: Option<IdentityId>,
        since: Option<u64>,
        now: Instant,
    ) -> Result<Value, Refusal> {
        let index = match id {
            Some(id) => self.find(id),
            None => self
                .instances
                .iter()
                .position(|i| !i.state.ended() && who.is_some_and(|w| i.entered(w)))
                .or_else(|| self.instances.iter().position(|i| i.state.live())),
        }
        .ok_or_else(|| {
            refusal(
                "tournament_unknown",
                format!("No tournament {}", id.unwrap_or("is running")),
            )
        })?;
        let instance = &self.instances[index];
        if let (Some(results), true) = (&instance.results, instance.state.ended()) {
            return Ok(json!({"standings": results}));
        }
        let tau = instance.tau(now).unwrap_or(0);
        let rows = self.rows(index, tau);
        let you = who
            .and_then(|w| instance.entrants.iter().find(|e| e.identity == w))
            .and_then(|e| {
                rows.iter()
                    .find(|row| row["name"] == e.name.as_str())
                    .cloned()
            });
        Ok(json!({"standings": {
            "tournament": instance.id,
            "state": instance.state,
            "clock": self.clock(index, tau),
            "entrants": instance.entrants.len(),
            "buy_in": instance.definition.buy_in,
            "pool": instance.pool(),
            "rows": rows,
            "you": you,
            "changes": self.changes(index, since.unwrap_or(0), tau),
        }}))
    }

    /// `results`: tournament `id`'s final results and seed, or `who`'s history.
    ///
    /// # Errors
    /// No such tournament, or it is not over yet.
    pub fn results(&self, id: Option<&str>, who: Option<IdentityId>) -> Result<Value, Refusal> {
        if let Some(id) = id {
            let instance = self
                .find(id)
                .map(|index| &self.instances[index])
                .ok_or_else(|| refusal("tournament_unknown", format!("No tournament {id}")))?;
            return instance
                .results
                .clone()
                .map(|results| json!({"results": results}))
                .ok_or_else(|| {
                    refusal(
                        "tournament_not_final",
                        format!(
                            "{id} is not over: its results and seed follow its final standings"
                        ),
                    )
                });
        }
        let history: Vec<Value> = self
            .instances
            .iter()
            .filter(|i| who.is_some_and(|w| i.entered(w)) || i.state.ended())
            .filter_map(|instance| {
                let who = who?;
                let moves: Vec<_> = self
                    .escrow
                    .moves(&instance.id)
                    .into_iter()
                    .filter(|m| m.identity == who.0)
                    .collect();
                if moves.is_empty() {
                    return None;
                }
                let sum = |kind: WalletMove| -> i64 {
                    moves
                        .iter()
                        .filter(|m| m.kind == kind)
                        .map(|m| m.amount)
                        .sum()
                };
                Some(json!({
                    "tournament": instance.id,
                    "state": instance.state,
                    "buy_in": sum(WalletMove::BuyIn),
                    "prize": sum(WalletMove::Prize),
                    "refund": sum(WalletMove::Refund),
                }))
            })
            .collect();
        Ok(json!({"history": history}))
    }

    /// One line per tournament for `/status`: state, entrants and time left, and the
    /// definitions refused at load.
    #[must_use]
    pub fn status(&self, now: Instant) -> Value {
        let lines: Vec<Value> = self
            .instances
            .iter()
            .filter(|i| !i.state.ended())
            .map(|instance| {
                let left = instance
                    .play
                    .as_ref()
                    .map(|play| play.horn.saturating_sub(play.tau(now).max(play.t0)));
                json!({
                    "id": instance.id,
                    "state": instance.state,
                    "entrants": instance.entrants.len(),
                    "left_ms": left,
                    "escrow": self.escrow.escrow(&instance.id),
                })
            })
            .collect();
        json!({
            "tournaments": lines,
            "invalid": self.errors,
            "write_error": self.write_error,
            "faults": self.faults,
        })
    }

    // ----- records -----

    fn record_dir(&self, index: usize) -> PathBuf {
        self.dir.join(DIR).join(&self.instances[index].id)
    }

    fn write(&mut self, index: usize, name: &str, bytes: &[u8]) {
        let dir = self.record_dir(index);
        let written =
            std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(name), bytes));
        if let Err(error) = written {
            self.write_error = Some(format!("{}/{name}: {error}", self.instances[index].id));
        }
    }

    fn write_json(&mut self, index: usize, name: &str, value: &Value) {
        let text = serde_json::to_string_pretty(value).unwrap_or_default() + "\n";
        self.write(index, name, text.as_bytes());
    }

    /// The header: the seed's digest (never the seed), and once started the economic clock,
    /// the donation and `K_T`, so a replay rebuilds the same ledger.
    fn header(&self, index: usize) -> Value {
        let instance = &self.instances[index];
        let mut header = json!({
            "tournament": instance.id,
            "seed_digest": instance.digest,
            "slot": instance.slot,
        });
        if let Some(play) = &instance.play {
            header["transcript"] = json!(Header {
                house_donation: Some(play.sizing.donation),
                ..Header::local(play.day - ledger::GENESIS_BEFORE_D, instance.digest.clone())
            });
            header["economic_clock"] = json!({
                "day": play.day,
                "genesis_offset_s": -ledger::GENESIS_BEFORE_D,
                "first_close_offset_s": ledger::CLOSE_AFTER_D,
                "t0_offset_s": T0_AFTER_D,
            });
            header["house_donation"] = json!(play.sizing.donation);
            header["k"] = json!(play.sizing.k);
            header["k_t"] = json!(play.sizing.k_t);
            header["commits_per_entrant"] = json!(play.sizing.commits);
            header["max_profit"] = json!(play.sizing.max_profit);
        }
        header
    }

    /// At each registration: the definition snapshot, the entrants and the header, none of
    /// which carries a result.
    fn write_registration(&mut self, index: usize) {
        let definition = json!(self.instances[index].definition);
        let entrants = json!(self.instances[index].entrants);
        let header = self.header(index);
        self.write_json(index, "definition.json", &definition);
        self.write_json(index, "entrants.json", &entrants);
        self.write_json(index, "header.json", &header);
    }

    /// At the countdown: the frozen payout for N and the full header.
    fn write_started(&mut self, index: usize) {
        let instance = &self.instances[index];
        let payouts = json!({
            "entrants": instance.entrants.len(),
            "pool": instance.pool(),
            "places": [{"place": 1, "ppm": 1_000_000}],
        });
        let header = self.header(index);
        self.write_json(index, "payouts.json", &payouts);
        self.write_json(index, "header.json", &header);
    }

    /// At final (or a cancel or void): the seed, the transcript, the tournament ledger's
    /// journal, the standings stream and the results with every other file's SHA-256.
    fn write_final(&mut self, index: usize) {
        let mut files: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
        let instance = &self.instances[index];
        files.insert(
            "seed",
            format!("{}\n", crate::hex(&instance.seed)).into_bytes(),
        );
        let transcript_text: String = instance
            .transcript
            .iter()
            .filter_map(|line| transcript::line(line).ok())
            .collect();
        files.insert("transcript.jsonl", transcript_text.into_bytes());
        if let Some(play) = &instance.play {
            let journal: String = play
                .ledger
                .journal()
                .iter()
                .filter_map(|envelope| transcript::line(envelope).ok())
                .collect();
            files.insert("journal.jsonl", journal.into_bytes());
            let horn_or_later = u64::MAX;
            let standings: String = self
                .changes(index, 0, horn_or_later)
                .iter()
                .filter_map(|change| transcript::line(change).ok())
                .collect();
            files.insert("standings.jsonl", standings.into_bytes());
        }
        let digests: BTreeMap<String, String> = files
            .iter()
            .map(|(name, bytes)| ((*name).to_owned(), sha256_hex(bytes)))
            .collect();
        let mut results = instance.results.clone().unwrap_or_default();
        results["files"] = json!(digests);
        for (name, bytes) in &files {
            self.write(index, name, bytes);
        }
        if let Some(instance) = self.instances.get_mut(index) {
            instance.results = Some(results.clone());
        }
        self.write_json(index, "results.json", &results);
    }
}

/// The rules card, as data.
pub const RULES: &str = "Ten minutes on a ledger of its own. Everyone starts with 1,000.00 \
pts; points have no value and earn no EDGE. Every settled book's exact expected cost is added \
back to your stack as points, win or lose, so the stack is the score. The standard deviation of \
everything you have open is capped (risk cap, σ); long shots at the cap still pay far more, far \
less often. One round at a time: the next opens 1.5 s after your last result is revealed. A \
command counts if the server takes it up before the horn; a book accepted before the horn counts \
with its outcome. Up to 5 entrants the whole pool goes to first, ties split. Your settled results \
become public at their reveal; your open bets never do. Labels are declared by the host. This \
Table Server's operator could read the seed during play; the published seed proves the draws, \
not the operator's honesty.";
