//! The node's projection worker and the identity's projection-CPU budget (spec "Identity
//! budgets", "Run Projection"; ADR 0005).
//!
//! [`Projector`] is the whole interface: [`Projector::project`] takes a book and a Run
//! Length and answers with the Run Projection, its `projection_id`, the EDGE the Run's
//! rounds would earn and what it cost. Behind it:
//!
//! - **one worker thread** per node (at `nice 19` on Linux), fed by a bounded queue: a full
//!   queue is refused as `projection_busy`, never queued without limit;
//! - **a cache** keyed by game, book digest, Run Length and public-state digest, so a book
//!   already projected costs nothing; legs are put in a canonical order first, so the same
//!   book in another order is the same entry;
//! - **the CPU meter**: each request the worker takes is charged the worker thread's own CPU
//!   time for it, in whole milliseconds (at least 1), refused or not; a cached answer is
//!   charged 0.
//!
//! The projection itself is the economy's `run_projection::project` (CM-20): its methods,
//! seeds, labels and refusals are used as published. Nothing here prices a Run: the figures
//! stay [`Analytic`](craps_terminal::economy::run_projection::Analytic) values, and the
//! EDGE figure is the quote service's own credit of one round times the length.
//!
//! [`CpuBudget`] is the identity's side: projection-CPU milliseconds per minute, a window
//! opened by the first charge and reset 60 s later. While it is exhausted only cached
//! projections are served; a projection that would need computing is refused as the
//! `budget{rule, used, remaining, resets_at}` value. A projection admitted with room left is
//! charged in full, so the window can end above its bound by at most one projection.
use crate::protocol::Budget;
use craps_terminal::economy::{
    hash::Digest,
    quote::QuoteService,
    ratio::Ratio,
    run_projection::{
        project, ProjectionBudget, ProjectionError, ProjectionRequest, RunProjection,
    },
};
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeMap,
    fmt, io,
    sync::{mpsc, Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

/// The rule a projection-CPU budget refusal names.
pub const CPU_RULE: &str = "projection_cpu_ms_per_minute";

/// How long a projection-CPU window lasts.
pub const WINDOW_SECONDS: i64 = 60;

/// The default projection-CPU budget of an identity: a tenth of the worker's minute.
pub const DEFAULT_CPU_MS_PER_MINUTE: u64 = 6_000;

/// How the worker is bounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectorConfig {
    /// Requests that may wait for the worker; one more is refused `projection_busy`.
    pub queue: usize,
    /// Projections kept; the least recently used is dropped first.
    pub cache_entries: usize,
    /// The worker thread's nice value (Linux).
    pub nice: i32,
}

impl Default for ProjectorConfig {
    fn default() -> Self {
        Self {
            queue: 16,
            cache_entries: 256,
            nice: 19,
        }
    }
}

/// Whether a request may start a computation, or only read the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowance {
    Compute,
    CacheOnly,
}

/// One answered projection.
#[derive(Clone, Debug)]
pub struct Projected {
    /// `run` (CM-50) carries this to bind a Run to the projection its player saw: a digest
    /// of the cache key, so the same book, length and public state give the same ID.
    pub id: String,
    pub projection: Arc<RunProjection>,
    /// The EDGE the Run's rounds would earn: the quote service's κ·C of one round × runs
    /// (`None` when the book has no quote).
    pub edge: Option<Ratio>,
    /// Projection-CPU milliseconds charged for this answer; 0 when it came from the cache.
    pub cost_ms: u64,
}

/// Why the worker gave no projection.
#[derive(Debug)]
pub enum ProjectorError {
    /// The projection refused the request (a bad book or length, a reserved method, …);
    /// `cost_ms` is the CPU the worker spent finding that out, charged like any other.
    Projection {
        error: ProjectionError,
        cost_ms: u64,
    },
    /// The queue is full.
    Busy,
    /// The worker has stopped.
    Stopped,
    /// The request is not cached and its allowance forbids computing it.
    NotCached,
}

impl ProjectorError {
    /// The stable rule a refusal carries.
    #[must_use]
    pub fn rule(&self) -> &'static str {
        match self {
            Self::Projection { error, .. } => error.refusal_reason(),
            Self::Busy => "projection_busy",
            Self::Stopped => "projection_unavailable",
            Self::NotCached => CPU_RULE,
        }
    }
}

impl fmt::Display for ProjectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Projection { error, .. } => write!(f, "{error}"),
            Self::Busy => write!(f, "The projection worker is busy; try again shortly"),
            Self::Stopped => write!(f, "The projection worker has stopped"),
            Self::NotCached => write!(f, "The projection budget is spent for this minute"),
        }
    }
}

impl std::error::Error for ProjectorError {}

type Answer = Result<Projected, ProjectorError>;

struct Job {
    key: String,
    request: ProjectionRequest,
    reply: mpsc::Sender<Answer>,
}

/// What the cache keeps for one key.
#[derive(Clone)]
struct Entry {
    projection: Arc<RunProjection>,
    edge: Option<Ratio>,
    used: u64,
}

#[derive(Default)]
struct Cache {
    entries: BTreeMap<String, Entry>,
    clock: u64,
    capacity: usize,
}

impl Cache {
    fn get(&mut self, key: &str) -> Option<Entry> {
        self.clock += 1;
        let clock = self.clock;
        self.entries.get_mut(key).map(|entry| {
            entry.used = clock;
            entry.clone()
        })
    }

    fn put(&mut self, key: String, mut entry: Entry) {
        self.clock += 1;
        entry.used = self.clock;
        self.entries.insert(key, entry);
        while self.entries.len() > self.capacity.max(1) {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => self.entries.remove(&key),
                None => break,
            };
        }
    }
}

/// The node's projection worker: cheap to clone, every clone feeds the same thread.
#[derive(Clone)]
pub struct Projector {
    jobs: mpsc::SyncSender<Job>,
    cache: Arc<Mutex<Cache>>,
}

/// The cache key (and the `projection_id` preimage): game, book digest, length and
/// public-state digest.
fn key(request: &ProjectionRequest) -> Result<String, ProjectorError> {
    let overflow = |_| ProjectorError::Projection {
        error: ProjectionError::Overflow,
        cost_ms: 0,
    };
    Ok(format!(
        "{}|{}|{}|{}",
        request.book.game.ledger_name(),
        Digest::of_json(&request.book.legs)
            .map_err(overflow)?
            .to_hex(),
        request.runs,
        Digest::of_json(&request.book.table)
            .map_err(overflow)?
            .to_hex(),
    ))
}

/// The `projection_id` [`Projector::project`] gives `request`, computed without projecting:
/// `run` checks a Run against it (spec "The agent protocol": `run` carries the
/// `projection_id` of the same book and length).
#[must_use]
pub fn id_of(request: &ProjectionRequest) -> Option<String> {
    key(&canonical(request)).ok().map(|key| projection_id(&key))
}

/// `request` with its legs in the cache's canonical order.
fn canonical(request: &ProjectionRequest) -> ProjectionRequest {
    let mut request = request.clone();
    request
        .book
        .legs
        .sort_by_cached_key(|leg| serde_json::to_string(leg).unwrap_or_default());
    request
}

fn projection_id(key: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"edge/projection-id/v1\0");
    hash.update(key.as_bytes());
    crate::hex(&hash.finalize())
}

impl Projector {
    /// Starts the worker thread over `service`, the quote service the ledger prices with.
    ///
    /// # Errors
    /// The thread could not be started.
    pub fn spawn(service: QuoteService, config: ProjectorConfig) -> io::Result<Self> {
        let (jobs, queue) = mpsc::sync_channel::<Job>(config.queue);
        let cache = Arc::new(Mutex::new(Cache {
            capacity: config.cache_entries,
            ..Cache::default()
        }));
        let shared = Arc::clone(&cache);
        thread::Builder::new()
            .name("edge-projection".into())
            .spawn(move || {
                lower_priority(config.nice);
                for job in queue {
                    let answer = compute(&service, &shared, &job.key, &job.request);
                    let _ = job.reply.send(answer);
                }
            })?;
        Ok(Self { jobs, cache })
    }

    /// Projects `request` (its legs in any order). Answers from the cache when it can, for
    /// nothing; otherwise, with [`Allowance::Compute`], waits for the worker and reports the
    /// CPU it spent.
    ///
    /// # Errors
    /// The projection's own refusal, a full queue, a stopped worker, or
    /// [`ProjectorError::NotCached`] under [`Allowance::CacheOnly`].
    pub fn project(&self, request: &ProjectionRequest, allowance: Allowance) -> Answer {
        let request = canonical(request);
        let key = key(&request)?;
        if let Some(entry) = self.lock().get(&key) {
            return Ok(answer(&key, entry, 0));
        }
        if allowance == Allowance::CacheOnly {
            return Err(ProjectorError::NotCached);
        }
        let (reply, answered) = mpsc::channel();
        self.jobs
            .try_send(Job {
                key,
                request,
                reply,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => ProjectorError::Busy,
                mpsc::TrySendError::Disconnected(_) => ProjectorError::Stopped,
            })?;
        answered.recv().map_err(|_| ProjectorError::Stopped)?
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn answer(key: &str, entry: Entry, cost_ms: u64) -> Projected {
    Projected {
        id: projection_id(key),
        projection: entry.projection,
        edge: entry.edge,
        cost_ms,
    }
}

/// The worker's side of one job: the cache again (an identical request may have been
/// computed while this one waited), then the projection, timed on this thread's CPU clock.
fn compute(
    service: &QuoteService,
    cache: &Mutex<Cache>,
    key: &str,
    request: &ProjectionRequest,
) -> Answer {
    let lock = || cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(entry) = lock().get(key) {
        return Ok(answer(key, entry, 0));
    }
    let started = thread_cpu();
    let projected = project(service, request, ProjectionBudget::STANDARD);
    let edge = run_edge(service, request);
    // Whole milliseconds, at least one: no request that reaches the worker is free.
    let cost_ms = u64::try_from(
        thread_cpu()
            .saturating_sub(started)
            .as_micros()
            .div_ceil(1_000),
    )
    .unwrap_or(u64::MAX)
    .max(1);
    let entry = Entry {
        projection: Arc::new(
            projected.map_err(|error| ProjectorError::Projection { error, cost_ms })?,
        ),
        edge,
        used: 0,
    };
    lock().put(key.to_owned(), entry.clone());
    Ok(answer(key, entry, cost_ms))
}

/// κ·C of one round, from the quote service, times the Run Length; `None` if the book
/// cannot be quoted or the product overflows.
fn run_edge(service: &QuoteService, request: &ProjectionRequest) -> Option<Ratio> {
    let quote = service.quote(&request.book).ok()?;
    quote
        .terms
        .credit
        .checked_mul(Ratio::integer(i128::from(request.runs)))
        .ok()
}

/// CPU time this thread has used.
#[cfg(unix)]
fn thread_cpu() -> Duration {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is a valid, writable timespec for the duration of the call.
    let status = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut now) };
    if status != 0 {
        return Duration::ZERO;
    }
    Duration::new(
        u64::try_from(now.tv_sec).unwrap_or(0),
        u32::try_from(now.tv_nsec).unwrap_or(0),
    )
}

#[cfg(not(unix))]
fn thread_cpu() -> Duration {
    use std::{sync::OnceLock, time::Instant};
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

/// Sets this thread's nice value; Linux threads each have their own.
#[cfg(target_os = "linux")]
fn lower_priority(nice: i32) {
    // SAFETY: plain syscalls on this thread's own ID; failure leaves the priority unchanged.
    unsafe {
        let tid = libc::gettid();
        let _ = libc::setpriority(libc::PRIO_PROCESS, u32::try_from(tid).unwrap_or(0), nice);
    }
}

#[cfg(not(target_os = "linux"))]
fn lower_priority(_nice: i32) {}

/// An identity's projection-CPU budget: milliseconds per minute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuBudget {
    limit_ms: u64,
    used_ms: u64,
    window_start: Option<i64>,
}

impl CpuBudget {
    #[must_use]
    pub fn per_minute(limit_ms: u64) -> Self {
        Self {
            limit_ms,
            used_ms: 0,
            window_start: None,
        }
    }

    fn roll(&mut self, now: i64) {
        if self
            .window_start
            .is_some_and(|start| now >= start + WINDOW_SECONDS)
        {
            self.used_ms = 0;
            self.window_start = None;
        }
    }

    /// Whether the bound is reached at `now` (Unix seconds).
    pub fn exhausted(&mut self, now: i64) -> bool {
        self.roll(now);
        self.used_ms >= self.limit_ms
    }

    /// Charges `ms` at `now`, opening a window if none is open.
    pub fn charge(&mut self, now: i64, ms: u64) {
        self.roll(now);
        if ms > 0 && self.window_start.is_none() {
            self.window_start = Some(now);
        }
        self.used_ms = self.used_ms.saturating_add(ms);
    }

    /// The budget's state as replies carry it.
    #[must_use]
    pub fn state(&self) -> Budget {
        Budget {
            rule: CPU_RULE.into(),
            used: self.used_ms,
            remaining: self.limit_ms.saturating_sub(self.used_ms),
            resets_at: self.window_start.map(|start| start + WINDOW_SECONDS),
        }
    }
}
