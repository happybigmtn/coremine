//! The Table Server's core: one identity's session over the game module seam and the
//! ledger-backend seam, executing the semantic commands every transport compiles to.
//!
//! [`TableServer::execute`] is the whole interface: a command in, a [`Reply`] out
//! (`{seq, ok | refused, state, events}`), every refusal a value. The core keeps the public
//! event stream, serves the snapshot folded from it, tracks each caller's last-seen
//! sequence so a reply carries the events since that caller's previous call, and appends
//! every command to the transcript. It names no game and no ledger. Events arrive in pages of
//! one round whole at most; every reply's snapshot is the table at the head, and a page that
//! ends short of the head also carries the snapshot as of its last event (MB-41).
pub use crate::run::RunBudgets;
use crate::{
    backend::{
        AccountOp, AccountView, Admissibility, BackendError, BackendRefusal, IdentityId,
        LedgerBackend, Lifecycle, QuoteView, RunQuoteView, RunRoundStep,
    },
    decide::{Admission, DecideArgs, DecideRefusal, Deciding, DecisionRecord},
    favourites::{self, Favourites},
    game::{
        refused_on_this_ledger, BundleQuote, Draws, Edit, GameCommand, GameModule, GameRegistry,
        OpenContext, NOT_ON_THIS_NETWORK,
    },
    hooks::{MiningRate, TableMath, Tracker},
    miner,
    projection::{self, Allowance, CpuBudget, Projector, ProjectorError},
    protocol::{
        AccountMove, EventBody, Phase, PublicBook, PublicEvent, Rate, Refusal, RunEnd, RunOffer,
        RunPause, RunSummary, Snapshot, Unit, EVENT_SCHEMA,
    },
    run::{self, HourUsage, Issued, OpenRun, Origin, RunStep},
    seat::{Ownership, RecoveredPayable, Step, TableSeat},
    transcript::Record,
};
use craps_terminal::economy::{
    clock::Clock,
    quote::{types::QuoteRequest, validate::ValidateBook},
    run_projection::ProjectionRequest,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    rc::Rc,
};

/// The most encoded events one reply carries: a quarter of the transports' 1 MiB body
/// ([`crate::http::MAX_BODY`]), since MCP carries a reply twice (its structured content and
/// its text) beside the snapshot. A caller behind a long Run (D130) reads on in pages.
pub const REPLY_EVENT_BYTES: usize = crate::http::MAX_BODY / 4;

/// How many of the identity's own spins the session keeps per game, newest first: the
/// statistics drawer's longest window.
pub const SPINS_KEPT: usize = 500;

/// A semantic command: a key of the game's key map, or a read of an on-screen surface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Command {
    ListTables,
    OpenTable {
        game: String,
    },
    SelectChip {
        value: i64,
    },
    Place {
        target: String,
        chips: u32,
    },
    PlaceNeighbours {
        centre: String,
        count: u8,
    },
    Remove {
        target: String,
    },
    Undo,
    Clear,
    Rebet,
    Double,
    Quote,
    /// The hover tooltip's quote of one target.
    QuoteTarget {
        target: String,
    },
    Commit {
        quote_id: Option<String>,
    },
    /// `>`: the session's Playback Rate, from the next round.
    SetRate {
        rate: Rate,
    },
    /// S21 duty of care: the player's voluntary limits, their pending changes and the
    /// reality check's card (a read).
    Limits,
    /// Sets one voluntary limit (`None` removes it): lowering applies at once, raising or
    /// removing after the cooling-off.
    SetLimit {
        limit: crate::care::LimitKind,
        value: Option<u64>,
    },
    /// The reality check's card was read and dismissed: play goes on.
    DismissRealityCheck,
    /// Every voluntary limit removed (after the cooling-off): nothing of them is then held.
    DeleteLimits,
    /// The composer readout.
    Project(ProjectArgs),
    State,
    /// The statistics drawer: the identity's own spins at the open table over the last
    /// `window` spins.
    Statistics {
        window: usize,
    },
    Events {
        since: Option<u64>,
    },
    /// The favourites drawer's list.
    Favourites,
    /// Saves the book on the felt (or the last settled book) as a favourite.
    SaveFavourite {
        name: Option<String>,
    },
    DeleteFavourite {
        id: String,
    },
    /// Places a favourite's book on the felt as one edit.
    PlaceFavourite {
        id: String,
    },
    /// The account view: wallet, balances, EDGE and the house band.
    Account,
    /// Moves `amount` from the identity's own wallet into custody.
    Deposit {
        amount: i64,
    },
    /// Pays `amount` of the available balance to the identity's own wallet; it names no
    /// other destination, because there is no transfer.
    Withdraw {
        amount: i64,
    },
    /// Claims every distribution credit into the available balance.
    Claim,
    /// The node's miner, read from the worker's status file; there is no command that
    /// starts or stops it.
    MinerStatus,
    /// A player decision on a deciding round (S4): an action of the table's vocabulary,
    /// at the revision the player saw, under a request ID that makes a retry replay.
    Decide(DecideArgs),
    /// `R`, digits, Enter, then Space: commits a flat Run of the book on the felt, bound to
    /// the `projection_id` `project` gave the same book and length in the last 60 s.
    Run {
        runs: u32,
        projection_id: String,
    },
    /// Space during a Run: hold before the next round.
    PauseRun,
    /// Space again: continue.
    ResumeRun,
    /// Enter during a Run: play every remaining round as fast as the ledger allows.
    FinishRun,
    /// Esc during a Run: stop before the next round and return the unspent reservation.
    StopRun,
    /// The writer's browser tab was hidden or shown again (a browser-started Run on the
    /// local ledger pauses after 2 s hidden and resumes on return).
    Presence {
        hidden: bool,
    },
    /// A step the Run executor took on the server's own clock (no transport sends it).
    RunStep {
        step: RunStep,
    },
    /// Tournament Mode's lobby: definitions and instances (the node answers it).
    Tournaments,
    /// Pays the buy-in into tournament `tournament`'s escrow (the node answers it).
    Register {
        tournament: String,
    },
    /// Takes the buy-in back before the start (the node answers it).
    Unregister {
        tournament: String,
    },
    /// Which session this transport session's table tools act on: the entrant's tournament
    /// session, or with none named the casino session (the node answers it).
    UseSession {
        tournament: Option<String>,
    },
    /// A tournament's standings at the tournament clock now, and the changes revealed after
    /// tournament time `since` (the node answers it).
    Standings {
        tournament: Option<String>,
        since: Option<u64>,
    },
    /// One tournament's final results and seed, or the identity's history (the node answers
    /// it).
    Results {
        tournament: Option<String>,
    },
}

/// What `project` (the composer readout) asks for: the Run Projection of the open table's
/// book, or of `book` (any game whose projection method exists), repeated `runs` times.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectArgs {
    pub runs: u32,
    pub book: Option<QuoteRequest>,
}

impl Command {
    /// The command's name in events and transcripts.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ListTables => "list_tables",
            Self::OpenTable { .. } => "open_table",
            Self::SelectChip { .. } => "select_chip",
            Self::Place { .. } => "place",
            Self::PlaceNeighbours { .. } => "place_neighbours",
            Self::Remove { .. } => "remove",
            Self::Undo => "undo",
            Self::Clear => "clear",
            Self::Rebet => "rebet",
            Self::Double => "double",
            Self::Quote | Self::QuoteTarget { .. } => "quote",
            Self::Commit { .. } => "commit",
            Self::SetRate { .. } => "set_rate",
            Self::Limits => "limits",
            Self::SetLimit { .. } => "set_limit",
            Self::DismissRealityCheck => "dismiss_reality_check",
            Self::DeleteLimits => "delete_limits",
            Self::Project(_) => "project",
            Self::State => "state",
            Self::Statistics { .. } => "statistics",
            Self::Events { .. } => "events",
            Self::Favourites => "favourites",
            Self::SaveFavourite { .. } => "save_favourite",
            Self::DeleteFavourite { .. } => "delete_favourite",
            Self::PlaceFavourite { .. } => "place_favourite",
            Self::Account => "account",
            Self::Deposit { .. } => "deposit",
            Self::Withdraw { .. } => "withdraw",
            Self::Claim => "claim",
            Self::MinerStatus => "miner_status",
            Self::Decide(_) => "decide",
            Self::Run { .. } => "run",
            Self::PauseRun => "pause_run",
            Self::ResumeRun => "resume_run",
            Self::FinishRun => "finish_run",
            Self::StopRun => "stop_run",
            Self::Presence { .. } => "presence",
            Self::RunStep { .. } => "run_step",
            Self::Tournaments => "tournaments",
            Self::Register { .. } => "register",
            Self::Unregister { .. } => "unregister",
            Self::UseSession { .. } => "use_session",
            Self::Standings { .. } => "standings",
            Self::Results { .. } => "results",
        }
    }

    /// Whether the command is one of Tournament Mode's six tools, which the node answers
    /// rather than a session.
    #[must_use]
    pub fn is_tournament(&self) -> bool {
        matches!(
            self,
            Self::Tournaments
                | Self::Register { .. }
                | Self::Unregister { .. }
                | Self::UseSession { .. }
                | Self::Standings { .. }
                | Self::Results { .. }
        )
    }

    /// Whether the command only reads (a surface, not a key): such commands never change
    /// the session and are left out of the canonical journal.
    #[must_use]
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Self::ListTables
                | Self::Quote
                | Self::Project(_)
                | Self::QuoteTarget { .. }
                | Self::State
                | Self::Statistics { .. }
                | Self::Favourites
                | Self::Limits
                | Self::Events { .. }
                | Self::Account
                | Self::MinerStatus
                | Self::Tournaments
                | Self::Standings { .. }
                | Self::Results { .. }
        )
    }

    /// Whether the command's result is a view of something outside the server's own state
    /// (the miner's status file, the projection worker's CPU meter and node-wide cache), so a
    /// replay need not reproduce it.
    #[must_use]
    pub fn reads_outside(&self) -> bool {
        matches!(self, Self::MinerStatus | Self::Project(_))
    }
}

/// Who the session belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub id: IdentityId,
    /// The identity's name, such as `dev`.
    pub name: String,
    /// `human` or `agent`.
    pub label: String,
}

/// The session's settlement figures as of the end of a page short of the head (MB-66),
/// served beside `page_state` as `Reply.page_math`: the same shape as `TableMath.session`
/// for the figures a Result changes, so the shell shows each round's net at its own
/// Result. Numbers only, every one evaluated here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageMath {
    pub session: PageSession,
}

/// The settlement figures of [`PageMath`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageSession {
    /// The session's realized net (sum of settled net) through the page's last event.
    pub net: i64,
    pub net_text: String,
}

impl PageMath {
    /// The figures with `net` as the realized net, written in coins byte for byte as
    /// `TableMath.session.net_text` is (`−0.53 CMLOC`, a true minus sign U+2212), so one
    /// figure reads the same at a page's Result and at the head's.
    #[must_use]
    pub fn new(net: i64, unit: &Unit) -> Self {
        let net_text = format!("{} {}", run::coins((i128::from(net), 1), unit), unit.symbol);
        Self {
            session: PageSession { net, net_text },
        }
    }
}

/// Every command's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// The event stream's head after the command.
    pub seq: u64,
    /// The command's result, or the refusal (an exhausted budget's included) that changed
    /// nothing.
    pub outcome: Result<Value, Refusal>,
    /// The table as it stands: the snapshot at the head, whoever asks and however far behind.
    pub state: Snapshot,
    /// The events since the caller's previous reply, a round whole at most.
    pub events: Vec<PublicEvent>,
    /// While `events` ends short of the head, the snapshot as of its last event: the state a
    /// viewer replaying the page shows with it (MB-41).
    pub page_state: Option<Snapshot>,
    /// On a tournament session, the tournament view: its clock, your row and the standings
    /// changes revealed since your last call (absent elsewhere). It sits beside `state`, not
    /// in it, so the snapshot stays the fold of the event stream.
    pub tournament: Option<Value>,
    /// With `page_state`, the session's settlement figures as of the same event (MB-66):
    /// `math` is the head's, which already counts rounds queued behind this page.
    pub page_math: Option<PageMath>,
    /// The math on the open table (S21): each bet's edge, the quote line and the session's
    /// cost. Beside the snapshot, not in it: it reads the economy's quotes and the miner's
    /// status, so it is no fold of the stream.
    pub math: Option<TableMath>,
}

impl Reply {
    /// The refusal, if the command was refused (not if it met a budget).
    #[must_use]
    pub fn refusal(&self) -> Option<&Refusal> {
        match &self.outcome {
            Err(refusal) if refusal.budget.is_none() => Some(refusal),
            Ok(_) | Err(_) => None,
        }
    }

    /// The reply's wire form, `{seq, ok | refused | budget, state, events, page_state?, page_math?, math?}`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut reply = json!({
            "seq": self.seq,
            "state": self.state,
            "events": self.events,
        });
        if let Some(page_state) = &self.page_state {
            reply["page_state"] = json!(page_state);
        }
        if let Some(page_math) = &self.page_math {
            reply["page_math"] = json!(page_math);
        }
        if let Some(math) = &self.math {
            reply["math"] = json!(math);
        }
        match &self.outcome {
            Ok(value) => reply["ok"] = value.clone(),
            Err(Refusal {
                budget: Some(budget),
                ..
            }) => reply["budget"] = json!(budget),
            Err(refusal) => reply["refused"] = json!(refusal),
        }
        if let Some(tournament) = &self.tournament {
            reply["tournament"] = tournament.clone();
        }
        reply
    }
}

/// The server's presentation clock, in Unix milliseconds: what `committed.at` and
/// `reveal_at` are stamped on. Economic time is the injected [`Clock`]; this clock only paces
/// reveals, and the canonical journal drops both stamps.
fn presentation_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// One identity's Table Server.
pub struct TableServer {
    backend: Box<dyn LedgerBackend>,
    games: GameRegistry,
    identity: Identity,
    clock: Box<dyn Clock>,
    table: Option<Box<dyn GameModule>>,
    events: Vec<PublicEvent>,
    /// The seq of each command's first event, ascending: where a later command's events begin,
    /// so a page that holds a whole round ends with what the closing command emitted (MB-47).
    batches: Vec<u64>,
    /// The first event of each held round's recovery (MB-74): a page that reads a recovery
    /// after its Commit counts it as one round's opening.
    recoveries: Vec<u64>,
    snapshot: Snapshot,
    cursors: BTreeMap<String, u64>,
    /// The journal folded to the end of the last page short of the head (an event count and
    /// the snapshot after it): the next such page folds on from there.
    paged: Option<(usize, Snapshot)>,
    /// The settled net through the same page end, with the event count it was folded to, and
    /// how many events page math has folded in all (MB-66: each at most once).
    paged_net: (usize, i64),
    #[cfg(debug_assertions)]
    page_folds: usize,
    transcript: Vec<Record>,
    next_intent: u64,
    miner_status: Option<PathBuf>,
    projection: Option<Projection>,
    /// The identity's own favourites.
    favourites: Favourites,
    /// The player's voluntary limits (S21 duty of care), held here and nowhere else.
    care: crate::care::Care,
    /// The identity's own outcomes per game, newest first, at most [`SPINS_KEPT`]: the
    /// statistics drawer's history, kept across reopening a table.
    spins: BTreeMap<String, VecDeque<Value>>,
    /// The table-chance generation counter of each game (ADR 0003): every new engine a
    /// table-drawn game builds takes the next, so no sequence is dealt twice.
    generations: BTreeMap<String, Rc<Cell<u64>>>,
    /// The round in flight while it waits for a decision (S4).
    deciding: Option<Round>,
    /// Every decision request the session answered, with its canonical answer.
    decisions: DecisionRecord<Result<Value, Refusal>>,
    /// The presentation clock, Unix milliseconds: what reveals and Run rounds are paced on.
    presentation: Box<dyn Fn() -> u64>,
    /// The open Run, which the executor plays on [`Self::tick`].
    open_run: Option<OpenRun>,
    /// A confirmed backend ending waiting for a successful account read.
    pending_run_end: Option<(RunEnd, Option<Refusal>)>,
    /// The projections `project` answered lately, which `run` binds to.
    issued: VecDeque<Issued>,
    budgets: RunBudgets,
    usage: HourUsage,
    /// When the writer's tab was hidden, on the presentation clock, while the open Run
    /// runs: cleared when a Run starts or ends, because the page reports visibility only
    /// while its Run is open.
    hidden_since: Option<u64>,
    /// What each accepted ledger book charged (stake and fees), until it settles: a book can
    /// settle on a later round than the one that accepted it (ADR 0006).
    charged: BTreeMap<String, (u64, i64)>,
    /// Every book whose `settled` the session published: a book the economy's catch-up
    /// settled is published as a recovery only when none of the session's rounds did (S14-B2).
    settled_books: BTreeSet<String>,
    /// The session's mark on the books it accepted (S43): while the session lives, the
    /// seat's caught-up record of such a book stays for this session to publish.
    publisher: Rc<()>,
    /// The session's counts and costs (S21), fed with every event the session emits.
    hooks: Tracker,
    /// A table-drawn round whose steps stopped at `accepted`: the economy holds its book
    /// unsettled, so it stays committed and its next commit settles it (`catch_up`).
    held: Option<Round>,
}

/// The node's projection worker as this identity uses it, with the identity's budget.
struct Projection {
    projector: Projector,
    budget: CpuBudget,
}

/// A committed round as its steps are emitted: its intent, its Commit on the presentation
/// clock, the ledger's book ID of its last accepted book, and whether its settlements name
/// their books (the round has more than one, ADR 0006).
struct Round {
    intent: u64,
    at: u64,
    /// The Run the round is one of, with whether it is finishing (`None`: a single round).
    run: Option<bool>,
    book_id: String,
    /// The decisions the round has taken: its public decision revision.
    revision: u32,
    /// The table failed after the owner acknowledged a decision.
    halted: bool,
    /// The round's net, once settled: the sum over the books it settles.
    net: i64,
    /// When its Result is revealed, once its outcome is out (the Commit until then).
    revealed: u64,
    /// Whether its settlements name their books (ADR 0006).
    names_books: bool,
    /// The round is a held one settled by recovery: its anchor is the recovery's (MB-61).
    recovered: bool,
    /// The Playback Rate a held round was committed at, published with its recovery (MB-63).
    rate: Option<Rate>,
}

impl Round {
    fn new(intent: u64, at: u64, run: Option<bool>) -> Self {
        Self {
            intent,
            at,
            run,
            book_id: String::new(),
            revision: 0,
            halted: false,
            net: 0,
            revealed: at,
            names_books: false,
            recovered: false,
            rate: None,
        }
    }

    /// A round of `steps`: its settlements name their books when it accepts or settles more
    /// than one, or settles a book accepted on an earlier round.
    fn of(intent: u64, at: u64, steps: &[Step]) -> Self {
        let mut accepted = std::collections::BTreeSet::new();
        let mut settled = std::collections::BTreeSet::new();
        for step in steps {
            match step {
                Step::Accepted { book_id, .. } => {
                    accepted.insert(book_id.as_str());
                }
                Step::Settled {
                    book_id: Some(book_id),
                    ..
                } => {
                    settled.insert(book_id.as_str());
                }
                _ => {}
            }
        }
        let names_books =
            accepted.union(&settled).count() > 1 || settled.difference(&accepted).next().is_some();
        Self {
            names_books,
            ..Self::new(intent, at, None)
        }
    }
}

fn no_table() -> Refusal {
    Refusal::new("no_table", "Open a table first", None)
}

/// A ledger's refusal value as the protocol carries it.
fn ledger_refusal(refusal: BackendRefusal) -> Refusal {
    Refusal::new(&refusal.rule, refusal.reason, refusal.live_limit)
}

fn run_open() -> Refusal {
    Refusal::new(
        "run_open",
        "A Run is in progress: pause, finish or stop it first",
        Some(0),
    )
}

fn no_run() -> Refusal {
    Refusal::new("no_run", "No Run is in progress", None)
}

fn backend_refusal(error: &BackendError) -> Refusal {
    Refusal::new("backend_error", error.to_string(), None)
}

impl TableServer {
    #[must_use]
    pub fn new(
        backend: Box<dyn LedgerBackend>,
        games: GameRegistry,
        identity: Identity,
        clock: Box<dyn Clock>,
    ) -> Self {
        Self {
            backend,
            games,
            identity,
            clock,
            table: None,
            events: Vec::new(),
            batches: Vec::new(),
            recoveries: Vec::new(),
            snapshot: Snapshot::fold(&[]),
            cursors: BTreeMap::new(),
            paged: None,
            paged_net: (0, 0),
            #[cfg(debug_assertions)]
            page_folds: 0,
            transcript: Vec::new(),
            next_intent: 1,
            miner_status: None,
            projection: None,
            spins: BTreeMap::new(),
            favourites: Favourites::default(),
            care: crate::care::Care::default(),
            generations: BTreeMap::new(),
            deciding: None,
            decisions: DecisionRecord::new(),
            presentation: Box::new(presentation_ms),
            open_run: None,
            pending_run_end: None,
            issued: VecDeque::new(),
            budgets: RunBudgets::default(),
            usage: HourUsage::default(),
            hidden_since: None,
            charged: BTreeMap::new(),
            settled_books: BTreeSet::new(),
            publisher: Rc::new(()),
            hooks: Tracker::default(),
            held: None,
        }
    }

    /// Paces reveals and Runs on `clock` (Unix milliseconds) instead of the system clock.
    #[must_use]
    pub fn with_presentation_clock(mut self, clock: Box<dyn Fn() -> u64>) -> Self {
        self.presentation = clock;
        self
    }

    /// Checks Runs against the identity's budgets.
    #[must_use]
    pub fn with_budgets(mut self, budgets: RunBudgets) -> Self {
        self.budgets = budgets;
        self
    }

    /// Lets the Run executor take the step that is due on the presentation clock: the next
    /// round once its slot has come (at once while finishing, one round a tick so requests
    /// are answered between rounds), or a pause for a writer's tab hidden for 2 s. Each step
    /// is recorded as its own `run_step` command. Returns the steps taken.
    pub fn tick(&mut self) -> usize {
        let mut steps = 0;
        while steps < run::ROUNDS_PER_TICK {
            let Some(step) = self.due_step() else { break };
            let owner = self.identity.clone();
            let reply = self.execute_as(&owner, "server", Command::RunStep { step }, None);
            steps += 1;
            if reply.outcome.is_err() {
                break;
            }
        }
        steps
    }

    /// Whether a Run is open (playing, paused or finishing): what [`Self::tick`] can act on.
    #[must_use]
    pub fn run_open(&self) -> bool {
        self.open_run.is_some()
    }

    /// The new books `command` asks the ledger to admit, for an identity's books budget:
    /// a commit asks for [`Self::admission_books`] (none when it resumes a held round: its
    /// book was admitted and counted when it was accepted; recovery takes no admission and
    /// no stake); any other command asks for none.
    #[must_use]
    pub fn books_asked(&self, command: &Command) -> u64 {
        if matches!(command, Command::Commit { .. }) {
            self.admission_books()
        } else {
            0
        }
    }

    fn due_step(&self) -> Option<RunStep> {
        if self.pending_run_end.is_some() {
            return None;
        }
        let run = self.open_run.as_ref()?;
        if run.paused {
            return None;
        }
        let now = (self.presentation)();
        let hidden = self
            .hidden_since
            .is_some_and(|since| now >= since.saturating_add(run::HIDDEN_PAUSE_MS));
        if hidden
            && run.origin == Origin::Browser
            && !run.finishing
            && self.backend.name() == "local"
        {
            return Some(RunStep::HiddenPause);
        }
        (run.finishing || now >= run.next_at).then_some(RunStep::Round)
    }

    /// Serves `miner_status` from the worker status file at `path`.
    #[must_use]
    pub fn with_miner_status(mut self, path: PathBuf) -> Self {
        self.miner_status = Some(path);
        self
    }

    /// Serves `project` through `projector` (the node's one worker), charging this
    /// identity's projection CPU against `cpu_ms_per_minute`. Without it, `project` is
    /// refused `projection_unavailable`.
    #[must_use]
    pub fn with_projection(mut self, projector: Projector, cpu_ms_per_minute: u64) -> Self {
        self.projection = Some(Projection {
            projector,
            budget: CpuBudget::per_minute(cpu_ms_per_minute),
        });
        self
    }

    /// Every command executed so far, in order.
    #[must_use]
    pub fn transcript(&self) -> &[Record] {
        &self.transcript
    }

    /// The snapshot the server serves.
    #[must_use]
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// New ledger books the next commit would submit, before any admission takes place.
    /// Catching up a held round only settles the book already accepted.
    #[must_use]
    pub fn admission_books(&self) -> u64 {
        if self.held.is_some() {
            0
        } else {
            self.table
                .as_ref()
                .map_or(1, |table| table.admission_books())
        }
    }

    /// Executes `command` for `caller` (a transport session) as the session's own identity
    /// and answers it.
    pub fn execute(&mut self, caller: &str, command: Command) -> Reply {
        let owner = self.identity.clone();
        self.execute_as(&owner, caller, command, None)
    }

    /// The session's identity: its writer, after whom the session is named.
    #[must_use]
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Executes `command` for `caller`, sent by `actor` (the session's writer or a
    /// watcher), and records it under the actor's name. `gate` is the node's refusal of the
    /// command before it reaches the session (a role or a budget): such a command changes
    /// nothing, emits no public event (it is about the sender, not the table) and is still
    /// recorded, so every attempt is attributable.
    pub fn execute_as(
        &mut self,
        actor: &Identity,
        caller: &str,
        command: Command,
        gate: Option<Refusal>,
    ) -> Reply {
        let time = self.clock.now();
        let head = self.head();
        let from = *self.cursors.entry(caller.to_owned()).or_insert(head);
        if gate.is_none() && matches!(command, Command::State | Command::Events { .. }) {
            self.recover_held(actor, time.0);
        }
        let emitted = self.events.len();
        let gated = gate.is_some();
        let outcome = match gate {
            Some(refusal) => Err(refusal),
            None => self.dispatch(caller, &command),
        };
        if !gated {
            self.publish_caught_up();
        }
        // S21: each bet on the table carries its price; a new target is priced as it lands.
        self.price_quote_line();
        self.open_batch(emitted);
        let refused_intent = self.events[emitted..]
            .iter()
            .any(|event| matches!(event.body, EventBody::Refused { .. }));
        // A refused edit or commit is part of the public stream; a refused read (a quote of
        // an empty book) is a presentation choice of one transport and stays in its reply.
        // A refused decide changes nothing, not even the stream: its answer is the reply
        // and the transcript's (a retry replays it).
        let decide = matches!(command, Command::Decide(_));
        if let (Err(refusal), false, false, false, false) =
            (&outcome, refused_intent, command.is_read(), gated, decide)
        {
            self.emit(EventBody::Refused {
                command: command.name().into(),
                intent: None,
                refusal: refusal.clone(),
            });
        }
        // A read from a given sequence catches up on history in pages of whole rounds; the
        // caller's own cursor moves a round at a time, as a viewer reveals them.
        let (since, rounds) = match &command {
            Command::Events { since: Some(since) } => (*since, usize::MAX),
            _ => (from, 1),
        };
        let (events, read_to) = self.page(since, rounds);
        self.cursors.insert(caller.to_owned(), read_to);
        self.transcript.push(Record {
            n: self.transcript.len() as u64 + 1,
            time: time.0,
            identity: actor.name.clone(),
            label: actor.label.clone(),
            session: self.identity.name.clone(),
            caller: caller.to_owned(),
            command,
            outcome: outcome.clone(),
            events: self.events[emitted..].to_vec(),
        });
        self.reply(outcome, events)
    }

    /// The session's own read (`state`, `events`) tries a held round's catch-up (MB-51): a
    /// client with no recovery control (a browser, which refuses to commit while the round is
    /// committed) settles it by reading on. A catch-up that settles is recorded as the
    /// session's recovery commit, so the journal is the one a `commit` writes; one that still
    /// cannot settle writes nothing and the round stays held.
    fn recover_held(&mut self, actor: &Identity, time: i64) {
        if self.held.is_none() || actor.id != self.identity.id {
            return;
        }
        let emitted = self.events.len();
        let Ok(outcome) = self.catch_up() else {
            return;
        };
        // The recovery is a command of its own on a page, as a commit's is (MB-74).
        self.open_batch(emitted);
        self.transcript.push(Record {
            n: self.transcript.len() as u64 + 1,
            time,
            identity: actor.name.clone(),
            label: actor.label.clone(),
            session: self.identity.name.clone(),
            caller: "server".to_owned(),
            command: Command::Commit { quote_id: None },
            outcome: Ok(outcome),
            events: self.events[emitted..].to_vec(),
        });
    }

    /// Answers `caller` with `refusal` without executing or recording anything: a command
    /// the node refused before it was a command (the rate limit).
    pub fn refuse(&mut self, caller: &str, refusal: Refusal) -> Reply {
        let head = self.head();
        let since = *self.cursors.entry(caller.to_owned()).or_insert(head);
        let (events, read_to) = self.page(since, 1);
        self.cursors.insert(caller.to_owned(), read_to);
        self.reply(Err(refusal), events)
    }

    /// The events after `since`, oldest first, as one reply carries them, and the sequence the
    /// caller has then read to (the last event given, or the head once nothing is left).
    ///
    /// A page never ends inside a round or decision stage, from its opening (`committed`,
    /// `decided`) to its close (`credited`, the ledger's refusal of its intent, or the offers
    /// it waits on), even past [`REPLY_EVENT_BYTES`]; it ends before more than `rounds` of them
    /// open. Once `rounds` have opened and closed it ends with the closing command's last
    /// event (a carry or game state that command emitted with the credit): a later command's
    /// events, such as the next purchase or rebet, start the next page (MB-47). Outside a round it ends once that size is passed (always one event at least), so
    /// a caller that fell behind a long Run reads on in pages, and a reader that plans one
    /// reveal per reply (`rounds` 1) never merges or splits rounds.
    fn page(&self, since: u64, rounds: usize) -> (Vec<PublicEvent>, u64) {
        let start = self.events.partition_point(|event| event.seq <= since);
        let mut bytes = 0;
        let mut page: Vec<PublicEvent> = Vec::new();
        let mut opened = 0;
        let mut inside = false;
        for event in &self.events[start..] {
            // A recovery read after its Commit opens a round of its own; one read with its
            // Commit is inside that round already (MB-74).
            let opens = opens_round(&event.body)
                || (!inside && self.recoveries.binary_search(&event.seq).is_ok());
            bytes += serde_json::to_vec(event).map_or(0, |encoded| encoded.len());
            let later_command =
                opened >= rounds && !inside && self.batches.binary_search(&event.seq).is_ok();
            if !page.is_empty()
                && ((opens && opened >= rounds)
                    || later_command
                    || (!inside && bytes > REPLY_EVENT_BYTES))
            {
                break;
            }
            opened += usize::from(opens);
            inside = (inside || opens) && !closes_round(&event.body);
            page.push(event.clone());
        }
        let read_to = if start + page.len() < self.events.len() {
            page.last().map_or(since, |event| event.seq)
        } else {
            self.head()
        };
        (page, read_to)
    }

    /// The snapshot as of event `seq` short of the head: the journal folded to it, so a page
    /// short of the head carries the state its events end on beside the head's (a later
    /// round's result never shows with an earlier round's reveal). Folds on from the last
    /// page's; `None` at the head, where the served snapshot is the page's.
    fn state_at(&mut self, seq: u64) -> Option<Snapshot> {
        if seq >= self.head() {
            return None;
        }
        let end = self.events.partition_point(|event| event.seq <= seq);
        let (mut from, mut state) = match self.paged.take() {
            Some((from, state)) if from <= end => (from, state),
            _ => (0, Snapshot::fold(&[])),
        };
        for event in &self.events[from..end] {
            state.apply(event);
        }
        from = end;
        self.paged = Some((from, state.clone()));
        Some(state)
    }

    fn reply(&mut self, outcome: Result<Value, Refusal>, events: Vec<PublicEvent>) -> Reply {
        let end = events.last().map_or(u64::MAX, |event| event.seq);
        let page_state = self.state_at(end);
        let page_math = page_state.as_ref().and_then(|_| self.math_at(end));
        Reply {
            seq: self.head(),
            outcome,
            state: self.snapshot.clone(),
            events,
            page_state,
            tournament: None,
            page_math,
            math: self.math(),
        }
    }

    /// Answers `caller` with `outcome` without executing or recording anything: a read the
    /// node serves itself (Tournament Mode's tools), with the events since the caller's
    /// previous reply.
    pub fn answer(&mut self, caller: &str, outcome: Result<Value, Refusal>) -> Reply {
        let head = self.head();
        let since = *self.cursors.entry(caller.to_owned()).or_insert(head);
        let (events, read_to) = self.page(since, 1);
        self.cursors.insert(caller.to_owned(), read_to);
        self.reply(outcome, events)
    }

    /// Records `command` from `actor` with an `outcome` decided outside the session (a
    /// tournament session's own account view), emitting nothing, and answers it.
    pub fn execute_answered(
        &mut self,
        actor: &Identity,
        caller: &str,
        command: Command,
        outcome: Result<Value, Refusal>,
    ) -> Reply {
        let time = self.clock.now();
        let head = self.head();
        let since = *self.cursors.entry(caller.to_owned()).or_insert(head);
        let (events, read_to) = self.page(since, 1);
        self.cursors.insert(caller.to_owned(), read_to);
        self.transcript.push(Record {
            n: self.transcript.len() as u64 + 1,
            time: time.0,
            identity: actor.name.clone(),
            label: actor.label.clone(),
            session: self.identity.name.clone(),
            caller: caller.to_owned(),
            command,
            outcome: outcome.clone(),
            events: Vec::new(),
        });
        self.reply(outcome, events)
    }

    /// Emits `body` after the command just executed (a tournament session's `added_back`,
    /// which follows its book's settlement), appends it to that command's transcript record
    /// and to `reply`, so `caller` is not sent it twice. A balance it carries reaches the
    /// open table.
    pub fn follow_up(&mut self, caller: &str, reply: &mut Reply, body: EventBody) {
        if let EventBody::AddedBack { balance, .. } = &body {
            if let Some(table) = self.table.as_mut() {
                table.credited(*balance);
            }
        }
        self.emit(body);
        let Some(event) = self.events.last().cloned() else {
            return;
        };
        if let Some(record) = self.transcript.last_mut() {
            record.events.push(event.clone());
        }
        self.cursors.insert(caller.to_owned(), event.seq);
        reply.seq = event.seq;
        reply.state = self.snapshot.clone();
        reply.events.push(event);
    }

    /// Every public event so far, in order.
    #[must_use]
    pub fn events(&self) -> &[PublicEvent] {
        &self.events
    }

    /// The book on the felt as the ledger would quote it, with the open table's game and
    /// rules: what a tournament gate measures before a commit.
    ///
    /// # Errors
    /// No table is open, or the felt holds no book the table can quote.
    pub fn felt(
        &self,
    ) -> Result<
        (
            String,
            QuoteRequest,
            &dyn craps_terminal::economy::quote::validate::ValidateBook,
        ),
        Refusal,
    > {
        let table = self.table.as_ref().ok_or_else(no_table)?;
        Ok((self.game()?, table.quote_request()?, table.rules()))
    }

    /// Fixes the session's Playback Rate at `rate` from the start (a tournament session plays
    /// at Turbo): the stream opens with the rate.
    #[must_use]
    pub fn with_rate(mut self, rate: Rate) -> Self {
        if self.snapshot.rate != rate {
            self.emit(EventBody::RateChanged { rate });
        }
        self
    }

    /// Registers the command that began at journal index `emitted` as a page batch of its own,
    /// when it emitted any event (MB-66, MB-74).
    fn open_batch(&mut self, emitted: usize) {
        if let Some(first) = self.events.get(emitted) {
            self.batches.push(first.seq);
        }
    }

    /// The session's settlement figures through event `seq` (MB-66): the realized net the
    /// tracker holds at the head, taken at the page's end. `None` with no table open.
    fn math_at(&mut self, seq: u64) -> Option<PageMath> {
        let unit = self.snapshot.table.as_ref()?.unit.clone();
        let end = self.events.partition_point(|event| event.seq <= seq);
        let (from, mut net) = match self.paged_net {
            (from, net) if from <= end => (from, net),
            _ => (0, 0),
        };
        for event in &self.events[from..end] {
            if let EventBody::Settled { net: settled, .. } = &event.body {
                net += *settled;
            }
        }
        #[cfg(debug_assertions)]
        {
            self.page_folds += end - from;
        }
        self.paged_net = (end, net);
        Some(PageMath::new(net, &unit))
    }

    /// How many journal events short-page math has folded in all: a test's witness that a
    /// page folds on from the last page's end rather than from the start.
    #[cfg(debug_assertions)]
    #[must_use]
    pub fn page_math_folds(&self) -> usize {
        self.page_folds
    }

    /// The math on the open table: the quote line, each bet's edge and the session cost in
    /// the table's currency, with mining time from the worker's status when the node
    /// publishes one.
    fn math(&self) -> Option<TableMath> {
        let unit = self.snapshot.table.as_ref()?.unit.clone();
        let status = self
            .miner_status
            .as_deref()
            .ok_or("this node publishes no miner status")
            .and_then(|path| miner::read(path).map_err(|_| "the miner's status cannot be read"));
        let mining = status
            .and_then(|view| MiningRate::from_view(&view).ok_or("the miner's status has no rate"));
        Some(self.hooks.math(&self.snapshot.book, &unit, mining))
    }

    /// The open table's ledger evaluated for this session (counts, measured rates, filled
    /// copy): the internal view for tests and audits, never served.
    #[must_use]
    pub fn ledger_entries(&self) -> Vec<crate::hooks::EntryView> {
        self.snapshot
            .table
            .as_ref()
            .map(|table| self.hooks.entries(&table.unit))
            .unwrap_or_default()
    }

    fn head(&self) -> u64 {
        self.events.last().map_or(0, |event| event.seq)
    }

    fn emit(&mut self, body: EventBody) {
        // A game that publishes a book's settlement itself (its own recovered payable)
        // publishes it for the session: no caught-up record of it is published again (S43).
        if let EventBody::Settled {
            book_id: Some(book),
            ..
        } = &body
        {
            if !self.settled_books.contains(book) {
                self.published(book);
            }
        }
        let event = PublicEvent {
            v: EVENT_SCHEMA,
            seq: self.head() + 1,
            body,
        };
        self.snapshot.apply(&event);
        self.hooks.observe(&event);
        self.care.observe(&event);
        self.events.push(event);
    }

    /// The voluntary limits' commands (S21 duty of care), each answered with the limits view.
    fn care_command(&mut self, command: &Command) -> Result<Value, Refusal> {
        match command {
            Command::SetLimit { limit, value } => {
                let now = self.care_now();
                self.care.set(*limit, *value, now)?;
            }
            Command::DismissRealityCheck => self.care.dismiss(self.care_now()),
            Command::DeleteLimits => self.care.delete(self.care_now()),
            _ => {}
        }
        Ok(self.limits_view())
    }

    fn dispatch(&mut self, caller: &str, command: &Command) -> Result<Value, Refusal> {
        match command {
            Command::Project(ProjectArgs { runs, book }) => self.project(*runs, book.as_ref()),
            Command::ListTables => {
                let seat = self.backend.seat(self.identity.id);
                let tables = self.games.listings_at(seat.as_ref());
                Ok(json!({ "tables": tables }))
            }
            Command::OpenTable { game } => self.open(game),
            Command::SelectChip { value } => self.edit(&GameCommand::SelectChip { value: *value }),
            Command::Place { target, chips } => self.edit(&GameCommand::Place {
                target: target.clone(),
                chips: *chips,
            }),
            Command::PlaceNeighbours { centre, count } => {
                self.edit(&GameCommand::PlaceNeighbours {
                    centre: centre.clone(),
                    count: *count,
                })
            }
            Command::Remove { target } => self.edit(&GameCommand::Remove {
                target: target.clone(),
            }),
            Command::Undo => self.edit(&GameCommand::Undo),
            Command::Clear => self.edit(&GameCommand::Clear),
            Command::Rebet => self.edit(&GameCommand::Rebet),
            Command::Double => self.edit(&GameCommand::Double),
            Command::Quote => self.quote(),
            Command::QuoteTarget { target } => self.quote_target(target),
            Command::Commit { quote_id } => self.commit(quote_id.as_deref()),
            Command::SetRate { rate } => self.set_rate(*rate),
            Command::Limits
            | Command::SetLimit { .. }
            | Command::DismissRealityCheck
            | Command::DeleteLimits => self.care_command(command),
            Command::State | Command::Events { .. } => Ok(json!({})),
            Command::Statistics { window } => {
                let read = self.statistics(*window);
                if read.is_ok() {
                    self.hooks.observe_read("statistics");
                }
                read
            }
            Command::Favourites => Ok(self.read_favourites()),

            Command::SaveFavourite { name } => self.save_favourite(name.as_deref()),
            Command::DeleteFavourite { id } => self
                .favourites
                .delete(id)
                .map(|favourite| json!({ "deleted": favourite })),
            Command::PlaceFavourite { id } => self.place_favourite(id),
            Command::Account => {
                let read = self.account(AccountOp::Read);
                if read.is_ok() {
                    self.hooks.observe_read("account");
                }
                read
            }
            Command::Deposit { amount } => self.account(AccountOp::Deposit { amount: *amount }),
            Command::Withdraw { amount } => self.account(AccountOp::Withdraw { amount: *amount }),
            Command::Claim => self.account(AccountOp::Claim),
            Command::Decide(args) => self.decide(args),
            Command::Run {
                runs,
                projection_id,
            } => self.start_run(caller, *runs, projection_id),
            Command::PauseRun => self.pause_run(),
            Command::ResumeRun => self.resume_run(),
            Command::FinishRun => self.finish_run(),
            Command::StopRun => self.stop_run(),
            Command::Presence { hidden } => Ok(self.presence(*hidden)),
            Command::RunStep { step } => self.run_step(*step),
            Command::Tournaments
            | Command::Register { .. }
            | Command::Unregister { .. }
            | Command::UseSession { .. }
            | Command::Standings { .. }
            | Command::Results { .. } => Err(Refusal::new(
                "tournament_unavailable",
                "This Table Server runs no tournaments",
                None,
            )),
            Command::MinerStatus => {
                let path = self
                    .miner_status
                    .as_deref()
                    .ok_or_else(miner::unavailable)?;
                miner::read(path).map(|miner| json!({ "miner": miner }))
            }
        }
    }

    /// A player decision on the deciding round, in the refusal order (the node's role gate
    /// stands before it): a request answered before replays its answer, then `no_round`,
    /// `recovery_required`, `stale_round` (the request names an earlier round), `not_offered`, `stale_revision`, the offer's own funding, and
    /// the game's owner call. A refusal changes nothing and is recorded as the request's
    /// answer; `decided` anchors the stage the decision starts.
    fn decide(&mut self, args: &DecideArgs) -> Result<Value, Refusal> {
        self.table.as_ref().ok_or_else(no_table)?;
        let deciding = self.deciding.as_ref().map(|round| Deciding {
            intent: round.intent,
            offers: &self.snapshot.offers,
            revision: round.revision,
            halted: round.halted,
        });
        let offer = match self.decisions.admit(args, deciding) {
            Ok(Admission::Replay(reply)) => return reply.clone(),
            Ok(Admission::Apply(offer)) => offer.clone(),
            Err(DecideRefusal::RequestConflict) => {
                return Err(DecideRefusal::RequestConflict.refusal());
            }
            Err(DecideRefusal::NoRound) => {
                let refused = DecideRefusal::NoRound.refusal();
                self.decisions
                    .record_outside_round(args.clone(), Err(refused.clone()));
                return Err(refused);
            }
            Err(refusal) => return Err(self.decision_refused(args, &refusal)),
        };
        let table = self.table.as_mut().ok_or_else(no_table)?;
        let steps = match table.decide(&offer) {
            Ok(steps) => steps,
            Err(refusal) => return Err(self.decision_refused(args, &refusal)),
        };
        let Some(mut round) = self.deciding.take() else {
            return Err(DecideRefusal::NoRound.refusal());
        };
        let at = presentation_ms();
        let intent = round.intent;
        self.emit(EventBody::Decided {
            intent,
            action: offer.action,
            target: offer.target,
            revision: round.revision,
            at,
        });
        round.revision += 1;
        round.at = at;
        let revision = round.revision;
        for step in steps {
            if let Err(refusal) = self.emit_step(&mut round, step) {
                round.halted = true;
                self.deciding = Some(round);
                self.decisions
                    .record(intent, args.clone(), Err(refusal.clone()));
                return Err(refusal);
            }
        }
        if self.snapshot.phase == Phase::Deciding {
            self.deciding = Some(round);
        }
        let reply = Ok(json!({ "intent": intent, "revision": revision }));
        self.decisions.record(intent, args.clone(), reply.clone());
        reply
    }

    /// Records `refusal` as the answer to `args` in the deciding round and returns its
    /// value; a failure after the owner acknowledged halts the round for recovery.
    fn decision_refused(&mut self, args: &DecideArgs, refusal: &DecideRefusal) -> Refusal {
        let value = refusal.refusal();
        if let Some(round) = self.deciding.as_mut() {
            if *refusal == DecideRefusal::RecoveryRequired {
                round.halted = true;
            }
            self.decisions
                .record(round.intent, args.clone(), Err(value.clone()));
        }
        value
    }

    /// The Run Projection of `book` (or the open table's) over `runs`: from the cache for
    /// nothing, else computed by the worker and charged to the identity's projection CPU,
    /// unless that budget is spent for this minute.
    fn project(&mut self, runs: u32, book: Option<&QuoteRequest>) -> Result<Value, Refusal> {
        // A projection's amounts are the backend's atomic units, as the table's are.
        let unit = self.backend.currency();
        let book = if let Some(book) = book {
            book.clone()
        } else {
            let table = self.table.as_ref().ok_or_else(no_table)?;
            // The open table's listing already says why it has no projection (the
            // economy's words); `project` says the same, not the worker's reservation.
            if let Some(reason) = self.projection_unavailable() {
                return Err(Refusal::new("projection_unavailable", reason, None));
            }
            table.quote_request()?
        };
        let Some(projection) = self.projection.as_mut() else {
            return Err(Refusal::new(
                "projection_unavailable",
                "This Table Server has no projection worker",
                None,
            ));
        };
        let now = self.clock.now().0;
        let allowance = if projection.budget.exhausted(now) {
            Allowance::CacheOnly
        } else {
            Allowance::Compute
        };
        let request = ProjectionRequest { book, runs };
        let run_budgets = self.run_budgets_view(now);
        let Some(projection) = self.projection.as_mut() else {
            return Err(Refusal::new(
                "projection_unavailable",
                "This Table Server has no projection worker",
                None,
            ));
        };
        match projection.projector.project(&request, allowance) {
            Ok(projected) => {
                projection.budget.charge(now, projected.cost_ms);
                let reply = json!({
                    "projection_id": projected.id,
                    "unit": unit,
                    "edge": projected.edge,
                    "projection": &*projected.projection,
                    "cost_ms": projected.cost_ms,
                    "budget": projection.budget.state(),
                    "run_budgets": run_budgets,
                });
                self.issued.retain(|issued| issued.id != projected.id);
                self.issued
                    .push_back(Issued::new(projected.id.clone(), now, reply.clone()));
                while self.issued.len() > run::PROJECTIONS_KEPT {
                    self.issued.pop_front();
                }
                Ok(reply)
            }
            Err(ProjectorError::NotCached) => Err(Refusal::budget(projection.budget.state())),
            Err(error) => {
                if let ProjectorError::Projection { cost_ms, .. } = &error {
                    projection.budget.charge(now, *cost_ms);
                }
                Err(Refusal::new(error.rule(), error.to_string(), None))
            }
        }
    }

    /// What the composer readout shows of the identity's Run budgets now: the longest Run it
    /// may commit here (the backend's ceiling or its longest-Run budget, whichever is less)
    /// and the room left this EDGE hour.
    fn run_budgets_view(&mut self, now: i64) -> Value {
        let ceiling = self.backend.run_ceiling();
        let committable = self
            .budgets
            .longest_run
            .map_or(ceiling, |longest| longest.min(ceiling));
        let room = |budget: Result<(), crate::protocol::Budget>, limit: Option<i64>| {
            limit.map(|limit| {
                let remaining = match budget {
                    Ok(()) => limit,
                    Err(budget) => i64::try_from(budget.remaining).unwrap_or(i64::MAX),
                };
                json!({ "limit": limit, "remaining": remaining })
            })
        };
        // Asking for the whole limit reports what is left of it.
        let max_profit = self.budgets.max_profit_per_edge_hour;
        let profit = room(
            self.usage
                .max_profit_fits(now, max_profit, max_profit.unwrap_or(0)),
            max_profit,
        );
        let books_limit = self.budgets.books_per_edge_hour;
        let books = room(
            self.usage
                .books_fit(now, books_limit, books_limit.unwrap_or(0)),
            books_limit.and_then(|limit| i64::try_from(limit).ok()),
        );
        json!({
            "committable": committable,
            "longest_run": self.budgets.longest_run,
            "max_profit_per_edge_hour": profit,
            "books_per_edge_hour": books,
        })
    }

    /// The statistics drawer: the open table's game reads the identity's own last `window`
    /// spins there.
    fn statistics(&self, window: usize) -> Result<Value, Refusal> {
        let table = self.table.as_ref().ok_or_else(no_table)?;
        let game = self.game()?;
        let history: Vec<Value> = self
            .spins
            .get(&game)
            .into_iter()
            .flatten()
            .take(window)
            .cloned()
            .collect();
        let mut statistics = table.statistics(&history)?;
        statistics["game"] = json!(game);
        statistics["window"] = json!(window);
        statistics["history"] = json!(history);
        Ok(json!({ "statistics": statistics }))
    }

    /// The open table's game.
    fn game(&self) -> Result<String, Refusal> {
        self.snapshot
            .table
            .as_ref()
            .map(|info| info.game.clone())
            .ok_or_else(no_table)
    }

    /// Saves the book on the felt, or on an empty felt the last settled book, as a favourite
    /// of the open table's game.
    fn save_favourite(&mut self, name: Option<&str>) -> Result<Value, Refusal> {
        let game = self.game()?;
        let table = self.table.as_ref().ok_or_else(no_table)?;
        let book = if self.snapshot.book.is_empty() {
            table.previous_book()
        } else {
            self.snapshot.book.clone()
        };
        let facts = table.describe_book(&book)?;
        let favourite = self.favourites.save(name, &game, book, facts)?;
        Ok(json!({ "favourite": favourite }))
    }

    /// Places favourite `id` on the felt: one edit of the open table, refused as a placement
    /// would be.
    fn place_favourite(&mut self, id: &str) -> Result<Value, Refusal> {
        let game = self.game()?;
        let favourite = self.favourites.get(id)?;
        if favourite.game != game {
            return Err(Refusal::new(
                "other_game",
                format!("{} is a book of {}", favourite.id, favourite.game),
                None,
            ));
        }
        let book = favourite.book.clone();
        self.edit(&GameCommand::PlaceFavourite { book })
    }

    /// Runs an account operation; a movement is a public event carrying the balances after
    /// it, so the snapshot's balance follows from the stream.
    fn account(&mut self, op: AccountOp) -> Result<Value, Refusal> {
        let before = self.read_account()?;
        if op == AccountOp::Read {
            return Ok(json!({ "account": before }));
        }
        if matches!(self.snapshot.phase, Phase::Committed | Phase::Deciding) {
            return Err(Refusal::new(
                "bets_closed",
                "Wait for the committed book to settle",
                None,
            ));
        }
        if let AccountOp::Withdraw { amount } = op {
            // Money under the book on the felt, its fees included (R9), is not free to leave;
            // a locked contract's stake already left the available balance.
            let reserved = self
                .table
                .as_ref()
                .and_then(|table| table.reserved())
                .unwrap_or_else(|| self.snapshot.reserved());
            let free = before.available - reserved;
            if amount > free && reserved > 0 {
                return Err(Refusal::new(
                    "book_on_felt",
                    "Withdraw at most what the book on the felt leaves; clear it to withdraw more",
                    Some(free),
                ));
            }
        }
        let view = self
            .backend
            .account(self.identity.id, op)
            .map_err(|error| backend_refusal(&error))?
            .map_err(ledger_refusal)?;
        let moved = |amount: i64| AccountMove {
            amount,
            available: view.available,
            wallet: view.wallet,
            claimable: view.claimable,
        };
        let body = match op {
            AccountOp::Read => None,
            AccountOp::Deposit { amount } => Some(EventBody::Deposited(moved(amount))),
            AccountOp::Withdraw { amount } => Some(EventBody::Withdrawn(moved(amount))),
            AccountOp::Claim => Some(EventBody::Claimed(moved(before.claimable - view.claimable))),
        };
        if let Some(body) = body {
            let after = self.table.as_mut().map_or_else(Vec::new, |table| {
                table.credited(view.available);
                table.after_movement()
            });
            self.emit(body);
            // R9: the table's own account update, in the movement's reply.
            for event in after {
                self.emit(event);
            }
        }
        Ok(json!({ "account": view }))
    }

    fn read_account(&mut self) -> Result<AccountView, Refusal> {
        self.backend
            .account(self.identity.id, AccountOp::Read)
            .map_err(|error| backend_refusal(&error))?
            .map_err(ledger_refusal)
    }

    /// `>` and `set_rate`: the session's Playback Rate. It is presentation only: it changes
    /// when the next round is revealed (its `reveal_at`), never its quote, outcome, credit,
    /// limits or reservation, and a round already committed keeps the rate it was committed at.
    /// Choosing the rate already set changes nothing and emits nothing.
    fn set_rate(&mut self, rate: Rate) -> Result<Value, Refusal> {
        let table = self.table.as_ref().ok_or_else(no_table)?;
        if !table.has_rate(rate) {
            return Err(Refusal::new(
                "rate_unavailable",
                match rate {
                    Rate::Ultra => self.ultra_unavailable(),
                    other => format!("This table has no {} cadence", other.name()),
                },
                None,
            ));
        }
        if self.snapshot.rate != rate {
            self.emit(EventBody::RateChanged { rate });
        }
        Ok(json!({ "rate": rate }))
    }

    /// The server's clock in Unix seconds, as the voluntary limits count time.
    fn care_now(&self) -> u64 {
        u64::try_from(self.clock.now().0).unwrap_or(0)
    }

    /// `limits`: the voluntary limits as the player and their agent read them, with the
    /// session's cost and realized net in the table's coins for the reality check's card.
    fn limits_view(&mut self) -> Value {
        let now = self.care_now();
        self.care.settle(now);
        let unit = self.backend.currency();
        let (cost, net) = self.hooks.session_texts(&unit);
        json!({ "limits": self.care.view(now, &cost, &net) })
    }

    /// The favourites drawer's list: a read the ledger counts as the drawer opening.
    fn read_favourites(&mut self) -> Value {
        self.hooks.observe_read("favourites");
        json!({
            "favourites": self.favourites.list(),
            "limit": favourites::LIMIT,
            "next_name": self.favourites.next_name(),
        })
    }

    /// The open table's listing reason when it offers no projection.
    fn projection_unavailable(&self) -> Option<String> {
        let table = self.snapshot.table.as_ref()?;
        let projection = &self.games.listing(&table.game)?.projection;
        (!projection.available).then(|| {
            projection
                .reason
                .clone()
                .unwrap_or_else(|| "No projection for this table".to_owned())
        })
    }

    /// Why Ultra is refused at this table: it needs Runs, so a table whose Runs are refused
    /// names its listing's Runs reason exactly ("Runs unavailable · rounds share a shoe",
    /// `UnavailableReason::message()`); a table whose Runs are only waiting for the composer
    /// says Ultra arrives with them.
    fn ultra_unavailable(&self) -> String {
        let runs = self
            .snapshot
            .table
            .as_ref()
            .and_then(|table| self.games.listing(&table.game))
            .and_then(|listing| listing.runs.reason.as_deref());
        runs.map(str::to_owned)
            .unwrap_or_else(|| "Ultra arrives with Runs; choose Normal or Turbo".to_owned())
    }

    /// Refuses to leave the current table while a Run, a round or an obligation holds it.
    fn may_leave_table(&self) -> Result<(), Refusal> {
        if self.open_run.is_some() {
            return Err(run_open());
        }
        if let Some(intent) = self.snapshot.intent {
            return Err(Refusal::new(
                "round_in_flight",
                format!("Round {intent} is still in flight; finish it before leaving the table"),
                None,
            ));
        }
        if let Some(reason) = self.table.as_ref().and_then(|table| table.obligation()) {
            return Err(Refusal::new("obligation", reason, None));
        }
        Ok(())
    }

    /// The seat a table-drawn game plays at; a ledger-drawn game has none.
    fn seat_for(
        &mut self,
        game: &str,
        table: &dyn GameModule,
        draws: Draws,
    ) -> Result<Option<crate::seat::TableSeat>, Refusal> {
        match draws {
            Draws::Ledger => Ok(None),
            Draws::Table => {
                let seat = self
                    .backend
                    .seat(self.identity.id)
                    .ok_or_else(|| Refusal::new("table_unavailable", NOT_ON_THIS_NETWORK, None))?;
                // The ledger must admit the table's smallest book; nothing is emitted otherwise.
                table.admits_smallest_book(&seat).map_err(|refusal| {
                    Refusal::new("table_unavailable", refused_on_this_ledger(&refusal), None)
                })?;
                let generation = Rc::clone(self.generations.entry(game.to_owned()).or_default());
                Ok(Some(seat.at(game, generation)))
            }
        }
    }

    /// The ledger the opened table plays on, refused when it is malformed.
    fn checked_ledger(
        &self,
        game: &str,
        table: &dyn GameModule,
    ) -> Result<crate::hooks::Ledger, Refusal> {
        let ledger = self
            .games
            .attached_ledger(game)
            .cloned()
            .unwrap_or_else(|| table.hooks());
        if let Err(errors) = ledger.check() {
            return Err(Refusal::new(
                "table_unavailable",
                format!(
                    "This table's ledger is malformed: {}",
                    errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
                None,
            ));
        }
        Ok(ledger)
    }

    /// The Run offer a table opens with: only a ledger-drawn table whose Runs the economy
    /// prices commits them, because the Run executor plays a Run's rounds through the ledger.
    fn run_offer(&self, game: &str, draws: Draws) -> Option<RunOffer> {
        let offered = draws == Draws::Ledger
            && self
                .games
                .listings()
                .any(|listing| listing.game == game && listing.runs.available);
        let ceiling = self.backend.run_ceiling();
        (offered && ceiling > 0).then_some(RunOffer {
            committable: ceiling,
            projectable: craps_terminal::economy::run_projection::MAX_RUNS,
        })
    }

    /// The opening steps a table shows before any round: its shoe and game state.
    fn emit_opening(&mut self, opening: Vec<Step>) {
        for step in opening {
            match step {
                Step::Shoe { view, .. } => self.emit(EventBody::Shoe {
                    view,
                    reveal_at: None,
                }),
                Step::GameState { state, .. } => self.emit(EventBody::GameState {
                    state,
                    reveal_at: None,
                }),
                other => debug_assert!(false, "not an opening step: {other:?}"),
            }
        }
    }

    fn open(&mut self, game: &str) -> Result<Value, Refusal> {
        self.may_leave_table()?;
        let mut table = self.games.open(game)?;
        let draws = table.draws();
        let seat = self.seat_for(game, table.as_ref(), draws)?;
        let available = self.read_account()?.available;
        // The table the session leaves closes before the new one opens, so a game that keeps
        // the identity's table across openings (its lineage) hands it on.
        self.table = None;
        let mut info = table.open(OpenContext {
            spendable: available,
            backend: self.backend.name().into(),
            unit: self.backend.currency(),
            seat,
        });
        info.runs = self.run_offer(game, draws);
        let keeps_rate = table.has_rate(self.snapshot.rate);
        let ledger = self.checked_ledger(game, table.as_ref())?;
        let floors = [Rate::Normal, Rate::Turbo, Rate::Ultra]
            .into_iter()
            .filter(|rate| table.has_rate(*rate))
            .map(|rate| (rate, table.reveal_after_ms("", rate)))
            .collect();
        let opening = table.opening();
        let selected = table
            .selected_chip()
            .filter(|chip| info.chips.first() != Some(chip));
        let printed = table.printed();
        self.table = Some(table);
        self.care.begin(self.care_now());
        self.emit(EventBody::TableOpened {
            table: info,
            balance: available,
            printed,
        });
        if let Some(chip) = selected {
            self.emit(EventBody::ChipSelected { chip });
        }
        self.hooks.table(ledger, floors);
        self.price_quote_line();
        self.publish_caught_up();
        self.emit_opening(opening);
        // The session's rate carries to the new table when its cadence has it.
        if !keeps_rate {
            self.emit(EventBody::RateChanged { rate: Rate::Normal });
        }
        Ok(json!({ "game": game }))
    }

    fn edit(&mut self, command: &GameCommand) -> Result<Value, Refusal> {
        let table = self.table.as_mut().ok_or_else(no_table)?;
        let Edit { events, detail } = table.command(command)?;
        for body in events {
            self.emit(body);
        }
        Ok(detail)
    }

    /// The hover tooltip: the target as the table describes it, its live maximum under
    /// the table and the ledger, the selected chip's cost there alone, and whether the
    /// book with that chip added would be admitted now.
    fn quote_target(&mut self, target: &str) -> Result<Value, Refusal> {
        let target_id = target;
        // S27: the tag is the economy's price now, never a price kept from an earlier state,
        // and a staked target's is its staked amount's.
        let amount = self.staked(target);
        self.price_target(target, amount);
        let table = self.table.as_ref().ok_or_else(no_table)?;
        let view = table.target_quote(target)?;
        let backend_error = |error: BackendError| backend_refusal(&error);
        let cost = self
            .backend
            .quote(self.identity.id, &view.alone, table.rules())
            .map_err(backend_error)?;
        // A table that owns its admission reads both on its own draw and book (CR-34).
        let own = table.target_admission(target);
        // The ledger's limit is of the target's own leg (`GameModule::target_limit_request`).
        let ledger = match &own {
            Some(own) => own.live_limit.clone()?,
            None => {
                let limit_request = table.target_limit_request(target);
                self.backend
                    .live_limit(
                        self.identity.id,
                        limit_request.as_ref().unwrap_or(&view.alone),
                        table.rules(),
                    )
                    .map_err(backend_error)?
            }
        };
        // The table's own refusal of the placement answers first; only an accepted
        // placement's admission is read (and can fail).
        let admitted = match (&view.added, own) {
            (Err(refusal), _) => Err(refusal.clone()),
            (Ok(_), Some(own)) => Ok(own.admissibility?),
            (Ok(request), None) => Ok(self
                .backend
                .quote(self.identity.id, request, table.rules())
                .map_err(backend_error)?
                .admissibility),
        };
        let admissibility = match admitted {
            Err(refusal) => json!({"refused": refusal}),
            Ok(Admissibility::Ok) => json!({"ok": true}),
            Ok(Admissibility::Refused(refusal)) => json!({"refused": ledger_refusal(refusal)}),
        };
        // A bundle's house verdict on the would-be book is this one when the table admitted it.
        let house = view.added.is_ok().then(|| admissibility.clone());
        // The most the target can still take: its own room under the table (maximum,
        // balance, table limit) and the ledger's live single-bet limit, less its stake.
        let ledger_room = (ledger.stake - view.stake).max(0);
        let edge = self.hooks.edge(target, amount);
        let (live_maximum, live_rule) = if ledger_room < view.room {
            (ledger_room, ledger.rule)
        } else {
            (view.room, view.room_rule.to_owned())
        };
        let mut target = json!({
            "id": view.id,
            "name": view.name,
            "payout": view.payout,
            "stake": view.stake,
            "chip": view.chip,
            "limit": view.limit,
            "live_maximum": live_maximum,
            "live_rule": live_rule,
            "cost": {
                "stake": cost.stake,
                "fees": cost.fees,
                "expected_cost": cost.expected_cost,
                "credit": cost.credit,
            },
            "admissibility": admissibility,
        });
        if let (Some(line), Some(fields)) = (view.payout_line, target.as_object_mut()) {
            fields.insert("payout_line".into(), Value::String(line));
        }
        if let (Some(bundle), Some(fields)) =
            (table.bundle_quote(target_id), target.as_object_mut())
        {
            fields.insert(
                "bundle".into(),
                self.bundle_view(&bundle, table.rules(), house)?,
            );
        }
        // S21: the target's own price, for its tag.
        if let Some(edge) = edge {
            target["edge"] = Value::String(edge);
        }
        Ok(json!({ "target": target }))
    }

    /// A bundle quote's reply (MB-30): the table's amounts, the ledger's cost of the bundle
    /// alone and the house's verdict on the would-be book (`house`, when the target view
    /// already asked it), each `null` where the table could not build that book. Beside the
    /// table's own rooms, `room.house` is the stake the house would still admit on top of
    /// the would-be book ([`BundleQuote::house_room`]).
    fn bundle_view(
        &self,
        bundle: &BundleQuote,
        rules: &dyn ValidateBook,
        house: Option<Value>,
    ) -> Result<Value, Refusal> {
        let backend_error = |error: BackendError| backend_refusal(&error);
        let cost = match &bundle.alone {
            Some(request) => {
                let cost = self
                    .backend
                    .quote(self.identity.id, request, rules)
                    .map_err(backend_error)?;
                json!({
                    "stake": cost.stake,
                    "fees": cost.fees,
                    "expected_cost": cost.expected_cost,
                    "credit": cost.credit,
                })
            }
            None => Value::Null,
        };
        let house = match (house, &bundle.after) {
            (Some(house), _) => house,
            (None, Some(request)) => match self
                .backend
                .quote(self.identity.id, request, rules)
                .map_err(backend_error)?
                .admissibility
            {
                Admissibility::Ok => json!({"ok": true}),
                Admissibility::Refused(refusal) => json!({"refused": ledger_refusal(refusal)}),
            },
            (None, None) => Value::Null,
        };
        let mut room: serde_json::Map<String, Value> = bundle
            .room
            .iter()
            .map(|(rule, room)| ((*rule).to_owned(), json!(room)))
            .collect();
        let admitted = house.get("ok").is_some();
        room.insert(
            "house".into(),
            json!(bundle.house_room(admitted, |request| {
                self.backend
                    .quote(self.identity.id, request, rules)
                    .map(|quote| matches!(quote.admissibility, Admissibility::Ok))
                    .map_err(backend_error)
            })?),
        );
        Ok(json!({
            "count": bundle.count,
            "price": bundle.price,
            "stake": bundle.stake,
            "cost": cost,
            "count_after": bundle.count_after,
            "total_after": bundle.total_after,
            "room": room,
            "house": house,
        }))
    }

    fn book_quote(&self) -> Result<QuoteView, Refusal> {
        let table = self.table.as_ref().ok_or_else(no_table)?;
        if let Some(quote) = table.quote_plan() {
            return quote;
        }
        let request = table.quote_request()?;
        self.backend
            .quote(self.identity.id, &request, table.rules())
            .map_err(|error| backend_refusal(&error))
    }

    fn quote(&mut self) -> Result<Value, Refusal> {
        let quote = self.book_quote()?;
        let admissibility = match &quote.admissibility {
            Admissibility::Ok => json!({"ok": true}),
            Admissibility::Refused(refusal) => json!({"refused": {
                "reason": refusal.reason,
                "rule": refusal.rule,
                "live_limit": refusal.live_limit,
            }}),
        };
        let slip = self.hooks.slip(
            &quote.expected_cost,
            quote.stake,
            quote.fees,
            self.pays(),
            &self.backend.currency(),
        );
        let mut reply = json!({"quote": {
            "quote_id": quote.quote_id,
            "stake": quote.stake,
            "fees": quote.fees,
            "expected_cost": quote.expected_cost,
            "credit": quote.credit,
            "max_profit": quote.max_profit,
            "minimum_stake": quote.minimum_stake,
            "admissibility": admissibility,
            "eligibility": quote.eligibility,
            "unpriced": quote.unpriced,
            "shape_limits": {
                "legs": quote.shape.legs,
                "distinct_returns": quote.shape.distinct_returns,
            },
        }});
        // S21: the book's receipt.
        if let Some(slip) = slip {
            reply["quote"]["slip"] = json!(slip);
        }
        self.price_quote_line();
        Ok(reply)
    }

    /// What a win pays, for a book on one target: the table's own payout for it.
    fn pays(&self) -> Option<String> {
        let mut staked = self.snapshot.book.iter().filter(|(_, stake)| **stake > 0);
        let (target, _) = staked.next()?;
        if staked.next().is_some() {
            return None;
        }
        let view = self.table.as_ref()?.target_quote(target).ok()?;
        Some(view.payout_line.map_or_else(
            || format!("{} to 1", view.payout),
            |line| line.replace(':', " to "),
        ))
    }

    /// Prices the quote line's targets still unpriced (one chip on each alone) and the
    /// book's staked targets still unpriced at their staked amounts, as the economy quotes
    /// them. A target the table or the economy cannot quote now stays unpriced (and off the
    /// line) until a later reply can.
    fn price_quote_line(&mut self) {
        if self.table.is_none() {
            return;
        }
        let mut targets: Vec<(String, i64)> = self
            .hooks
            .unpriced_targets()
            .into_iter()
            .map(|target| (target, 0))
            .collect();
        targets.extend(
            self.hooks
                .unpriced(self.snapshot.book.iter().filter(|(_, stake)| **stake > 0)),
        );
        for (target, amount) in targets {
            self.price_target(&target, amount);
        }
        self.price_lone_bet();
    }

    /// `target`'s stake in the current book (0: unstaked).
    fn staked(&self, target: &str) -> i64 {
        self.snapshot
            .book
            .get(target)
            .copied()
            .filter(|stake| *stake > 0)
            .unwrap_or(0)
    }

    /// At a table that quotes no target alone, a book of one bet is priced whole: the book's
    /// quote is that bet's price (read afresh each reply, as the table's state moves it).
    fn price_lone_bet(&mut self) {
        let mut staked = self.snapshot.book.iter().filter(|(_, stake)| **stake > 0);
        let lone = match (staked.next(), staked.next()) {
            (Some((target, stake)), None) if !self.hooks.has_target_price(target, *stake) => {
                Some(target.clone())
            }
            _ => None,
        };
        let priced = lone.and_then(|target| {
            let table = self.table.as_ref()?;
            let request = table.quote_request().ok()?;
            let quote = self
                .backend
                .quote(self.identity.id, &request, table.rules())
                .ok()?;
            Some((target, quote.expected_cost, quote.stake))
        });
        self.hooks.price_lone_bet(priced);
    }

    /// Prices `target` alone at `amount` as the economy quotes it, for its tag; a target the
    /// table or the economy cannot quote alone stays unpriced.
    ///
    /// At amount 0 (the quote line, an unstaked target) it is one chip alone. One chip may sit
    /// below the table's minimum, so the economy quotes a few chips there instead. A staked
    /// target is quoted at its staked amount alone (S27 item 3), since the edge can depend on
    /// the amount (Banker's truncated commission): the table's own staked book
    /// (`GameModule::staked_alone`, for a table that raises a lone chip to the target's
    /// minimum) or else the chip's leg of its one-chip book (its last leg at the chip; a side
    /// bet's context legs keep theirs) carries the amount. A table whose one-chip book has no
    /// leg at the chip and that builds no staked book, or a staked amount the economy cannot
    /// quote alone (below the table's minimum: such a book is never admitted), keeps the
    /// one-chip price.
    fn price_target(&mut self, target: &str, amount: i64) {
        let Some(table) = self.table.as_ref() else {
            return;
        };
        let Ok(view) = table.target_quote(target) else {
            return;
        };
        let mut requests = Vec::new();
        if amount > 0 {
            if let Some(request) = table.staked_alone(target, amount) {
                requests.push(request);
            } else {
                let mut staked = view.alone.clone();
                let chip_leg = staked
                    .legs
                    .iter_mut()
                    .rev()
                    .find(|leg| leg.stake.0 == view.chip);
                if let Some(leg) = chip_leg {
                    leg.stake.0 = amount;
                    requests.push(staked);
                }
            }
        }
        requests.extend([1, 2, 10, 100].into_iter().map(|chips| {
            let mut alone = view.alone.clone();
            for leg in &mut alone.legs {
                leg.stake.0 = leg.stake.0.saturating_mul(chips);
            }
            alone
        }));
        for request in requests {
            if let Ok(quote) = self
                .backend
                .quote(self.identity.id, &request, table.rules())
            {
                self.hooks
                    .price_target(target, amount, &quote.expected_cost, quote.stake);
                break;
            }
        }
    }

    fn commit(&mut self, quote_id: Option<&str>) -> Result<Value, Refusal> {
        if self.held.is_some() {
            return self.catch_up();
        }
        self.admit_care()?;
        let table = self.table.as_ref().ok_or_else(no_table)?;
        if self.open_run.is_some() {
            return Err(run_open());
        }
        if let Some(intent) = self.snapshot.intent {
            return Err(Refusal::new(
                "commit_in_flight",
                format!("Book {intent} is still in flight; one commit at a time per session"),
                Some(0),
            ));
        }
        // A table-drawn game submits its own ordered books, possibly none when only
        // accepted contracts ride. Bind any seen token to that complete plan.
        let request = match table.draws() {
            Draws::Table => None,
            Draws::Ledger => Some(table.quote_request()?),
        };
        if let Some(expected) = quote_id {
            let quote = self.book_quote()?;
            if quote.quote_id != expected {
                return Err(Refusal::new(
                    "quote_changed",
                    "The book's quote changed since it was seen; quote again",
                    None,
                ));
            }
        }
        // Publish old draws before this commit, so its credit cannot clear the new book.
        // Keep the normal committed/refused lifecycle if a payable is still owed.
        let recovery = self.recover_payables();
        let table = self.table.as_mut().ok_or_else(no_table)?;
        let book = table.commit()?;
        // The game's rules changed the book at commit: the felt shows the book committed,
        // and what it no longer stakes is spendable again at once.
        if book != self.snapshot.book {
            let total_bet: i64 = book.values().sum();
            self.emit(EventBody::BookChanged {
                command: "submit".into(),
                book: book.clone(),
                // The open ledger books still hold what they held before this commit.
                locked: self.snapshot.locked.clone(),
                total_bet,
                balance: self.snapshot.balance + (self.snapshot.total_bet - total_bet),
                reveal_at: None,
            });
        }
        let intent = self.next_intent;
        self.next_intent += 1;
        let at = (self.presentation)();
        let rate = self.snapshot.rate;
        self.emit(EventBody::Committed {
            intent,
            stake: book.values().sum(),
            book,
            at,
            rate,
        });
        if let Err(refusal) = recovery {
            self.refuse_intent(intent, refusal.clone());
            return Err(refusal);
        }
        let table = self.table.as_mut().ok_or_else(no_table)?;
        if table.draws() == Draws::Table {
            let steps = match table.play_round(intent, rate) {
                Ok(steps) => steps,
                Err(refusal) => {
                    self.refuse_intent(intent, refusal.clone());
                    return Err(refusal);
                }
            };
            let mut round = Round::of(intent, at, &steps);
            for step in steps {
                self.emit_step(&mut round, step)?;
            }
            if self.snapshot.phase == Phase::Deciding {
                self.deciding = Some(round);
            } else if self.snapshot.phase == Phase::Committed
                && self.snapshot.intent == Some(intent)
                && self.snapshot.run.is_none()
            {
                // Accepted and not settled: the round stays committed until the economy
                // settles its book.
                round.rate = Some(rate);
                self.held = Some(round);
            }
            return Ok(json!({ "intent": intent }));
        }
        let request = request.ok_or_else(no_table)?;
        let admitted = self.backend.admit(self.identity.id, &request);
        let lifecycle = match admitted {
            Ok(backend_intent) => self.backend.lifecycle(backend_intent),
            Err(error) => {
                let refusal = backend_refusal(&error);
                self.refuse_intent(intent, refusal.clone());
                return Err(refusal);
            }
        };
        self.follow(intent, at, rate, lifecycle, None)?;
        Ok(json!({ "intent": intent }))
    }

    /// S21: a reached voluntary limit, or a reality check waiting, refuses new exposure, never
    /// money already at stake (CR-29). A commit that adds no exposure beyond obligations
    /// already admitted (an owed payout collected, locked contracts played out) goes on; any
    /// other is refused once the seat's owed payables are collected, with nothing new
    /// committed.
    fn admit_care(&mut self) -> Result<(), Refusal> {
        let Some(table) = self.table.as_ref() else {
            return Ok(());
        };
        let covered = table.adds_no_exposure();
        let Err(refusal) = self.care.admit(self.care_now()) else {
            return Ok(());
        };
        if covered {
            return Ok(());
        }
        // A payable that still cannot settle stays owed for the next commit. None is
        // recovered while a Run or a commit is open, so no credit lands in an open round.
        if self.open_run.is_none() && self.snapshot.intent.is_none() {
            let _ = self.recover_payables();
        }
        Err(refusal)
    }

    /// Commit on a held round: settles the book the economy accepted and could not settle,
    /// with its frozen draw, revealed from now; no new book is committed. While the economy
    /// still cannot, the commit is refused `round_unsettled` and the round stays held.
    fn catch_up(&mut self) -> Result<Value, Refusal> {
        let table = self.table.as_mut().ok_or_else(no_table)?;
        let steps = match table.catch_up() {
            Some(Ok(steps)) => steps,
            Some(Err(refusal)) => return Err(refusal),
            None => {
                return Err(Refusal::new(
                    "round_unsettled",
                    "The committed round has not settled",
                    None,
                ))
            }
        };
        let Some(mut round) = self.held.take() else {
            return Err(no_table());
        };
        let intent = round.intent;
        round.at = (self.presentation)();
        round.revealed = round.at;
        round.recovered = true;
        let first = self.events.len();
        for step in steps {
            self.emit_step(&mut round, step)?;
        }
        if let Some(opening) = self.events.get(first) {
            self.recoveries.push(opening.seq);
        }
        Ok(json!({ "intent": intent }))
    }

    /// Emits a ledger-drawn book's lifecycle as round steps: the drawn native round is read
    /// by the game, and its Result revealed at `rate` after the Commit at `at`.
    ///
    /// `run` is the Run the book is a round of, with whether it is finishing (revealed at
    /// once): its outcome is read without settling the felt, whose book stays committed.
    /// Returns the round's net and when its Result is revealed.
    fn follow(
        &mut self,
        intent: u64,
        at: u64,
        rate: Rate,
        lifecycle: Vec<Lifecycle>,
        run: Option<bool>,
    ) -> Result<(i64, u64), Refusal> {
        let mut round = Round::new(intent, at, run);
        for step in lifecycle {
            let step = match step {
                Lifecycle::Accepted {
                    book_id,
                    quote_id,
                    stake,
                    fees,
                    expected_cost,
                    credit,
                    max_profit,
                    run: reference,
                } => Step::Accepted {
                    book_id,
                    quote_id,
                    stake,
                    fees,
                    expected_cost,
                    credit,
                    max_profit,
                    run: reference,
                },
                Lifecycle::Refused(refusal) => Step::Refused(refusal),
                Lifecycle::OutcomeDetermined(drawn) => {
                    let table = self.table.as_mut().ok_or_else(no_table)?;
                    let (outcome, returns) = match run {
                        Some(_) => table.run_outcome(&drawn)?,
                        None => table.outcome(&drawn)?,
                    };
                    let offset_ms = if run == Some(true) {
                        0
                    } else {
                        table.reveal_after_ms(&round.book_id, rate)
                    };
                    Step::Outcome {
                        outcome,
                        returns,
                        offset_ms,
                    }
                }
                Lifecycle::Settled {
                    gross,
                    paid_now,
                    queued,
                } => Step::Settled {
                    book_id: None,
                    gross,
                    paid_now,
                    queued,
                    offset_ms: None,
                },
                Lifecycle::Credited { available } => Step::Credited {
                    available,
                    offset_ms: None,
                },
            };
            self.emit_step(&mut round, step)?;
        }
        Ok((round.net, round.revealed))
    }

    /// Emits one step of a committed round as its public event, however the round was
    /// drawn: its admission (counted against the identity's Σ-max-profit hour unless it is
    /// a Run's round, which a Run charged when it started), the game's state and outcome
    /// (stamped with when they are revealed), settlement (with the round's net) and credit;
    /// a refusal releases the book.
    fn emit_step(&mut self, round: &mut Round, step: Step) -> Result<(), Refusal> {
        let intent = round.intent;
        match step {
            accepted @ Step::Accepted { .. } => self.emit_accepted(round, accepted),
            Step::Refused(refusal) => {
                let refusal = ledger_refusal(refusal);
                self.refuse_intent(intent, refusal.clone());
                return Err(refusal);
            }
            Step::GameState { state, offset_ms } => self.emit(EventBody::GameState {
                state,
                reveal_at: offset_ms.map(|offset| round.at + offset),
            }),
            Step::Dealt {
                spot,
                index,
                card,
                offset_ms,
            } => self.emit(EventBody::Dealt {
                intent,
                spot,
                index,
                card,
                reveal_at: round.at + offset_ms,
            }),
            Step::Turned {
                spot,
                index,
                card,
                offset_ms,
            } => self.emit(EventBody::Turned {
                intent,
                spot,
                index,
                card,
                reveal_at: round.at + offset_ms,
            }),
            Step::Shoe { view, offset_ms } => self.emit(EventBody::Shoe {
                view,
                reveal_at: offset_ms.map(|offset| round.at + offset),
            }),
            Step::Outcome {
                outcome,
                returns,
                offset_ms,
            } => self.emit_outcome(round, outcome, returns, offset_ms),
            Step::Settled {
                book_id,
                gross,
                paid_now,
                queued,
                offset_ms,
            } => self.emit_settled(round, book_id, gross, paid_now, queued, offset_ms),
            Step::Offered { offers } => self.emit(EventBody::Offered {
                intent: Some(intent),
                offers,
                revision: round.revision,
            }),
            Step::StakeAdded { amount, kind } => self.emit_stake_added(round, amount, kind),
            Step::Credited {
                available,
                offset_ms,
            } => {
                let after = self.table.as_mut().map_or_else(Vec::new, |table| {
                    table.credited(available);
                    table.after_movement()
                });
                self.emit(EventBody::Credited {
                    intent,
                    balance: available,
                    reveal_at: offset_ms.map(|offset| round.at + offset),
                });
                // R10: what the credit changed at the table (a lowered chip), in the round's reply.
                for event in after {
                    self.emit(event);
                }
            }
            Step::Carried {
                book,
                locked,
                total_bet,
                balance,
                offset_ms,
            } => self.emit(EventBody::BookChanged {
                command: "carry".into(),
                book,
                locked,
                total_bet,
                balance,
                reveal_at: offset_ms.map(|offset| round.at + offset),
            }),
        }
        self.bind_payables();
        Ok(())
    }

    /// Retain the original public intent and charge on every payable, across table opens.
    fn bind_payables(&self) {
        if let Some(seat) = self.backend.seat(self.identity.id) {
            for (book, &(intent, stake)) in &self.charged {
                seat.bind_payable(book, intent, stake);
            }
        }
    }

    /// Publish all successful retries, including those before a later retry failed, and
    /// every book the economy's catch-up settled. A normal credit closes its old round; the
    /// existing carry event restores today's book.
    fn recover_payables(&mut self) -> Result<(), Refusal> {
        let Some(seat) = self.backend.seat(self.identity.id) else {
            return Ok(());
        };
        self.bind_payables();
        let result = seat.settle_owed();
        let mut recovered: Vec<RecoveredPayable> = seat
            .take_recovered()
            .into_iter()
            .map(RecoveredPayable::from)
            .collect();
        recovered.extend(self.take_caught_up(&seat));
        self.publish_recovered(recovered);
        result
    }

    /// Publishes the books the economy's catch-up settled for this identity (S14-B2), such as
    /// a hand an earlier session left accepted that the account read before `table_opened`
    /// settled: each as its own recovery, `settled` naming the book (its net against what the
    /// book was charged) then `credited`, through the session's settlement bookkeeping. Only
    /// between rounds: a round in flight, or a Run, keeps them for a later reply, so its
    /// `credited` closes no round of theirs.
    fn publish_caught_up(&mut self) {
        if self.table.is_none() || self.snapshot.intent.is_some() || self.open_run.is_some() {
            return;
        }
        let Some(seat) = self.backend.seat(self.identity.id) else {
            return;
        };
        let recovered = self.take_caught_up(&seat);
        self.publish_recovered(recovered);
    }

    /// The seat's caught-up books this session publishes now (S43). The core is their one
    /// publisher. A book the session accepted is its own: once published (by its round, its
    /// payable or its game) the record is acknowledged; until then it stays for that
    /// publication, so a read, a refused edit or a deferral never drops it. A book another
    /// live session accepted stays for that session. Any other book is a recovery.
    fn take_caught_up(&self, seat: &TableSeat) -> Vec<RecoveredPayable> {
        seat.take_caught_up(&self.publisher, |book| {
            if self.settled_books.contains(book) {
                Ownership::Published
            } else if self.charged.contains_key(book) {
                Ownership::Pending
            } else {
                Ownership::Unowned
            }
        })
    }

    /// The session published `book`'s settlement: it is no longer charged, and its claim and
    /// any caught-up record of it end (S43).
    fn published(&mut self, book: &str) {
        self.charged.remove(book);
        self.settled_books.insert(book.to_owned());
        if let Some(seat) = self.backend.seat(self.identity.id) {
            seat.release(book);
        }
    }

    /// Emits each recovered book once. A paid payable keeps its original intent and charge;
    /// a book the catch-up settled ([`Self::take_caught_up`]) takes an intent of its own.
    fn publish_recovered(&mut self, recovered: Vec<RecoveredPayable>) {
        for recovered in recovered {
            let intent = recovered.intent.unwrap_or_else(|| {
                let intent = self.next_intent;
                self.next_intent += 1;
                intent
            });
            let book = self.snapshot.book.clone();
            let locked = self.snapshot.locked.clone();
            let total_bet = self.snapshot.total_bet;
            let reserved = self
                .table
                .as_ref()
                .and_then(|table| table.reserved())
                .unwrap_or_else(|| self.snapshot.reserved());
            self.published(&recovered.book);
            self.emit(EventBody::Settled {
                intent,
                book_id: Some(recovered.book),
                gross: recovered.gross,
                paid_now: recovered.payout.paid_now.0,
                queued: recovered.payout.queued.0,
                net: recovered.gross - recovered.stake,
                reveal_at: None,
            });
            if let Some(table) = self.table.as_mut() {
                table.credited(recovered.available);
            }
            self.emit(EventBody::Credited {
                intent,
                balance: recovered.available,
                reveal_at: None,
            });
            if !book.is_empty() {
                self.emit(EventBody::BookChanged {
                    command: "carry".into(),
                    book,
                    locked,
                    total_bet,
                    balance: recovered.available - reserved,
                    reveal_at: None,
                });
            }
        }
    }

    /// A book the ledger accepted: what it charged (stake and fees) until it settles, and
    /// its count against the identity's Σ-max-profit hour unless a Run already charged it.
    fn emit_accepted(&mut self, round: &mut Round, step: Step) {
        let Step::Accepted {
            book_id,
            quote_id,
            stake,
            fees,
            expected_cost,
            credit,
            max_profit,
            run,
        } = step
        else {
            return;
        };
        self.charged
            .insert(book_id.clone(), (round.intent, stake + fees));
        if let Some(seat) = self.backend.seat(self.identity.id) {
            seat.claim(&book_id, &self.publisher);
        }
        round.book_id.clone_from(&book_id);
        let now = self.clock.now().0;
        self.usage
            .count(now, if round.run.is_some() { 0 } else { max_profit });
        self.emit(EventBody::Accepted {
            intent: round.intent,
            book_id,
            quote_id,
            stake,
            fees,
            expected_cost,
            credit,
            run,
        });
    }

    /// A decision's added principal: it counts against the round's net like its stake.
    fn emit_stake_added(&mut self, round: &mut Round, amount: i64, kind: String) {
        self.charged
            .entry(round.book_id.clone())
            .or_insert((round.intent, 0))
            .1 += amount;
        self.emit(EventBody::StakeAdded {
            intent: round.intent,
            book_id: round.book_id.clone(),
            amount,
            kind,
        });
    }

    /// The round's outcome, kept in the identity's history for the statistics drawer and
    /// revealed `offset_ms` after the round's stage anchor.
    fn emit_outcome(
        &mut self,
        round: &mut Round,
        outcome: Value,
        returns: PublicBook,
        offset_ms: u64,
    ) {
        round.revealed = round.at + offset_ms;
        if let Some(info) = &self.snapshot.table {
            let spins = self.spins.entry(info.game.clone()).or_default();
            spins.push_front(outcome.clone());
            spins.truncate(SPINS_KEPT);
        }
        self.emit(EventBody::OutcomeDetermined {
            intent: round.intent,
            outcome,
            returns,
            reveal_at: round.revealed,
            reveal_from: round.recovered.then_some(round.at),
            recovered_rate: round.recovered.then_some(round.rate).flatten(),
            recovered_book_id: round
                .recovered
                .then(|| round.book_id.clone())
                .filter(|id| !id.is_empty()),
        });
    }

    /// A book settled: its net is the gross less everything it was charged, added stakes
    /// included, summed into the round's net over the books it settles.
    fn emit_settled(
        &mut self,
        round: &mut Round,
        book_id: Option<String>,
        gross: i64,
        paid_now: i64,
        queued: i64,
        offset_ms: Option<u64>,
    ) {
        let book = book_id.unwrap_or_else(|| round.book_id.clone());
        let charged = self.charged.get(&book).map_or(0, |&(_, amount)| amount);
        self.published(&book);
        let net = gross - charged;
        round.net += net;
        self.emit(EventBody::Settled {
            intent: round.intent,
            book_id: round.names_books.then_some(book),
            gross,
            paid_now,
            queued,
            net,
            reveal_at: offset_ms.map(|offset| round.at + offset),
        });
    }

    /// Every check a Run passes before anything is written, in order; the book, the
    /// projection it is bound to, the backend's Run quote and the rate it starts at.
    fn check_run(
        &mut self,
        runs: u32,
        projection_id: &str,
    ) -> Result<(QuoteRequest, Issued, RunQuoteView, Rate), Refusal> {
        let table = self.table.as_ref().ok_or_else(no_table)?;
        if self.open_run.is_some() {
            return Err(run_open());
        }
        if let Some(intent) = self.snapshot.intent {
            return Err(Refusal::new(
                "commit_in_flight",
                format!("Book {intent} is still in flight"),
                Some(0),
            ));
        }
        let offer = self
            .snapshot
            .table
            .as_ref()
            .and_then(|info| info.runs)
            .ok_or_else(|| Refusal::new("runs_unavailable", "This table commits no Runs", None))?;
        // S21: a reached voluntary limit, or a reality check waiting, starts no Run.
        self.care.admit(self.care_now())?;
        if runs == 0 || runs > offer.committable {
            return Err(Refusal::new(
                "run_length",
                format!(
                    "A committed Run is 1 to {} rounds here; longer Runs are projected only",
                    offer.committable
                ),
                Some(i64::from(offer.committable)),
            ));
        }
        let request = table.quote_request()?;
        let now = self.clock.now().0;
        let expected = projection::id_of(&ProjectionRequest {
            book: request.clone(),
            runs,
        });
        let issued = self
            .issued
            .iter()
            .find(|issued| issued.id == projection_id)
            .filter(|issued| {
                Some(&issued.id) == expected.as_ref()
                    && now - issued.at <= run::PROJECTION_TTL_SECONDS
            })
            .cloned()
            .ok_or_else(|| {
                Refusal::new(
                    "quote_changed",
                    "Project this book and length again: a Run binds to a projection of the same book from the last 60 s",
                    None,
                )
            })?;
        if let Some(budget) = run::longest_run(self.budgets.longest_run, runs) {
            return Err(Refusal::budget(budget));
        }
        let quote = self
            .backend
            .quote_run(self.identity.id, &request, runs)
            .map_err(|error| backend_refusal(&error))?;
        if let Admissibility::Refused(refusal) = quote.admissibility {
            return Err(ledger_refusal(refusal));
        }
        self.usage
            .max_profit_fits(
                now,
                self.budgets.max_profit_per_edge_hour,
                quote.sum_max_profit,
            )
            .map_err(Refusal::budget)?;
        let rate = self.snapshot.rate;
        let slot = table.reveal_after_ms("", rate).max(1) + table.run_hold_ms(rate);
        self.usage
            .books_fit(
                now,
                self.budgets.books_per_edge_hour,
                run::rounds_this_hour(now, runs, slot),
            )
            .map_err(Refusal::budget)?;
        Ok((request, issued, quote, rate))
    }

    /// `run(runs, projection_id)`: checks the Run before anything is written (its length,
    /// its projection, the identity's budgets, then the backend's Run quote: funds, every
    /// round through A1–A8 and Σ max profit in A2's room), then starts it on the backend,
    /// which reserves its worst-case outlay, and locks the chips. Its rounds play on
    /// [`Self::tick`].
    fn start_run(
        &mut self,
        caller: &str,
        runs: u32,
        projection_id: &str,
    ) -> Result<Value, Refusal> {
        let (request, issued, quote, rate) = self.check_run(runs, projection_id)?;
        let now = self.clock.now().0;
        let started = self
            .backend
            .start_run(self.identity.id, &request, runs)
            .map_err(|error| backend_refusal(&error))?
            .map_err(ledger_refusal)?;
        let locked = self
            .table
            .as_mut()
            .ok_or_else(no_table)
            .and_then(|table| table.commit());
        if let Err(refusal) = locked {
            // The felt would not lock: the Run never plays, so its reservation goes back.
            let _ = self.backend.stop_run(self.identity.id);
            return Err(refusal);
        }
        self.usage.charge_run(now, quote.sum_max_profit);
        let at = (self.presentation)();
        let origin = Origin::of(caller);
        // Visibility is the open Run's: the page reports it only while its Run is open, so a
        // hidden flag left from an earlier Run would pause this one on a visible tab.
        self.hidden_since = None;
        self.open_run = Some(OpenRun {
            run: started.run,
            runs,
            played: 0,
            origin,
            expected_cost: quote.expected_cost.clone(),
            net: 0,
            band: issued.band.clone(),
            next_at: at,
            paused: false,
            finishing: false,
        });
        self.emit(EventBody::RunStarted {
            run: started.run,
            runs,
            rate,
            origin,
            projection_id: projection_id.to_owned(),
            stake: quote.stake,
            total_stake: quote.total_stake,
            expected_cost: quote.expected_cost,
            credit: quote.credit,
            worst_outlay: quote.worst_outlay,
            sum_max_profit: quote.sum_max_profit,
            reserved: started.reserved,
            at,
        });
        // The projection the Run is bound to, without what fetching it cost (a read's
        // measure, not the Run's).
        let mut projection = issued.reply;
        if let Some(fields) = projection.as_object_mut() {
            fields.remove("cost_ms");
            fields.remove("budget");
        }
        Ok(json!({ "run": started.run, "runs": runs, "projection": projection }))
    }

    fn pause_run(&mut self) -> Result<Value, Refusal> {
        let run = self.open_run.as_mut().ok_or_else(no_run)?;
        if run.paused {
            return Ok(json!({ "paused": true }));
        }
        run.paused = true;
        let (id, before_round) = (run.run, run.played + 1);
        self.emit(EventBody::RunPaused {
            run: id,
            before_round,
            reason: RunPause::Player,
        });
        Ok(json!({ "paused": true, "before_round": before_round }))
    }

    fn resume_run(&mut self) -> Result<Value, Refusal> {
        if self.pending_run_end.is_some() {
            return Err(run_end_pending());
        }
        if self.open_run.is_none() {
            return Err(no_run());
        }
        self.resume();
        Ok(json!({ "paused": false }))
    }

    /// A paused Run continues: its next round is due now at the earliest.
    fn resume(&mut self) {
        if self.pending_run_end.is_some() {
            return;
        }
        let now = (self.presentation)();
        let Some(run) = self.open_run.as_mut().filter(|run| run.paused) else {
            return;
        };
        run.paused = false;
        run.next_at = run.next_at.max(now);
        let (id, next_at) = (run.run, run.next_at);
        self.emit(EventBody::RunResumed { run: id, next_at });
    }

    fn finish_run(&mut self) -> Result<Value, Refusal> {
        if self.pending_run_end.is_some() {
            return Err(run_end_pending());
        }
        let run = self.open_run.as_mut().ok_or_else(no_run)?;
        if !run.finishing {
            run.finishing = true;
            run.paused = false;
            let id = run.run;
            self.emit(EventBody::RunFinishing { run: id });
        }
        Ok(json!({ "finishing": true }))
    }

    fn stop_run(&mut self) -> Result<Value, Refusal> {
        if let Some((ended, refusal)) = self.pending_run_end.clone() {
            let summary = self.end_run(ended, refusal)?;
            return Ok(json!({ "summary": summary }));
        }
        if self.open_run.is_none() {
            return Err(no_run());
        }
        self.backend
            .stop_run(self.identity.id)
            .map_err(|error| backend_refusal(&error))?;
        let summary = self.end_run(RunEnd::Stopped, None)?;
        Ok(json!({ "summary": summary }))
    }

    /// The writer's tab was hidden or shown. Showing it resumes a Run the hidden tab paused.
    fn presence(&mut self, hidden: bool) -> Value {
        let now = (self.presentation)();
        if hidden {
            self.hidden_since.get_or_insert(now);
        } else {
            self.hidden_since = None;
            let paused_hidden = self
                .snapshot
                .run
                .as_ref()
                .is_some_and(|run| run.paused == Some(RunPause::TabHidden));
            if paused_hidden {
                self.resume();
            }
        }
        json!({ "hidden": hidden })
    }

    fn run_step(&mut self, step: RunStep) -> Result<Value, Refusal> {
        if self.pending_run_end.is_some() {
            return Err(run_end_pending());
        }
        let run = self.open_run.as_mut().ok_or_else(no_run)?;
        match step {
            RunStep::HiddenPause => {
                run.paused = true;
                let (id, before_round) = (run.run, run.played + 1);
                self.emit(EventBody::RunPaused {
                    run: id,
                    before_round,
                    reason: RunPause::TabHidden,
                });
                Ok(json!({ "paused": true }))
            }
            RunStep::Round => self.run_round().or_else(|refusal| {
                // A round the server cannot finish ends the Run before the next one, so a
                // failing backend is never retried round after round.
                if self.pending_run_end.is_some() {
                    return Err(refusal);
                }
                if self.open_run.is_some() {
                    let _ = self.backend.stop_run(self.identity.id);
                    let summary = self.end_run(RunEnd::Refused, Some(refusal.clone()))?;
                    return Ok(json!({ "summary": summary }));
                }
                Err(refusal)
            }),
        }
    }

    /// Admits and plays the open Run's next round through the backend's Run session, as an
    /// ordinary book carrying its Run reference; a refusal before the round stops the Run.
    fn run_round(&mut self) -> Result<Value, Refusal> {
        let (runs, played, finishing) = {
            let run = self.open_run.as_ref().ok_or_else(no_run)?;
            (run.runs, run.played, run.finishing)
        };
        let now = self.clock.now().0;
        if played < runs {
            if let Err(budget) = self
                .usage
                .books_fit(now, self.budgets.books_per_edge_hour, 1)
            {
                self.backend
                    .stop_run(self.identity.id)
                    .map_err(|error| backend_refusal(&error))?;
                let summary = self.end_run(RunEnd::Refused, Some(Refusal::budget(budget)))?;
                return Ok(json!({ "summary": summary }));
            }
        }
        let step = self
            .backend
            .run_round(self.identity.id)
            .map_err(|error| backend_refusal(&error))?;
        match step {
            RunRoundStep::Played { index, lifecycle } => {
                let intent = self.next_intent;
                self.next_intent += 1;
                let at = (self.presentation)();
                let rate = self.snapshot.rate;
                let book = self.snapshot.book.clone();
                self.emit(EventBody::Committed {
                    intent,
                    stake: book.values().sum(),
                    book,
                    at,
                    rate,
                });
                let (net, revealed) = self.follow(intent, at, rate, lifecycle, Some(finishing))?;
                let hold = self
                    .table
                    .as_ref()
                    .map_or(0, |table| table.run_hold_ms(rate));
                let run = self.open_run.as_mut().ok_or_else(no_run)?;
                run.played = index;
                run.net += net;
                run.next_at = if run.finishing { at } else { revealed + hold };
                let (id, cumulative, next_at) = (run.run, run.net, run.next_at);
                self.emit(EventBody::RunRound {
                    run: id,
                    index,
                    intent,
                    net,
                    cumulative,
                    next_at,
                });
                if index >= runs {
                    // The session ends the Run once it is asked for a round past the last.
                    let after = self
                        .backend
                        .run_round(self.identity.id)
                        .map_err(|error| backend_refusal(&error))?;
                    let ended = if finishing {
                        RunEnd::Finished
                    } else {
                        RunEnd::Completed
                    };
                    let refusal = match after {
                        RunRoundStep::Complete => None,
                        RunRoundStep::Stopped { refusal, .. } => Some(ledger_refusal(refusal)),
                        RunRoundStep::Played { .. } => {
                            return Err(Refusal::new(
                                "backend_error",
                                "The ledger played a round past the Run's length",
                                None,
                            ))
                        }
                    };
                    let summary = self.end_run(
                        if refusal.is_some() {
                            RunEnd::Refused
                        } else {
                            ended
                        },
                        refusal,
                    )?;
                    return Ok(json!({ "round": index, "summary": summary }));
                }
                Ok(json!({ "round": index }))
            }
            RunRoundStep::Stopped { refusal, .. } => {
                let summary = self.end_run(RunEnd::Refused, Some(ledger_refusal(refusal)))?;
                Ok(json!({ "summary": summary }))
            }
            RunRoundStep::Complete => {
                let ended = if finishing {
                    RunEnd::Finished
                } else {
                    RunEnd::Completed
                };
                let summary = self.end_run(ended, None)?;
                Ok(json!({ "summary": summary }))
            }
        }
    }

    /// Ends the open Run: its reservation is released (by the backend's stop or its
    /// completion), the felt reopens with the book still on it, and the summary is emitted.
    fn end_run(&mut self, ended: RunEnd, refusal: Option<Refusal>) -> Result<RunSummary, Refusal> {
        if self.open_run.is_none() {
            return Err(no_run());
        }
        // The backend has already confirmed this ending. Never repeat that effect if the
        // account read fails; preserve the reason until a later Stop retries the read.
        self.pending_run_end = Some((ended, refusal.clone()));
        let available = self.read_account()?.available;
        self.pending_run_end = None;
        let run = self.open_run.take().ok_or_else(no_run)?;
        self.hidden_since = None;
        if let Some(table) = self.table.as_mut() {
            table.release();
            table.credited(available);
        }
        let unit = self.backend.currency();
        let expected = run::expected_net(&run.expected_cost, run.played, run.runs);
        let short = run.played < run.runs;
        let inside = run::inside(&run.band, run.played, run.net);
        let reason = refusal.as_ref().map_or_else(
            || "stopped by the player".to_owned(),
            |refusal| refusal.reason.clone(),
        );
        let before_round = short.then_some(run.played + 1);
        let text = run::sentence(
            run.runs,
            run.net,
            expected,
            inside,
            before_round.map(|before| (before, reason.as_str())),
            &unit,
        );
        let summary = RunSummary {
            runs: run.runs,
            played: run.played,
            net: run.net,
            expected: expected.map_or_else(|| "overflow".into(), run::ratio_text),
            inside,
            ended,
            before_round,
            refusal,
            available,
            text,
        };
        self.emit(EventBody::RunFinished {
            run: run.run,
            summary: summary.clone(),
        });
        Ok(summary)
    }

    /// The ledger did not take the committed book: the book stays and bets reopen.
    fn refuse_intent(&mut self, intent: u64, refusal: Refusal) {
        if let Some(table) = self.table.as_mut() {
            table.release();
        }
        self.emit(EventBody::Refused {
            command: "commit".into(),
            intent: Some(intent),
            refusal,
        });
    }
}

/// Whether `body` opens a round, or a decision stage of one: a page holds one at most.
fn opens_round(body: &EventBody) -> bool {
    matches!(
        body,
        EventBody::Committed { .. } | EventBody::Decided { .. }
    )
}

/// Whether `body` closes the round or stage open on a page: its credit, the ledger's refusal of
/// its intent, or the offers it waits on.
fn closes_round(body: &EventBody) -> bool {
    matches!(
        body,
        EventBody::Credited { .. }
            | EventBody::Refused {
                intent: Some(_),
                ..
            }
            | EventBody::Offered {
                intent: Some(_),
                ..
            }
    )
}

fn run_end_pending() -> Refusal {
    Refusal::new(
        "run_end_pending",
        "The Run ended; retry stop to finish its account read",
        None,
    )
}
