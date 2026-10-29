//! Run Projections: what a book repeated for a Run Length is likely to do, with its spread
//! (spec "Run Projection", ADR 0005; TerminalRNG's Run Projection and Risk Analytics, adapted).
//!
//! A projection prices one round of the book through the ordinary Run pricing (so table rules,
//! fees and the Dream Catcher terminal join apply), takes that round's exact law of player net,
//! and repeats it independently `runs` times with the same stakes and no stops. It reports the
//! exact mean and variance of the whole Run, and a 5–95% band of cumulative net at checkpoints,
//! obtained by one disclosed method:
//!
//! - **EXACT**: the cumulative distribution by repeated convolution while it stays within the
//!   state budget, in fixed point at 2⁻⁶³ with every probability rounded down, so the mass it
//!   loses is a stated bound on the error of every probability it reports;
//! - **SAMPLED**: deterministic Monte Carlo from the same exact law;
//! - **NORMAL APPROXIMATION**: mean ± 1.645 σ.
//!
//! Projections are analytics: they never move money, accept a book, earn EDGE or change a
//! payout, and every figure is an [`Analytic`] that cannot be used as a price.
use crate::economy::{
    hash::Digest,
    quote::{
        types::{DrawLaw, GameId, QuoteRequest, Variance},
        QuoteService,
    },
    ratio::{Ratio, RatioError},
    run_pricing::{price_run, RunPolicy, RunPricingError},
    units::Cents,
};
use crate::{mega_ball, xxxtreme_lightning_roulette};
use serde::{Deserialize, Serialize};

#[path = "run_projection/analytic.rs"]
mod analytic;
#[path = "run_projection/bands.rs"]
mod bands;

pub use analytic::Analytic;

/// Longest Run a projection accepts.
pub const MAX_RUNS: u32 = 100_000;
/// Distinct cumulative-net states the exact method keeps before falling back to sampling.
pub const EXACT_MAX_STATES: usize = 4_096;
/// State × outcome transitions the exact method may perform in one projection.
pub const EXACT_MAX_TRANSITIONS: u64 = 20_000_000;
/// Most sampled paths.
pub const SAMPLED_PATHS: u32 = 2_048;
/// Fewest sampled paths; below this the normal approximation or a budget refusal follows.
pub const MIN_PATHS: u32 = 256;
/// Checkpoints reported along the Run for the band chart.
pub const CHART_POINTS: usize = 48;

/// A book given as data (JSON for `project`), and the Run Length to project it over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionRequest {
    pub book: QuoteRequest,
    pub runs: u32,
}

impl ProjectionRequest {
    /// Parses a request given as JSON: `{"book": {game, legs, table}, "runs": n}`. Unknown
    /// fields are refused, so no caller can smuggle in a seed or a method.
    ///
    /// # Errors
    ///
    /// [`ProjectionError::InvalidRequest`] with the parser's message.
    pub fn from_json(text: &str) -> Result<Self, ProjectionError> {
        serde_json::from_str(text).map_err(|e| ProjectionError::InvalidRequest(e.to_string()))
    }
}

/// The work one projection may do, in simulated rounds (paths × rounds per path).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionBudget {
    simulated_rounds: u64,
}

impl ProjectionBudget {
    /// The standard bound: 2,048 paths up to 19,531 rounds, 400 paths at 100,000.
    pub const STANDARD: Self = Self::simulated_rounds(40_000_000);

    #[must_use]
    pub const fn simulated_rounds(simulated_rounds: u64) -> Self {
        Self { simulated_rounds }
    }

    /// Paths this budget affords for a Run Length: min(2,048, budget / runs).
    fn paths(self, runs: u32) -> u32 {
        self.paths_of(u64::from(runs))
    }

    /// Paths this budget affords at `per_path` simulated rounds each, at most 2,048.
    fn paths_of(self, per_path: u64) -> u32 {
        let affordable = self.simulated_rounds / per_path.max(1);
        u32::try_from(affordable.min(u64::from(SAMPLED_PATHS))).unwrap_or(SAMPLED_PATHS)
    }
}

/// How the band was obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum ProjectionMethod {
    /// Exact cumulative distribution; `states` distinct nets at the end, and an upper bound
    /// on the probability mass lost to rounding (every reported probability is at most this
    /// much below its exact value).
    Exact {
        states: usize,
        rounding_error: Ratio,
    },
    /// Deterministic Monte Carlo over the exact round law. `dkw_error_bp` is the DKW bound
    /// 1.359/√paths in basis points, rounded up: with 95% confidence every sampled quantile
    /// is within that many points of the quantile it names.
    Sampled {
        paths: u32,
        seed: Digest,
        dkw_error_bp: u32,
    },
    /// Mean ± 1.645 σ at each checkpoint.
    Normal,
}

impl ProjectionMethod {
    /// Which method this is.
    #[must_use]
    pub const fn kind(self) -> MethodKind {
        match self {
            Self::Exact { .. } => MethodKind::Exact,
            Self::Sampled { .. } => MethodKind::Sampled,
            Self::Normal => MethodKind::Normal,
        }
    }

    /// Short label shown beside every band.
    #[must_use]
    pub const fn label(self) -> &'static str {
        self.kind().label()
    }

    /// The label with the method's stated error, as it leads the assumptions.
    #[must_use]
    pub fn disclosure(self) -> String {
        match self {
            Self::Sampled {
                paths,
                dkw_error_bp,
                ..
            } => format!(
                "SAMPLED · {} paths · band ±{} pts",
                grouped(u64::from(paths)),
                points(dkw_error_bp)
            ),
            Self::Normal => "NORMAL APPROXIMATION · |skew|/√n < 0.1".to_owned(),
            Self::Exact { .. } => self.label().to_owned(),
        }
    }
}

/// Every projection method, including the three reserved for later games so that each adds
/// its method without changing the shell, the protocol or the chart (spec "Architecture hooks
/// for later games").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MethodKind {
    Exact,
    Sampled,
    Normal,
    /// Exact mean and σ with a sampled band (Dragon Tiger, several Mega Ball cards).
    ExactMoments,
    /// A chain over carry states with exact per-state laws (Lightning Blackjack).
    ModelChain,
    /// Sampled through the game's own rules from public state (shoe and decision games).
    Engine,
}

impl MethodKind {
    /// The snake-case name, as serialized and as it enters the projection seed.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Sampled => "sampled",
            Self::Normal => "normal",
            Self::ExactMoments => "exact_moments",
            Self::ModelChain => "model_chain",
            Self::Engine => "engine",
        }
    }

    /// The label shown beside a band.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Exact => "EXACT",
            Self::Sampled => "SAMPLED",
            Self::Normal => "NORMAL APPROXIMATION",
            Self::ExactMoments => "EXACT MOMENTS",
            Self::ModelChain => "MODEL CHAIN",
            Self::Engine => "ENGINE",
        }
    }
}

/// A game's projection method slot, the game module seam's hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "slot", content = "method", rename_all = "snake_case")]
pub enum MethodSlot {
    /// EXACT, SAMPLED or NORMAL APPROXIMATION from the exact law of one round, repeated.
    IndependentDraws,
    /// A method a later ticket builds; `project` refuses until then.
    Reserved(MethodKind),
}

/// The projection method slot of `game`. The four independent-draw games are filled; the
/// others reserve the method their later tickets name (CM-60 … CM-69). Craps reserves ENGINE,
/// its general method (Come mixes); its exact per-decision, per-roll and Markov forms are
/// refinements its ticket adds.
#[must_use]
pub const fn method_slot(game: GameId) -> MethodSlot {
    match game {
        GameId::AmericanRoulette
        | GameId::XxxtremeLightningRoulette
        | GameId::DreamCatcher
        | GameId::MegaBall => MethodSlot::IndependentDraws,
        GameId::DragonTiger => MethodSlot::Reserved(MethodKind::ExactMoments),
        GameId::LightningBlackjack => MethodSlot::Reserved(MethodKind::ModelChain),
        GameId::Craps
        | GameId::Baccarat
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::Blackjack => MethodSlot::Reserved(MethodKind::Engine),
    }
}

/// The slot a particular book fills: as its game's, except that several Mega Ball cards share
/// one draw and its round cap, so their joint law is not an independent-draw law; they
/// reserve EXACT MOMENTS (CM-62).
fn book_method_slot(book: &QuoteRequest) -> MethodSlot {
    match book.game {
        GameId::MegaBall if book.legs.len() > 1 => MethodSlot::Reserved(MethodKind::ExactMoments),
        game => method_slot(game),
    }
}

/// The DKW bound ε = 1.359/√paths in basis points, rounded up:
/// ⌈√⌈1.359² · 10⁸ / paths⌉⌉.
#[must_use]
pub fn dkw_error_bp(paths: u32) -> u32 {
    const SCALED_SQUARE: u128 = 184_688_100; // 1.359² · 10⁸
    let paths = u128::from(paths.max(1));
    let square = SCALED_SQUARE.div_ceil(paths);
    let root = isqrt(square);
    let root = if root * root < square { root + 1 } else { root };
    u32::try_from(root).unwrap_or(u32::MAX)
}

/// Basis points as percentage points to one decimal, rounded half up: 301 → "3.0".
fn points(bp: u32) -> String {
    let tenths = (bp + 5) / 10;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// An integer with thousands separators: 2048 → "2,048".
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Cumulative player net after `run` runs: its exact mean and a 5–95% band.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProjectionPoint {
    pub run: u32,
    pub mean: Analytic<Ratio>,
    pub p05: Analytic<Cents>,
    pub p50: Analytic<Cents>,
    pub p95: Analytic<Cents>,
}

/// The whole projection. Amounts are cents of the currency; rates are exact ratios.
#[derive(Clone, Debug, Serialize)]
pub struct RunProjection {
    pub game: GameId,
    pub runs: u32,
    /// Digest of the book's legs (canonical JSON), the projection's cache and seed key.
    pub book_digest: Digest,
    /// Digest of the public table state the projection starts from (canonical JSON).
    pub public_state_digest: Digest,
    /// Stake placed each run (fees are inside the law's nets).
    pub stake_per_run: Cents,
    pub total_stake: i128,
    pub mean_per_run: Analytic<Ratio>,
    /// Exact, or the D88 upper bound when μ² leaves exact `i128` arithmetic.
    pub variance_per_run: Analytic<Variance>,
    /// Exact expected cumulative player net over the Run (negative is a cost).
    pub mean: Analytic<Ratio>,
    pub variance: Analytic<Variance>,
    /// √variance (or √bound) to the nearest cent.
    pub std_dev: Analytic<Cents>,
    /// Expected cost of the whole Run, `−mean`. Never the C of a committed Run.
    pub expected_cost: Analytic<Ratio>,
    /// Best and worst possible cumulative net (every run at the law's extreme).
    pub best: Analytic<i128>,
    pub worst: Analytic<i128>,
    /// Chance of finishing ahead / behind; `None` under the normal approximation.
    pub probability_ahead: Option<Analytic<Ratio>>,
    pub probability_behind: Option<Analytic<Ratio>>,
    /// Peak-to-trough drawdown, sampled for every method.
    pub drawdown: Drawdown,
    pub points: Vec<ProjectionPoint>,
    pub method: ProjectionMethod,
    /// What the figures assume, led by the method: the game's model, independence, the same
    /// book every round, no stops, analytics only.
    pub assumptions: String,
    /// The work done, in simulated rounds (what a projection CPU budget is charged).
    pub simulated_rounds: u64,
}

/// How finely a sampled drawdown observes each path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawdownResolution {
    /// After every round of paths drawn from the exact round law.
    EveryRound,
    /// Only at the band's checkpoints, of Gaussian walks with the Run's mean and variance
    /// (the normal approximation's drawdown), so it can understate the drawdown between them.
    Checkpoints,
}

/// The 95th-percentile peak-to-trough drawdown of cumulative net over sampled paths, with
/// its DKW error (the same bound as a sampled band's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Drawdown {
    pub p95: Analytic<Cents>,
    pub paths: u32,
    pub seed: Digest,
    pub dkw_error_bp: u32,
    pub resolution: DrawdownResolution,
}

impl Drawdown {
    fn from_paths(
        drawdowns: &mut [i64],
        paths: u32,
        seed: Digest,
        resolution: DrawdownResolution,
    ) -> Self {
        Self {
            p95: Analytic::new(Cents(bands::pick(drawdowns, 950))),
            paths,
            seed,
            dkw_error_bp: dkw_error_bp(paths),
            resolution,
        }
    }
}

/// The domain of every projection seed; no table, session or draw seed shares it.
pub const SEED_DOMAIN: &str = "edge/run-projection/v1";

/// A projection's sampling seed: SHA-256 of
/// `SEED_DOMAIN ‖ 0x00 ‖ game ‖ 0x00 ‖ book digest ‖ public state digest ‖ method`, with the
/// game's ledger name, each digest as its 64 lowercase hex characters, and the method's
/// snake-case name (`exact`, `sampled`, `normal`, …). The separators and the fixed-length
/// digests make the encoding unambiguous. Only public
/// inputs enter it, so a sampled path can never be a table's real future.
#[must_use]
pub fn projection_seed(
    game: GameId,
    book_digest: Digest,
    public_state_digest: Digest,
    method: MethodKind,
) -> Digest {
    let mut preimage = Vec::with_capacity(128);
    preimage.extend_from_slice(SEED_DOMAIN.as_bytes());
    preimage.push(0);
    preimage.extend_from_slice(game.ledger_name().as_bytes());
    preimage.push(0);
    preimage.extend_from_slice(book_digest.to_hex().as_bytes());
    preimage.extend_from_slice(public_state_digest.to_hex().as_bytes());
    preimage.extend_from_slice(method.name().as_bytes());
    Digest::of_bytes(&preimage)
}

/// The generator a seed starts: its first eight bytes, big-endian (the first 16 hex digits).
fn generator(seed: Digest) -> bands::SplitMix {
    let hex = seed.to_hex();
    let first = hex.get(..16).and_then(|h| u64::from_str_radix(h, 16).ok());
    bands::SplitMix::new(first.unwrap_or(0))
}

/// Why no projection was produced.
#[derive(Debug, thiserror::Error)]
pub enum ProjectionError {
    #[error("invalid projection request: {0}")]
    InvalidRequest(String),
    #[error("runs must be 1..={MAX_RUNS}")]
    InvalidRuns,
    /// The game's projection method is reserved for a later ticket.
    #[error("no projection yet for {game:?}: its {} method is a later ticket", .method.label())]
    MethodReserved { game: GameId, method: MethodKind },
    #[error(transparent)]
    Pricing(#[from] RunPricingError),
    /// The budget affords fewer than [`MIN_PATHS`] paths and no cheaper method applies.
    #[error("projection budget: {needed} simulated rounds needed, {available} available")]
    Budget { needed: u64, available: u64 },
    #[error("projection overflow")]
    Overflow,
}

impl ProjectionError {
    /// The stable reason a refusal carries to the Table Server and MCP.
    #[must_use]
    pub fn refusal_reason(&self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "invalid_projection_request",
            Self::InvalidRuns => "invalid_run_length",
            Self::MethodReserved { .. } => "projection_method_reserved",
            Self::Pricing(error) => error.refusal_reason(),
            Self::Budget { .. } => "projection_budget",
            Self::Overflow => "projection_overflow",
        }
    }
}

impl From<RatioError> for ProjectionError {
    fn from(_: RatioError) -> Self {
        Self::Overflow
    }
}

/// The game's part of the assumptions label: its model and the noun for one round. An
/// authored model is named, with "not recovered Evolution odds" (ECONOMY §3.11).
fn game_terms(game: GameId) -> (String, &'static str) {
    let authored = |model: &str, rest: &str| {
        format!("authored model {model}, not recovered Evolution odds · {rest}")
    };
    match game {
        GameId::AmericanRoulette => ("captured American wheel (38 pockets)".into(), "spin"),
        GameId::XxxtremeLightningRoulette => (
            authored(
                xxxtreme_lightning_roulette::rules::MODEL_ID,
                "European wheel (37 pockets)",
            ),
            "spin",
        ),
        GameId::DreamCatcher => (
            "captured Dream Catcher wheel (54 segments, 2× and 7×) · profit odds capped at \
             20,000×"
                .into(),
            "spin",
        ),
        GameId::MegaBall => (authored(mega_ball::rules::MODEL_ID, "one card"), "draw"),
        // Reserved slots: `project` refuses them before any label; each later ticket adds
        // its game's terms here with its method.
        GameId::Craps
        | GameId::Baccarat
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::Blackjack
        | GameId::LightningBlackjack
        | GameId::DragonTiger => (String::new(), "round"),
    }
}

/// The per-game assumptions label for a projection by `method`, led by the method.
fn assumptions(game: GameId, method: &ProjectionMethod) -> String {
    let (model, noun) = game_terms(game);
    format!(
        "{} · {model} · independent {noun}s · same book every {noun} · no stops · analytics only",
        method.disclosure()
    )
}

/// Projects `request.book` repeated `request.runs` times, within `budget`.
///
/// The band is EXACT while the convolution stays within its state budget, otherwise
/// SAMPLED with min(2,048, budget / runs) paths, otherwise the NORMAL APPROXIMATION.
/// Drawdown is sampled for every method.
///
/// # Errors
///
/// [`ProjectionError::InvalidRuns`] outside 1..=[`MAX_RUNS`], the Run pricing refusal for a
/// game or book that cannot be priced exactly, [`ProjectionError::Budget`] when the budget
/// cannot afford the fewest paths, or overflow.
pub fn project(
    service: &QuoteService,
    request: &ProjectionRequest,
    budget: ProjectionBudget,
) -> Result<RunProjection, ProjectionError> {
    let runs = request.runs;
    if runs == 0 || runs > MAX_RUNS {
        return Err(ProjectionError::InvalidRuns);
    }
    let book = &request.book;
    if let MethodSlot::Reserved(method) = book_method_slot(book) {
        return Err(ProjectionError::MethodReserved {
            game: book.game,
            method,
        });
    }
    let single = RunPolicy::new(vec![1], None, None)?;
    let priced = price_run(service, book, &single)?;
    let law = priced
        .round_laws
        .first()
        .ok_or(ProjectionError::Overflow)?
        .clone();
    let stake_per_run = book
        .legs
        .iter()
        .try_fold(0_i64, |total, leg| total.checked_add(leg.stake.0))
        .map(Cents)
        .ok_or(ProjectionError::Overflow)?;
    let (mean_per_run, variance_per_run) = moments(&law)?;
    let n = Ratio::integer(i128::from(runs));
    let mean = mean_per_run.checked_mul(n)?;
    let variance = scaled(variance_per_run, n)?;
    let (worst_round, best_round) = extremes(&law)?;
    let book_digest = Digest::of_json(&book.legs).map_err(|_| ProjectionError::Overflow)?;
    let public_state_digest =
        Digest::of_json(&book.table).map_err(|_| ProjectionError::Overflow)?;
    let base = Base {
        game: book.game,
        book_digest,
        public_state_digest,
        law: &law,
        runs,
        checkpoints: checkpoints(runs),
        mean_per_run,
        variance_per_run,
        budget,
    };
    let band = base.band()?;
    Ok(RunProjection {
        game: book.game,
        runs,
        book_digest,
        public_state_digest,
        stake_per_run,
        total_stake: i128::from(stake_per_run.0) * i128::from(runs),
        mean_per_run: Analytic::new(mean_per_run),
        variance_per_run: Analytic::new(variance_per_run),
        mean: Analytic::new(mean),
        variance: Analytic::new(variance),
        std_dev: Analytic::new(Cents(round_sqrt(variance.value())?)),
        expected_cost: Analytic::new(mean.checked_neg()?),
        best: Analytic::new(i128::from(best_round) * i128::from(runs)),
        worst: Analytic::new(i128::from(worst_round) * i128::from(runs)),
        probability_ahead: band.ahead.map(Analytic::new),
        probability_behind: band.behind.map(Analytic::new),
        drawdown: band.drawdown,
        points: band.points,
        assumptions: assumptions(book.game, &band.method),
        method: band.method,
        simulated_rounds: band.simulated_rounds,
    })
}

/// Everything a band needs about the round law and the Run.
struct Base<'a> {
    game: GameId,
    book_digest: Digest,
    public_state_digest: Digest,
    law: &'a DrawLaw,
    runs: u32,
    checkpoints: Vec<u32>,
    mean_per_run: Ratio,
    variance_per_run: Variance,
    budget: ProjectionBudget,
}

struct Band {
    points: Vec<ProjectionPoint>,
    method: ProjectionMethod,
    ahead: Option<Ratio>,
    behind: Option<Ratio>,
    drawdown: Drawdown,
    simulated_rounds: u64,
}

impl Base<'_> {
    /// The seed of `method`, from public inputs only.
    fn seed(&self, method: MethodKind) -> Digest {
        projection_seed(
            self.game,
            self.book_digest,
            self.public_state_digest,
            method,
        )
    }

    fn band(&self) -> Result<Band, ProjectionError> {
        let limits = bands::ExactLimits {
            max_states: EXACT_MAX_STATES,
            max_transitions: EXACT_MAX_TRANSITIONS,
        };
        if let Some(exact) = bands::exact(self.law, self.runs, &self.checkpoints, &limits) {
            return self.exact_band(&exact);
        }
        let paths = self.budget.paths(self.runs);
        if paths >= MIN_PATHS {
            return self.sampled_band(paths);
        }
        if normal_gate(
            self.law,
            self.mean_per_run,
            self.variance_per_run,
            self.runs,
        ) {
            return self.normal_band();
        }
        Err(ProjectionError::Budget {
            needed: u64::from(MIN_PATHS) * u64::from(self.runs),
            available: self.budget.simulated_rounds,
        })
    }

    fn mean_at(&self, run: u32) -> Result<Analytic<Ratio>, ProjectionError> {
        Ok(Analytic::new(
            self.mean_per_run
                .checked_mul(Ratio::integer(i128::from(run)))?,
        ))
    }

    fn point(&self, q: bands::Quantiles) -> Result<ProjectionPoint, ProjectionError> {
        Ok(ProjectionPoint {
            run: q.run,
            mean: self.mean_at(q.run)?,
            p05: Analytic::new(Cents(q.p05)),
            p50: Analytic::new(Cents(q.p50)),
            p95: Analytic::new(Cents(q.p95)),
        })
    }

    /// Paths of the whole Run, refused when the budget affords fewer than [`MIN_PATHS`].
    fn affordable_paths(&self, per_path: u64) -> Result<u32, ProjectionError> {
        let paths = self.budget.paths_of(per_path);
        if paths < MIN_PATHS {
            return Err(ProjectionError::Budget {
                needed: u64::from(MIN_PATHS) * per_path,
                available: self.budget.simulated_rounds,
            });
        }
        Ok(paths)
    }

    fn exact_band(&self, exact: &bands::Exact) -> Result<Band, ProjectionError> {
        let paths = self.affordable_paths(u64::from(self.runs))?;
        let seed = self.seed(MethodKind::Exact);
        let mut simulation = bands::simulate(self.law, self.runs, paths, &mut generator(seed), &[])
            .ok_or(ProjectionError::Overflow)?;
        let points = exact
            .quantiles
            .iter()
            .map(|&q| self.point(q))
            .collect::<Result<_, _>>()?;
        let fixed = |raw| bands::fixed_ratio(raw).ok_or(ProjectionError::Overflow);
        Ok(Band {
            points,
            method: ProjectionMethod::Exact {
                states: exact.states,
                rounding_error: fixed(exact.lost)?,
            },
            ahead: Some(fixed(exact.ahead)?),
            behind: Some(fixed(exact.behind)?),
            drawdown: Drawdown::from_paths(
                &mut simulation.drawdowns,
                paths,
                seed,
                DrawdownResolution::EveryRound,
            ),
            simulated_rounds: u64::from(paths) * u64::from(self.runs),
        })
    }

    fn sampled_band(&self, paths: u32) -> Result<Band, ProjectionError> {
        let seed = self.seed(MethodKind::Sampled);
        let mut simulation = bands::simulate(
            self.law,
            self.runs,
            paths,
            &mut generator(seed),
            &self.checkpoints,
        )
        .ok_or(ProjectionError::Overflow)?;
        let mut points = Vec::with_capacity(self.checkpoints.len());
        for (values, &run) in simulation.at_checkpoints.iter_mut().zip(&self.checkpoints) {
            points.push(self.point(bands::Quantiles {
                run,
                p05: bands::pick(values, 50),
                p50: bands::pick(values, 500),
                p95: bands::pick(values, 950),
            })?);
        }
        let share = |predicate: fn(&i64) -> bool| {
            let count = simulation.finals.iter().filter(|n| predicate(n)).count();
            Ratio::new(i128::try_from(count).unwrap_or(0), i128::from(paths))
        };
        Ok(Band {
            points,
            method: ProjectionMethod::Sampled {
                paths,
                seed,
                dkw_error_bp: dkw_error_bp(paths),
            },
            ahead: Some(share(|&n| n > 0)?),
            behind: Some(share(|&n| n < 0)?),
            drawdown: Drawdown::from_paths(
                &mut simulation.drawdowns,
                paths,
                seed,
                DrawdownResolution::EveryRound,
            ),
            simulated_rounds: u64::from(paths) * u64::from(self.runs),
        })
    }

    fn sigma_over(&self, rounds: u32) -> Result<i64, ProjectionError> {
        round_sqrt(
            self.variance_per_run
                .value()
                .checked_mul(Ratio::integer(i128::from(rounds)))?,
        )
    }

    fn normal_band(&self) -> Result<Band, ProjectionError> {
        let checkpoints = &self.checkpoints;
        let per_path = checkpoints.len() as u64;
        let paths = self.affordable_paths(per_path)?;
        let z = Ratio::new(1_645, 1_000)?;
        let to_cents =
            |value: Ratio| i64::try_from(value.floor()).map_err(|_| ProjectionError::Overflow);
        let mut points = Vec::with_capacity(checkpoints.len());
        for &run in checkpoints {
            let mean = self
                .mean_per_run
                .checked_mul(Ratio::integer(i128::from(run)))?;
            let spread = Ratio::integer(i128::from(self.sigma_over(run)?)).checked_mul(z)?;
            points.push(self.point(bands::Quantiles {
                run,
                p05: to_cents(mean.checked_sub(spread)?)?,
                p50: to_cents(mean)?,
                p95: to_cents(mean.checked_add(spread)?)?,
            })?);
        }
        let seed = self.seed(MethodKind::Normal);
        let mut drawdowns = bands::gaussian_drawdowns(
            self.mean_per_run,
            |rounds| self.sigma_over(rounds).ok(),
            checkpoints,
            paths,
            &mut generator(seed),
        )
        .ok_or(ProjectionError::Overflow)?;
        Ok(Band {
            points,
            method: ProjectionMethod::Normal,
            ahead: None,
            behind: None,
            drawdown: Drawdown::from_paths(
                &mut drawdowns,
                paths,
                seed,
                DrawdownResolution::Checkpoints,
            ),
            simulated_rounds: u64::from(paths) * per_path,
        })
    }
}

/// The round's exact mean and its variance: exact, or when μ² leaves `i128` the quote
/// layer's D88 bound `E[net²] − trunc(μ)²`, never below the true variance and above it by
/// less than 2|μ| + 1.
fn moments(law: &DrawLaw) -> Result<(Ratio, Variance), RatioError> {
    let mut mean = Ratio::default();
    let mut square = Ratio::default();
    for point in &law.points {
        let net = Ratio::integer(i128::from(point.net.0));
        mean = mean.checked_add(point.probability.checked_mul(net)?)?;
        square = square.checked_add(point.probability.checked_mul(net.checked_mul(net)?)?)?;
    }
    if let Ok(exact) = mean.checked_mul(mean).and_then(|m2| square.checked_sub(m2)) {
        return Ok((mean, Variance::Exact(exact)));
    }
    let whole = Ratio::integer(mean.numer() / mean.denom());
    let bound = square.checked_sub(whole.checked_mul(whole)?)?;
    Ok((mean, Variance::UpperBound(bound)))
}

/// The normal approximation's gate, |skew|/√n < 0.1, decided exactly: with m₃ the third
/// central moment, skew² = m₃²/σ⁶, so the gate is 100·(m₃/σ²)² < n·σ². A variance known only
/// by its bound, or any overflow, fails it.
fn normal_gate(law: &DrawLaw, mean: Ratio, variance: Variance, runs: u32) -> bool {
    let Variance::Exact(variance) = variance else {
        return false;
    };
    let gate = || -> Result<bool, RatioError> {
        if !variance.is_positive() {
            return Ok(false);
        }
        let mut third = Ratio::ZERO;
        for point in &law.points {
            let d = Ratio::integer(i128::from(point.net.0)).checked_sub(mean)?;
            third = third.checked_add(point.probability.checked_mul(d.checked_pow(3)?)?)?;
        }
        let ratio = third.checked_div(variance)?;
        let left = ratio.checked_mul(ratio)?.checked_mul(Ratio::integer(100))?;
        let right = variance.checked_mul(Ratio::integer(i128::from(runs)))?;
        Ok(left < right)
    };
    gate().unwrap_or(false)
}

/// `n` times a round's variance (or bound), which is the Run's (independent rounds).
fn scaled(variance: Variance, n: Ratio) -> Result<Variance, RatioError> {
    Ok(match variance {
        Variance::Exact(v) => Variance::Exact(v.checked_mul(n)?),
        Variance::UpperBound(v) => Variance::UpperBound(v.checked_mul(n)?),
    })
}

fn extremes(law: &DrawLaw) -> Result<(i64, i64), ProjectionError> {
    let nets = law.points.iter().map(|p| p.net.0);
    Ok((
        nets.clone().min().ok_or(ProjectionError::Overflow)?,
        nets.max().ok_or(ProjectionError::Overflow)?,
    ))
}

/// Up to [`CHART_POINTS`] increasing run counts ending at `runs`.
fn checkpoints(runs: u32) -> Vec<u32> {
    let count = u32::try_from(CHART_POINTS).unwrap_or(u32::MAX).min(runs);
    let mut out: Vec<u32> = (1..=count)
        .map(|i| {
            let scaled = u64::from(i) * u64::from(runs);
            u32::try_from(scaled.div_ceil(u64::from(count))).unwrap_or(runs)
        })
        .collect();
    out.dedup();
    out
}

/// ⌊√⌊x⌋⌋ for a non-negative ratio, which is ⌊√x⌋.
fn isqrt_floor(value: Ratio) -> Result<i64, ProjectionError> {
    let floor = value.floor().max(0);
    let root = isqrt(u128::try_from(floor).map_err(|_| ProjectionError::Overflow)?);
    i64::try_from(root).map_err(|_| ProjectionError::Overflow)
}

/// √x to the nearest integer (halves up) for a non-negative ratio.
fn round_sqrt(value: Ratio) -> Result<i64, ProjectionError> {
    let root = isqrt_floor(value)?;
    let r = i128::from(root);
    // √x ≥ r + ½ exactly when x ≥ r² + r + ¼.
    let half_up = Ratio::new(4 * (r * r + r) + 1, 4)?;
    Ok(if value >= half_up { root + 1 } else { root })
}

fn isqrt(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_square_root_floors() {
        assert_eq!(isqrt(0), 0);
        assert_eq!(isqrt(15), 3);
        assert_eq!(isqrt(16), 4);
        assert_eq!(isqrt(u128::from(u64::MAX)), 4_294_967_295);
    }

    #[test]
    fn square_root_rounds_to_the_nearest_integer() {
        let r = |n, d| round_sqrt(Ratio::new(n, d).unwrap()).unwrap();
        assert_eq!(r(0, 1), 0);
        assert_eq!(r(2, 1), 1); // 1.414
        assert_eq!(r(9, 4), 2); // exactly 1.5 rounds up
        assert_eq!(r(8, 4), 1); // 1.414
        assert_eq!(r(30, 1), 5); // 5.477
        assert_eq!(r(31, 1), 6); // 5.568
    }

    #[test]
    fn the_normal_gate_opens_where_the_skew_over_root_n_falls_below_a_tenth() {
        use crate::economy::quote::types::LawPoint;
        // A 1.00 straight-up: skew = 36/√37, so skew² · 100 = 3,502.7 rounds.
        let law = DrawLaw {
            points: vec![
                LawPoint {
                    probability: Ratio::new(37, 38).unwrap(),
                    net: Cents(-100),
                },
                LawPoint {
                    probability: Ratio::new(1, 38).unwrap(),
                    net: Cents(3_500),
                },
            ],
        };
        let (mean, variance) = moments(&law).unwrap();
        assert!(!normal_gate(&law, mean, variance, 3_502));
        assert!(normal_gate(&law, mean, variance, 3_503));
        let bounded = Variance::UpperBound(variance.value());
        assert!(!normal_gate(&law, mean, bounded, 100_000));
    }

    #[test]
    fn method_names_are_their_serialized_names() {
        for kind in [
            MethodKind::Exact,
            MethodKind::Sampled,
            MethodKind::Normal,
            MethodKind::ExactMoments,
            MethodKind::ModelChain,
            MethodKind::Engine,
        ] {
            assert_eq!(
                serde_json::to_string(&kind).unwrap(),
                format!("\"{}\"", kind.name())
            );
        }
    }

    #[test]
    fn labels_group_thousands_and_round_points() {
        assert_eq!(grouped(256), "256");
        assert_eq!(grouped(2_048), "2,048");
        assert_eq!(grouped(1_000_000), "1,000,000");
        assert_eq!(points(301), "3.0");
        assert_eq!(points(680), "6.8");
        assert_eq!(points(849), "8.5");
    }

    #[test]
    fn checkpoints_end_at_the_run_length_without_repeats() {
        assert_eq!(checkpoints(3), vec![1, 2, 3]);
        let long = checkpoints(1_000);
        assert_eq!(long.len(), CHART_POINTS);
        assert_eq!(long.last(), Some(&1_000));
        assert!(long.windows(2).all(|w| w[0] < w[1]));
    }
}
