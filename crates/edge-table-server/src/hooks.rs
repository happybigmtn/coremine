//! The hooks ledger and the math on the table (S21; re-scoped under the Lights On voice
//! ruling). Internal engineering: a casino game has two layers, the rules that set the odds and
//! the mechanisms that change how many bets are made before the player notices. Each game names
//! every one of them once, as data ([`Ledger`], through [`crate::game::GameModule::hooks`]);
//! this module checks the data, counts each entry's firings from the session's own public
//! events, and prices from the game's own quotes and cadence.
//!
//! The ledger itself never reaches a screen or an agent (brand voice rule 5). What is served is
//! numbers only: the quote line, the session's cost and its mining time ([`TableMath`], the
//! snapshot's `math`) and each book's receipt ([`Slip`], the quote's `slip`). No price is
//! computed anywhere else.
//!
//! The interface is small: [`Ledger::parse`] (a game's registration), [`Tracker::observe`]
//! (every public event the session emits), [`Tracker::observe_read`] (a drawer's read),
//! [`Tracker::math`] and [`Tracker::slip`] (what is served) and [`Tracker::entries`] (the
//! internal view). This module names no game.
use crate::protocol::{EventBody, PublicBook, PublicEvent, Rate, Unit};
use craps_terminal::economy::ratio::Ratio;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A hook's layer (MISSION "The hooks ledger").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookClass {
    /// A payout-table choice: it is the odds, so it cannot be switched off; it is priced.
    Rule,
    /// Speed, repetition, escalation, saved books.
    Process,
    /// What is shown and heard around an outcome.
    Presentation,
    /// EDGE presentation, standings, recurrence, notifications.
    RewardStatus,
}

impl HookClass {
    /// Whether the plain table switches the entry (every class but the rules).
    #[must_use]
    pub fn switchable(self) -> bool {
        self != Self::Rule
    }
}

/// An exact hook's quantity, evaluated from the game's own quotes, cadence table and session
/// counts; its copy's placeholders are the names [`Formula::placeholders`] lists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Formula {
    /// The last accepted book's exact expected cost C over its stake: what the payout table
    /// keeps against a fair (plain) table, which keeps nothing. `{edge}` (a share of the
    /// stake) and `{cost}` (C of that book).
    EdgeOverFair,
    /// One chip on `target` alone, as the economy quotes it: its C over its stake, `{edge}`.
    /// Table-wide (no book needed), so a rule entry with it prices the quote line.
    TargetEdge { target: String },
    /// The last accepted book's C and stake: `{cost}`, `{stake}`.
    BookCost,
    /// The most rounds an hour the cadence table allows at `rate` and at Normal, and the
    /// last accepted book's C over each: `{rounds_per_hour}`, `{cost_per_hour}`,
    /// `{base_rounds_per_hour}`, `{base_cost_per_hour}`.
    CostPerHour { rate: Rate },
    /// The session's Σ C so far and its rounds: `{session_cost}`, `{rounds}`.
    SessionCost,
}

impl Formula {
    /// The placeholders the formula binds.
    #[must_use]
    pub fn placeholders(&self) -> &'static [&'static str] {
        match self {
            Self::EdgeOverFair => &["edge", "cost"],
            Self::TargetEdge { .. } => &["edge"],
            Self::BookCost => &["cost", "stake"],
            Self::CostPerHour { .. } => &[
                "rounds_per_hour",
                "cost_per_hour",
                "base_rounds_per_hour",
                "base_cost_per_hour",
            ],
            Self::SessionCost => &["session_cost", "rounds"],
        }
    }
}

/// The placeholders a mechanism-only entry's copy may hold: its measured rate (this session's
/// firings over its rounds) and the two counts it is made of.
pub const MEASURED: [&str; 3] = ["rate", "fired", "rounds"];

/// Where a mechanism-only hook's mechanism is documented.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citation {
    pub source: String,
    pub year: u16,
    pub link: String,
}

/// Whether a hook is priced by a formula or named by its mechanism.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HookKind {
    /// The Table Server evaluates `formula`; never a constant typed into copy.
    Exact { formula: Formula },
    /// What it does, where that is documented, and the rate this session measures; never an
    /// invented number.
    MechanismOnly { does: String, citation: Citation },
}

/// When a reveal hook fires, read from the round's settlement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevealWhen {
    Always,
    NetWin,
    NetLoss,
    /// A round that lost overall while one of its targets returned something: a loss the
    /// reveal can stage as a win.
    LossWithWin,
}

/// The event that fires a hook.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    /// A reveal cue of the round (the browser labels it at the cue; the server counts it at
    /// the round's credit when `when` holds).
    Reveal { cue: String, when: RevealWhen },
    /// A session command: an edit (`book_changed.command`), `commit` or `run`.
    Command { command: String },
    /// The Playback Rate changed to `to`.
    RateChange { to: Rate },
    /// A drawer was opened (`statistics`, `favourites`, `account`): its read.
    Drawer { drawer: String },
    /// A committed book with at least `min_legs` legs among `targets` (every target when
    /// empty).
    Composition {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        targets: Vec<String>,
        #[serde(default = "one")]
        min_legs: u32,
    },
}

fn one() -> u32 {
    1
}

impl Trigger {
    /// The trigger's kind as the ledger spells it.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Reveal { .. } => "reveal",
            Self::Command { .. } => "command",
            Self::RateChange { .. } => "rate_change",
            Self::Drawer { .. } => "drawer",
            Self::Composition { .. } => "composition",
        }
    }
}

/// What the plain table does to an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffState {
    /// A rule hook: it stays (it is the payout table) and stays priced in the quote line.
    Priced,
    /// The outcome shown straight: no celebration and no win sound on a net loss, no
    /// near-miss staging.
    Straight,
    /// The display is not shown (a history, a streak, a notification).
    Hidden,
    /// The process is opt-in, with its expected loss stated first.
    OptIn,
    /// Not offered, with the reason shown (a Run whose stop the table cannot price).
    Withheld,
}

/// One named hook.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookEntry {
    /// Stable, `snake_case`.
    pub id: String,
    pub name: String,
    pub class: HookClass,
    #[serde(flatten)]
    pub kind: HookKind,
    pub trigger: Trigger,
    pub off: OffState,
    /// The label's words: numbers only as `{placeholders}` bound to the formula or the
    /// measured rate. It describes the mechanism and never comments on the player's choice.
    pub copy: String,
}

/// Why a ledger was refused at registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerError {
    /// The entry's id, or its position when it has none.
    pub entry: String,
    pub problem: String,
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "entry {}: {}", self.entry, self.problem)
    }
}

impl std::error::Error for LedgerError {}

/// Words that judge a choice rather than describe a mechanism (MISSION never-list 6).
const JUDGING: [&str; 10] = [
    "lucky", "unlucky", "hot", "cold", "due", "should", "smart", "mistake", "foolish", "wise",
];

/// A game's ledger, in the order it names its entries.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Ledger {
    pub entries: Vec<HookEntry>,
}

impl Ledger {
    /// No hooks: what a game without a ledger has.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The ledger in `json` (an array of entries), checked as [`Ledger::check`] does.
    ///
    /// # Errors
    /// Every problem found, each naming its entry: a missing class, kind, trigger, off-state
    /// or copy; an exact entry without a formula or whose copy holds a number that is not a
    /// placeholder bound to it; a mechanism-only entry without a citation or carrying a
    /// numeric literal other than its measured rate.
    pub fn parse(json: &str) -> Result<Self, Vec<LedgerError>> {
        let value: Value = serde_json::from_str(json).map_err(|error| {
            vec![LedgerError {
                entry: "ledger".into(),
                problem: format!("not JSON: {error}"),
            }]
        })?;
        let Value::Array(items) = value else {
            return Err(vec![LedgerError {
                entry: "ledger".into(),
                problem: "a ledger is an array of entries".into(),
            }]);
        };
        let mut errors = Vec::new();
        let mut entries = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let name = item
                .get("id")
                .and_then(Value::as_str)
                .map_or_else(|| format!("#{}", index + 1), str::to_owned);
            let mut missing = |field: &str| {
                if item.get(field).is_none_or(Value::is_null) {
                    errors.push(LedgerError {
                        entry: name.clone(),
                        problem: format!("lacks its {field}"),
                    });
                    true
                } else {
                    false
                }
            };
            let fields = ["id", "name", "class", "kind", "trigger", "off", "copy"];
            let lacks = fields.iter().fold(false, |any, field| missing(field) | any);
            let kind = item.get("kind").and_then(Value::as_str);
            let lacks = match kind {
                Some("exact") => missing("formula") | lacks,
                Some("mechanism_only") => missing("citation") | missing("does") | lacks,
                _ => lacks,
            };
            if lacks {
                continue;
            }
            match serde_json::from_value::<HookEntry>(item.clone()) {
                Ok(entry) => entries.push(entry),
                Err(error) => errors.push(LedgerError {
                    entry: name,
                    problem: format!("malformed: {error}"),
                }),
            }
        }
        let ledger = Self { entries };
        if let Err(mut found) = ledger.check() {
            errors.append(&mut found);
        }
        if errors.is_empty() {
            Ok(ledger)
        } else {
            Err(errors)
        }
    }

    /// Checks the typed ledger's own rules (L5's test).
    ///
    /// # Errors
    /// Every problem found.
    pub fn check(&self) -> Result<(), Vec<LedgerError>> {
        let mut errors = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in &self.entries {
            let mut problem = |problem: String| {
                errors.push(LedgerError {
                    entry: entry.id.clone(),
                    problem,
                });
            };
            let snake = !entry.id.is_empty()
                && entry.id.starts_with(|c: char| c.is_ascii_lowercase())
                && entry
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            if !snake {
                problem("its id is not snake_case".into());
            }
            if !seen.insert(entry.id.clone()) {
                problem("its id is not unique".into());
            }
            if entry.name.trim().is_empty() {
                problem("lacks its name".into());
            }
            if entry.copy.trim().is_empty() {
                problem("lacks its copy".into());
            }
            match (entry.class, entry.off) {
                (HookClass::Rule, OffState::Priced) => {}
                (HookClass::Rule, _) => {
                    problem("a rule entry has no off-state: it stays and is priced".into());
                }
                (_, OffState::Priced) => {
                    problem("only a rule entry stays priced at the plain table".into());
                }
                _ => {}
            }
            let bound: &[&str] = match &entry.kind {
                HookKind::Exact { formula } => formula.placeholders(),
                HookKind::MechanismOnly { does, citation } => {
                    if entry.class == HookClass::Rule {
                        problem("a rule entry is priced: it must be exact".into());
                    }
                    if does.trim().is_empty() {
                        problem("lacks what it does".into());
                    }
                    if citation.source.trim().is_empty()
                        || !citation.link.starts_with("https://")
                        || !(1900..=2100).contains(&citation.year)
                    {
                        problem("lacks a citation (source, year and an https link)".into());
                    }
                    if has_digit(does) {
                        problem(format!("what it does holds a numeric literal: {does:?}"));
                    }
                    &MEASURED
                }
            };
            match placeholders(&entry.copy) {
                Err(literal) => problem(format!(
                    "its copy holds a number that is not a placeholder: {literal:?}"
                )),
                Ok(names) => {
                    for name in names {
                        if !bound.contains(&name.as_str()) {
                            problem(format!("its copy's {{{name}}} is not bound to it"));
                        }
                    }
                }
            }
            if has_digit(&entry.name) {
                problem("its name holds a numeric literal".into());
            }
            let lower = format!(" {} ", entry.copy.to_lowercase());
            for word in JUDGING {
                let spaced = lower
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|token| token == word);
                if spaced {
                    problem(format!(
                        "its copy judges the player's choice ({word:?}): describe the mechanism"
                    ));
                }
            }
            for text in [&entry.name, &entry.copy] {
                if let Some(word) = off_voice(text) {
                    problem(format!("{text:?} breaks the voice card ({word:?})"));
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Word stems the voice card keeps off every screen and agent-visible string (brand
/// `voice/voice-card.md`, "Banned in copy", diagnosing and clinic words, and rule 5's word for
/// this ledger): a word starting with one of these is out.
pub const OFF_VOICE_STEMS: [&str; 17] = [
    "hook",
    "earn",
    "yield",
    "apy",
    "invest",
    "bonus",
    "streak",
    "addict",
    "sick",
    "loser",
    "busted",
    "degen",
    "report",
    "patient",
    "exhibit",
    "classroom",
    "countdown",
];

/// Phrases the voice card keeps off every screen.
pub const OFF_VOICE_PHRASES: [&str; 5] = [
    "free bet",
    "don't miss",
    "last chance",
    "come back",
    "case file",
];

/// The first word or phrase in `text` the voice card keeps off screens, if any.
#[must_use]
pub fn off_voice(text: &str) -> Option<String> {
    let lower = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|word| !word.is_empty())
        .collect();
    for word in &words {
        if let Some(stem) = OFF_VOICE_STEMS.iter().find(|stem| word.starts_with(**stem)) {
            return Some((*stem).to_owned());
        }
        if *word == "finding" || *word == "findings" {
            return Some("finding".into());
        }
    }
    let joined = format!(" {} ", words.join(" "));
    OFF_VOICE_PHRASES
        .iter()
        .find(|phrase| joined.contains(&format!(" {phrase} ")))
        .map(|phrase| (*phrase).to_owned())
}

fn has_digit(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit())
}

/// The placeholder names in `copy`, or the first number written outside a placeholder.
fn placeholders(copy: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut rest = copy;
    loop {
        let (before, after) = match rest.split_once('{') {
            Some(split) => split,
            None => (rest, ""),
        };
        if let Some(at) = before.find(|c: char| c.is_ascii_digit()) {
            let literal: String = before[at..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
                .collect();
            return Err(literal);
        }
        if after.is_empty() && !rest.contains('{') {
            return Ok(names);
        }
        let Some((name, tail)) = after.split_once('}') else {
            return Err("{".into());
        };
        names.push(name.trim().to_owned());
        rest = tail;
    }
}

/// The economy's exact ratio, or none for a zero denominator. The session's sums and ratios
/// use `Ratio`'s cancellation-aware checked operations (`src/economy/ratio.rs`), never a second
/// arithmetic: a figure past the exact range is none (S27).
fn exact(n: i128, d: i128) -> Option<Ratio> {
    Ratio::new(n, d).ok()
}

/// C as the economy writes it (`n/d` or `n`).
fn parse(text: &str) -> Option<Ratio> {
    text.parse().ok()
}

/// `value` rounded half away from zero to `places` decimals, with a true minus sign.
/// An exact nonzero that would round to zero keeps its exact fraction instead.
///
/// Representability (S27 item 5): the figure is printed whenever |value|·10^places, rounded,
/// fits i128. Every step is checked, and each digit is drawn without forming 10·rest, so no
/// intermediate overflows below that bound, whatever the denominator. Past it the formatter
/// prints the value's exact `n/d` text: never a clamped, saturated or wrong figure, and never
/// a panic.
fn decimal(value: Ratio, places: u32) -> String {
    rounded(value, places)
        .filter(|shown| value.is_zero() || shown.bytes().any(|digit| matches!(digit, b'1'..=b'9')))
        .unwrap_or_else(|| value.to_string().replacen('-', "−", 1))
}

/// `decimal`'s figure, or none when |value|·10^places, rounded, does not fit i128.
fn rounded(value: Ratio, places: u32) -> Option<String> {
    let magnitude = if value.numer() < 0 {
        value.checked_neg().ok()?
    } else {
        value
    };
    // The economy's ratio is reduced with a positive denominator.
    let (num, den) = (magnitude.numer(), magnitude.denom());
    let mut whole = num.checked_div(den)?;
    let mut rest = num.checked_rem(den)?;
    for _ in 0..places {
        // 10·rest = digit·den + next, by ten additions of rest modulo den (rest, next < den).
        let (mut digit, mut next) = (0_i128, 0_i128);
        for _ in 0..10 {
            let room = den.checked_sub(next)?;
            if rest >= room {
                next = next.checked_sub(den.checked_sub(rest)?)?;
                digit = digit.checked_add(1)?;
            } else {
                next = next.checked_add(rest)?;
            }
        }
        whole = whole.checked_mul(10)?.checked_add(digit)?;
        rest = next;
    }
    // Half away from zero: rest/den ≥ 1/2, that is rest ≥ den − rest.
    if rest >= den.checked_sub(rest)? {
        whole = whole.checked_add(1)?;
    }
    let sign = if value.numer() < 0 && whole != 0 {
        "−"
    } else {
        ""
    };
    let digits = whole.to_string();
    let width = usize::try_from(places).ok()?;
    if width == 0 {
        return Some(format!("{sign}{digits}"));
    }
    let padded = format!("{digits:0>len$}", len = width.checked_add(1)?);
    let (units, fraction) = padded.split_at(padded.len().checked_sub(width)?);
    Some(format!("{sign}{units}.{fraction}"))
}

/// Atomic units in coins with the unit's symbol: `0.53 CMLOC`, at as many places as the
/// unit's atomic count has digits after its first; none for a unit of no atomic units or
/// when the coin divide is past the exact range (never a confident figure at a wrong scale).
fn coins(amount: Ratio, unit: &Unit) -> Option<String> {
    let places = unit.atomic_per_unit.checked_ilog10()?;
    let per = i128::from(unit.atomic_per_unit);
    let value = amount.checked_div(Ratio::integer(per)).ok()?;
    Some(format!("{} {}", decimal(value, places), unit.symbol))
}

/// `share` as a percentage: `5.26%`; none past the exact range.
fn percent(share: Ratio) -> Option<String> {
    let value = share.checked_mul(Ratio::integer(100)).ok()?;
    Some(format!("{}%", decimal(value, 2)))
}

const HOUR_MS: i128 = 3_600_000;

/// The worker's mining as the session cost is priced in it (miner.rs: COREMINE mined over the
/// epochs collected, four 15-minute epochs an hour).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiningRate {
    /// COREMINE atomic units (10⁻⁶) the worker reports mined.
    pub mined_atomic: u128,
    pub epochs_collected: u64,
}

/// Coremine's 15-minute epochs in an hour.
pub const EPOCHS_PER_HOUR: i128 = 4;

impl MiningRate {
    /// The rate in the worker status view `miner` (`miner_status`'s value), when it has one.
    #[must_use]
    pub fn from_view(miner: &Value) -> Option<Self> {
        let mined_atomic = miner["mined"]["atomic"].as_str()?.parse().ok()?;
        let epochs_collected = miner["epochs_collected"].as_u64()?;
        Some(Self {
            mined_atomic,
            epochs_collected,
        })
    }

    /// COREMINE an hour as an exact ratio of ledger atomic units an hour, at `per` ledger
    /// atomic units a coin; `None` when nothing has been collected yet.
    fn per_hour(self, per: u64) -> Option<Ratio> {
        let mined = i128::try_from(self.mined_atomic).ok()?;
        if mined == 0 || self.epochs_collected == 0 {
            return None;
        }
        // mined / 10⁶ coins over `epochs` epochs, four epochs an hour, in ledger atomic units.
        exact(
            mined
                .checked_mul(EPOCHS_PER_HOUR)?
                .checked_mul(i128::from(per))?,
            i128::from(crate::miner::COREMINE_ATOMIC)
                .checked_mul(i128::from(self.epochs_collected))?,
        )
    }
}

/// The session cost's exact value while an accepted book was unpriced: the economy's code.
pub const UNPRICED: &str = "unpriced";
/// Its figure on the receipt.
pub const UNKNOWN: &str = "unknown";

/// A span of mining time as a receipt figure: `≈ 0.42 h`, `< 0.01 h`, or `0 h` for none.
fn hours_figure(hours: Ratio) -> String {
    // Time already has an explicit nonzero bound below the display quantum.
    let shown = rounded(hours, 2).unwrap_or_else(|| decimal(hours, 2));
    if hours.is_zero() {
        "0 h".into()
    } else if shown == "0.00" {
        "< 0.01 h".into()
    } else {
        format!("≈ {shown} h")
    }
}

/// The session cost in mining time (S21 §3): measured from the worker's status, or unknown,
/// never estimated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MiningTime {
    /// The worker's measured rate and the session cost in it.
    Measured {
        /// COREMINE an hour, in the ledger's coins: `1.20 CMLOC`.
        rate_text: String,
        /// The session's Σ C in hours of mining, exactly (`n/d`).
        hours: String,
        /// The receipt figure: `≈ 0.42 h`.
        hours_text: String,
        /// The cost an hour at the current pace, in hours of mining an hour, once the pace
        /// is measured.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        per_hour: Option<String>,
    },
    /// No rate to price with: the figure says unknown, and `reason` says why.
    Unknown { reason: String },
}

/// The session's cost (S21 §3): what the accepted books were expected to cost, the realized
/// net beside it, the pace, and the cost in mining time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCost {
    /// Σ C of the session's accepted books, exactly, in atomic units (`n/d`).
    pub expected_cost: String,
    /// The same in coins: `0.53 CMLOC`.
    pub expected_cost_text: String,
    /// The session's realized net (Σ settled net), atomic units.
    pub net: i64,
    pub net_text: String,
    /// Rounds settled this session.
    pub rounds: u64,
    /// The measured pace, bounded by the cadence table at the session's rate; `None` until two
    /// Commits have been made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds_per_hour: Option<String>,
    /// C a round × rounds an hour at that pace, in coins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_per_hour_text: Option<String>,
    pub mining: MiningTime,
}

/// The math on the table (S21; brand guide section 7), served beside the snapshot (`Reply.math`) at every open
/// table: numbers only, every one evaluated here from the economy's quotes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableMath {
    /// The quote line, always under the layout: each rule entry the table prices table-wide
    /// (`target_edge`), its copy filled, in ledger order. An entry not yet priced is left out.
    pub quote_line: Vec<String>,
    /// Each bet on the table and its own price (the edge on its pink tag): C over the stake of
    /// one chip on that target alone, as the economy quotes it. A target the economy cannot
    /// quote alone has no tag.
    pub edges: BTreeMap<String, String>,
    pub session: SessionCost,
}

/// One book's receipt (the bet slip), served in the quote at a table whose game registers its
/// ledger: the figures the slip prints, every one evaluated here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slip {
    /// The book's stake in coins.
    pub stake_text: String,
    /// What a win pays, for a book on one target (`35 to 1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pays: Option<String>,
    /// The stake less C, in coins.
    pub expected_back_text: String,
    /// C over the stake: the price, on the tag.
    pub house_edge: String,
    /// The receipt as it prints, in order: a plain lowercase label and a figure with its unit;
    /// the price is the one line marked `price` (it goes on the tag). Served whole so the
    /// browser prints and prices nothing.
    pub lines: Vec<ReceiptLine>,
}

/// One printed line of a receipt: `house edge ···· 5.26%`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptLine {
    pub label: String,
    pub figure: String,
    /// The house's price: set on the pink tag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub price: bool,
}

impl ReceiptLine {
    fn new(label: &str, figure: &str) -> Self {
        Self {
            label: label.to_owned(),
            figure: figure.to_owned(),
            price: false,
        }
    }
}

/// One ledger entry evaluated for this session: internal (tests, audits), never served.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryView {
    pub id: String,
    /// Firings this session (while in force, for a switchable entry).
    pub fired: u64,
    /// In force: a rule always; a switchable entry while the plain table is off.
    pub active: bool,
    /// Whether every placeholder of its copy has a value yet.
    pub priced: bool,
    /// The copy with its placeholders filled (`—` until priced).
    pub text: String,
}

/// The round in flight, as the tracker reads it.
#[derive(Default)]
struct Flight {
    returns: PublicBook,
    net: i64,
    /// An outcome was drawn: only then is the commit a round. A commit that only collects
    /// an owed payout is none (CR-29).
    drawn: bool,
    /// The pace's marks before this commit: a commit that draws nothing gives them back.
    paced_from: (Option<u64>, Option<u64>),
}

/// One session's ledger counts and costs, fed with every public event it emits.
#[derive(Default)]
pub struct Tracker {
    ledger: Ledger,
    /// The fastest round the open table's cadence plays at each rate, in milliseconds.
    floors: BTreeMap<Rate, u64>,
    /// A target alone as the economy quoted it, keyed by (target, amount): at amount 0 one
    /// chip on it (the quote line's and an unstaked target's price), otherwise the target at
    /// that staked amount (a staked target's tag: Banker's truncated commission makes the
    /// edge depend on the amount). Each holds (C, stake). A price holds only for the table
    /// state that produced it: every event that can move a quote (a round credited, a shoe
    /// dealt or reshuffled, another chip) clears it, and the reply that follows prices again
    /// (S27).
    targets: BTreeMap<(String, i64), (Ratio, i64)>,
    /// A book of one bet at a table that quotes no target alone, priced whole: (target, C,
    /// stake), replaced each reply.
    lone: Option<(String, Ratio, i64)>,
    fired: BTreeMap<String, u64>,
    rounds: u64,
    cost: Ratio,
    /// Accepted books whose C the session cannot sum (the economy's `unpriced`, or a sum past
    /// the exact range): while any is held, the session's cost is unknown.
    unpriced_books: u64,
    net: i64,
    last_book: Option<(Ratio, i64)>,
    commits: u64,
    first_at: Option<u64>,
    last_at: Option<u64>,
    rate: Rate,
    in_run: bool,
    flight: Option<Flight>,
    /// The selected chip, as the stream last showed it.
    chip: Option<i64>,
}

impl Tracker {
    /// A table opened: its ledger and the fastest round its cadence plays at each rate. The
    /// target prices start again (each table prices its own targets), the counts when the
    /// ledger changes; the session cost runs on.
    pub fn table(&mut self, ledger: Ledger, floors: BTreeMap<Rate, u64>) {
        if ledger != self.ledger {
            self.fired.clear();
        }
        self.stale();
        self.ledger = ledger;
        self.floors = floors;
    }

    /// The table state moved: every price quoted on the old state is dropped, to be priced
    /// again on the reply that follows.
    fn stale(&mut self) {
        self.targets.clear();
        self.lone = None;
    }

    /// Whether the open table has a ledger (and so serves the math).
    #[must_use]
    pub fn has_ledger(&self) -> bool {
        !self.ledger.is_empty()
    }

    /// The open table's ledger.
    #[must_use]
    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// The targets the quote line prices that have no price yet.
    #[must_use]
    pub fn unpriced_targets(&self) -> Vec<String> {
        self.ledger
            .entries
            .iter()
            .filter_map(|entry| match &entry.kind {
                HookKind::Exact {
                    formula: Formula::TargetEdge { target },
                } if !self.has_target_price(target, 0) => Some(target.clone()),
                _ => None,
            })
            .collect()
    }

    /// Which of the staked `targets` (target, amount) have no price at that amount yet.
    #[must_use]
    pub fn unpriced<'a>(
        &self,
        targets: impl IntoIterator<Item = (&'a String, &'a i64)>,
    ) -> Vec<(String, i64)> {
        targets
            .into_iter()
            .filter(|(target, amount)| !self.has_target_price(target, **amount))
            .map(|(target, amount)| (target.clone(), *amount))
            .collect()
    }

    /// Whether `target` has its own price at `amount` (0: one chip), quoted alone (not as a
    /// book of one bet).
    #[must_use]
    pub fn has_target_price(&self, target: &str, amount: i64) -> bool {
        self.targets.contains_key(&(target.to_owned(), amount))
    }

    /// `target`'s own price at `amount` (0: one chip): C over the stake of it alone
    /// (`5.26%`), once priced.
    #[must_use]
    pub fn edge(&self, target: &str, amount: i64) -> Option<String> {
        let key = (target.to_owned(), amount);
        let (cost, stake) = self.targets.get(&key).copied().or_else(|| {
            self.lone
                .as_ref()
                .filter(|(lone, _, _)| lone == target)
                .map(|(_, cost, stake)| (*cost, *stake))
        })?;
        cost.checked_div(Ratio::integer(i128::from(stake)))
            .ok()
            .and_then(percent)
    }

    /// The book of one bet, priced whole (`target`, C, stake), or none.
    pub fn price_lone_bet(&mut self, priced: Option<(String, String, i64)>) {
        self.lone = priced.and_then(|(target, cost, stake)| {
            Some((target, parse(&cost)?, stake)).filter(|_| stake > 0)
        });
    }

    /// `target` alone at `amount` (0: one chip), as the economy quoted it: its exact C and
    /// its stake.
    pub fn price_target(&mut self, target: &str, amount: i64, expected_cost: &str, stake: i64) {
        if let Some(cost) = parse(expected_cost).filter(|_| stake > 0) {
            self.targets
                .insert((target.to_owned(), amount), (cost, stake));
        }
    }

    /// Counts a firing of every entry `matches` accepts.
    fn fire(&mut self, matches: impl Fn(&HookEntry) -> bool) {
        for entry in &self.ledger.entries {
            if matches(entry) {
                *self.fired.entry(entry.id.clone()).or_default() += 1;
            }
        }
    }

    /// Reads one public event of the session.
    pub fn observe(&mut self, event: &PublicEvent) {
        match &event.body {
            EventBody::RateChanged { rate } => {
                self.rate = *rate;
                let to = *rate;
                self.fire(
                    |entry| matches!(entry.trigger, Trigger::RateChange { to: t } if t == to),
                );
            }
            EventBody::BookChanged { command, .. } => {
                let command = command.clone();
                self.fire(|entry| matches!(&entry.trigger, Trigger::Command { command: c } if *c == command));
            }
            EventBody::RunStarted { .. } => {
                self.in_run = true;
                self.fire(|entry| matches!(&entry.trigger, Trigger::Command { command } if command == "run"));
            }
            EventBody::RunFinished { .. } => self.in_run = false,
            EventBody::Committed { book, at, .. } => self.committed(book, *at),
            EventBody::Accepted {
                stake,
                expected_cost,
                ..
            } => {
                let summed = parse(expected_cost)
                    .and_then(|cost| Some((cost, self.cost.checked_add(cost).ok()?)));
                if let Some((cost, sum)) = summed {
                    self.cost = sum;
                    self.last_book = Some((cost, *stake));
                } else {
                    self.unpriced_books += 1;
                }
            }
            EventBody::OutcomeDetermined { returns, .. } => {
                if let Some(flight) = self.flight.as_mut() {
                    flight.drawn = true;
                    for (target, gross) in returns {
                        *flight.returns.entry(target.clone()).or_default() += gross;
                    }
                }
            }
            EventBody::Settled { net, .. } => {
                self.net += net;
                if let Some(flight) = self.flight.as_mut() {
                    flight.net += net;
                }
            }
            EventBody::Credited { .. } => {
                self.credited();
                self.stale();
            }
            EventBody::Shoe { .. } => self.stale(),
            EventBody::ChipSelected { chip } => {
                if self.chip.replace(*chip) != Some(*chip) {
                    self.stale();
                }
            }
            EventBody::Refused {
                intent: Some(_), ..
            } => self.flight = None,
            _ => {}
        }
    }

    /// A Commit: a single round (not a Run's) fires
    /// the `commit` command and the book's compositions.
    fn committed(&mut self, book: &PublicBook, at: u64) {
        let paced_from = (self.first_at, self.last_at);
        self.commits += 1;
        self.first_at.get_or_insert(at);
        self.last_at = Some(at);
        self.flight = Some(Flight {
            paced_from,
            ..Flight::default()
        });
        if self.in_run {
            return;
        }
        self.fire(
            |entry| matches!(&entry.trigger, Trigger::Command { command } if command == "commit"),
        );
        let book = book.clone();
        self.fire(|entry| composes(&entry.trigger, &book));
    }

    /// A round was credited: its reveal entries fire as its settlement says.
    fn credited(&mut self) {
        let Some(flight) = self.flight.take() else {
            return;
        };
        if !flight.drawn {
            // Only a payout collected: no round revealed, and no step of the pace.
            self.commits = self.commits.saturating_sub(1);
            (self.first_at, self.last_at) = flight.paced_from;
            return;
        }
        self.rounds += 1;
        let won_something = flight.returns.values().any(|gross| *gross > 0);
        let net = flight.net;
        self.fire(|entry| match &entry.trigger {
            Trigger::Reveal { when, .. } => match when {
                RevealWhen::Always => true,
                RevealWhen::NetWin => net > 0,
                RevealWhen::NetLoss => net < 0,
                RevealWhen::LossWithWin => net < 0 && won_something,
            },
            _ => false,
        });
    }

    /// A drawer's read (`statistics`, `favourites`, `account`) was served.
    pub fn observe_read(&mut self, drawer: &str) {
        self.fire(|entry| matches!(&entry.trigger, Trigger::Drawer { drawer: d } if d == drawer));
    }

    /// The most rounds an hour the cadence allows at `rate`, when it bounds them.
    fn bound(&self, rate: Rate) -> Option<Ratio> {
        let floor = *self.floors.get(&rate)?;
        if floor == 0 {
            return None;
        }
        exact(HOUR_MS, i128::from(floor))
    }

    /// The measured pace (Commits an hour between the first and the last), bounded by the
    /// cadence at the session's rate.
    fn pace(&self) -> Option<Ratio> {
        let (first, last) = (self.first_at?, self.last_at?);
        if self.commits < 2 || last <= first {
            return None;
        }
        let measured = exact(
            i128::from(self.commits - 1) * HOUR_MS,
            i128::from(last - first),
        )?;
        Some(match self.bound(self.rate) {
            Some(bound) if bound < measured => bound,
            _ => measured,
        })
    }

    /// The values an entry's placeholders take, with `book` the (C, stake) a book-bound
    /// formula prices (the last accepted book).
    fn values(
        &self,
        entry: &HookEntry,
        unit: &Unit,
        book: Option<(Ratio, i64)>,
    ) -> BTreeMap<&'static str, String> {
        let mut values = BTreeMap::new();
        let edge = |(cost, stake): (Ratio, i64)| {
            cost.checked_div(Ratio::integer(stake.into()))
                .ok()
                .and_then(percent)
        };
        match &entry.kind {
            HookKind::Exact { formula } => match formula {
                Formula::EdgeOverFair => {
                    if let Some(priced) = book.filter(|(_, stake)| *stake > 0) {
                        if let Some(edge) = edge(priced) {
                            values.insert("edge", edge);
                        }
                        if let Some(cost) = coins(priced.0, unit) {
                            values.insert("cost", cost);
                        }
                    }
                }
                Formula::TargetEdge { target } => {
                    let one_chip = self.targets.get(&(target.clone(), 0)).copied();
                    if let Some(edge) = one_chip.and_then(edge) {
                        values.insert("edge", edge);
                    }
                }
                Formula::BookCost => {
                    if let Some((cost, stake)) = book {
                        if let Some(cost) = coins(cost, unit) {
                            values.insert("cost", cost);
                        }
                        if let Some(stake) = coins(Ratio::integer(stake.into()), unit) {
                            values.insert("stake", stake);
                        }
                    }
                }
                Formula::CostPerHour { rate } => {
                    let cost = book.map(|(cost, _)| cost);
                    for (rate, rounds_key, cost_key) in [
                        (*rate, "rounds_per_hour", "cost_per_hour"),
                        (Rate::Normal, "base_rounds_per_hour", "base_cost_per_hour"),
                    ] {
                        if let Some(bound) = self.bound(rate) {
                            values.insert(rounds_key, bound.floor().to_string());
                            if let Some(per_hour) = cost
                                .and_then(|cost| cost.checked_mul(bound).ok())
                                .and_then(|per_hour| coins(per_hour, unit))
                            {
                                values.insert(cost_key, per_hour);
                            }
                        }
                    }
                }
                Formula::SessionCost => {
                    // Σ C is unknown once a book was accepted unpriced: no figure, so the
                    // line shows `—` and is served unpriced (as the session readout does).
                    if let Some(cost) = self.known_cost().and_then(|cost| coins(cost, unit)) {
                        values.insert("session_cost", cost);
                    }
                    values.insert("rounds", self.rounds.to_string());
                }
            },
            HookKind::MechanismOnly { .. } => {
                let fired = self.fired.get(&entry.id).copied().unwrap_or(0);
                values.insert("fired", fired.to_string());
                values.insert("rounds", self.rounds.to_string());
                if let Some(rate) = exact(i128::from(fired), i128::from(self.rounds))
                    .filter(|_| self.rounds > 0)
                    .and_then(percent)
                {
                    values.insert("rate", rate);
                }
            }
        }
        values
    }

    /// Every entry evaluated for this session: the internal ledger view (counts, measured
    /// rates, filled copy). Never served to a player or an agent.
    #[must_use]
    pub fn entries(&self, unit: &Unit) -> Vec<EntryView> {
        self.ledger
            .entries
            .iter()
            .map(|entry| {
                let (text, priced) = fill(&entry.copy, &self.values(entry, unit, self.last_book));
                EntryView {
                    id: entry.id.clone(),
                    fired: self.fired.get(&entry.id).copied().unwrap_or(0),
                    active: true,
                    priced,
                    text,
                }
            })
            .collect()
    }

    /// The bet slip for a book the economy quoted at C = `expected_cost` on `stake` with
    /// `fees`, with `pays` what a win pays when the book is on one target. Its expected back
    /// is the expected gross return, stake + fees − C (`docs/ECONOMY.md`), in checked exact
    /// arithmetic: a figure past the exact range is no slip.
    #[must_use]
    pub fn slip(
        &self,
        expected_cost: &str,
        stake: i64,
        fees: i64,
        pays: Option<String>,
        unit: &Unit,
    ) -> Option<Slip> {
        if stake <= 0 || fees < 0 {
            return None;
        }
        let cost = parse(expected_cost)?;
        let staked = Ratio::integer(i128::from(stake));
        let paid = staked.checked_add(Ratio::integer(i128::from(fees))).ok()?;
        let back = paid.checked_sub(cost).ok()?;
        let stake_text = coins(staked, unit)?;
        let expected_back_text = coins(back, unit)?;
        let house_edge = percent(cost.checked_div(staked).ok()?)?;
        let mut lines = vec![ReceiptLine::new("stake", &stake_text)];
        if let Some(pays) = &pays {
            lines.push(ReceiptLine::new("pays", pays));
        }
        lines.push(ReceiptLine::new("expected back", &expected_back_text));
        lines.push(ReceiptLine {
            price: true,
            ..ReceiptLine::new("house edge", &house_edge)
        });
        Some(Slip {
            stake_text,
            pays,
            expected_back_text,
            house_edge,
            lines,
        })
    }

    /// The math for the open table, with `book` the bets on it, `unit` the table's currency
    /// and `mining` the worker's rate (`Err`: why there is none).
    #[must_use]
    pub fn math(
        &self,
        book: &PublicBook,
        unit: &Unit,
        mining: Result<MiningRate, &str>,
    ) -> TableMath {
        let quote_line = self
            .ledger
            .entries
            .iter()
            .filter(|entry| {
                entry.class == HookClass::Rule
                    && matches!(
                        entry.kind,
                        HookKind::Exact {
                            formula: Formula::TargetEdge { .. }
                        }
                    )
            })
            .filter_map(|entry| {
                let (text, priced) = fill(&entry.copy, &self.values(entry, unit, None));
                priced.then_some(text)
            })
            .collect();
        let edges = book
            .iter()
            .filter(|(_, stake)| **stake > 0)
            .filter_map(|(target, amount)| Some((target.clone(), self.edge(target, *amount)?)))
            .collect();
        TableMath {
            quote_line,
            edges,
            session: self.cost_view(unit, mining),
        }
    }

    /// The session's Σ C and realized net in coins (every table's, ledger or not): the
    /// reality check's card.
    #[must_use]
    pub fn session_texts(&self, unit: &Unit) -> (String, String) {
        (
            self.known_cost()
                .and_then(|cost| coins(cost, unit))
                .unwrap_or_else(|| UNKNOWN.to_owned()),
            coins(Ratio::integer(i128::from(self.net)), unit).unwrap_or_else(|| UNKNOWN.to_owned()),
        )
    }

    /// The session's Σ C, when every accepted book was priced.
    fn known_cost(&self) -> Option<Ratio> {
        (self.unpriced_books == 0).then_some(self.cost)
    }

    fn cost_view(&self, unit: &Unit, mining: Result<MiningRate, &str>) -> SessionCost {
        let pace = self.pace();
        let known = self.known_cost();
        let per_round = known.filter(|_| self.rounds > 0).and_then(|cost| {
            cost.checked_div(Ratio::integer(i128::from(self.rounds)))
                .ok()
        });
        let per_hour = pace
            .zip(per_round)
            .and_then(|(pace, c)| c.checked_mul(pace).ok());
        let mining = match (known, mining) {
            (None, _) => MiningTime::Unknown {
                reason: "a book of this session was unpriced".into(),
            },
            (Some(_), Err(reason)) => MiningTime::Unknown {
                reason: reason.to_owned(),
            },
            (Some(_), Ok(rate)) => match rate.per_hour(unit.atomic_per_unit) {
                None => MiningTime::Unknown {
                    reason: "the miner has collected no epoch yet".into(),
                },
                Some(rate_per_hour) => {
                    match (
                        self.cost.checked_div(rate_per_hour).ok(),
                        coins(rate_per_hour, unit),
                    ) {
                        (Some(hours), Some(rate_text)) => MiningTime::Measured {
                            rate_text,
                            hours: hours.to_string(),
                            hours_text: hours_figure(hours),
                            per_hour: per_hour
                                .and_then(|cost| cost.checked_div(rate_per_hour).ok())
                                .map(|h| decimal(h, 2)),
                        },
                        // Past the exact range: no figure, never a confident `0 h`.
                        _ => MiningTime::Unknown {
                            reason: "the session cost in mining time is past the exact range"
                                .into(),
                        },
                    }
                }
            },
        };
        SessionCost {
            expected_cost: known.map_or_else(|| UNPRICED.to_owned(), |cost| cost.to_string()),
            expected_cost_text: known
                .and_then(|cost| coins(cost, unit))
                .unwrap_or_else(|| UNKNOWN.to_owned()),
            net: self.net,
            net_text: coins(Ratio::integer(i128::from(self.net)), unit)
                .unwrap_or_else(|| UNKNOWN.to_owned()),
            rounds: self.rounds,
            rounds_per_hour: pace.map(|pace| pace.floor().to_string()),
            cost_per_hour_text: per_hour.and_then(|cost| coins(cost, unit)),
            mining,
        }
    }
}

/// Whether `trigger` is a composition `book` holds.
fn composes(trigger: &Trigger, book: &PublicBook) -> bool {
    let Trigger::Composition { targets, min_legs } = trigger else {
        return false;
    };
    let legs = book
        .iter()
        .filter(|(target, stake)| **stake > 0 && (targets.is_empty() || targets.contains(target)))
        .count();
    u32::try_from(legs).unwrap_or(u32::MAX) >= *min_legs
}

/// `copy` with each placeholder filled from `values`, and whether every one was.
fn fill(copy: &str, values: &BTreeMap<&'static str, String>) -> (String, bool) {
    let mut out = String::new();
    let mut priced = true;
    let mut rest = copy;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, tail)) = after.split_once('}') else {
            break;
        };
        if let Some(value) = values.get(name.trim()) {
            out.push_str(value);
        } else {
            priced = false;
            out.push('—');
        }
        rest = tail;
    }
    out.push_str(rest);
    (out, priced)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_find_names_and_the_first_literal() {
        assert_eq!(
            placeholders("costs {cost} a {rate}"),
            Ok(vec!["cost".to_owned(), "rate".to_owned()])
        );
        assert_eq!(placeholders("about 5.26 per cent"), Err("5.26".into()));
        assert_eq!(placeholders("{edge} then 3"), Err("3".into()));
    }

    #[test]
    fn exact_ratios_sum_and_round_half_away_from_zero() {
        let a = parse("1/3").unwrap_or(Ratio::ZERO);
        let b = parse("2/3").unwrap_or(Ratio::ZERO);
        assert_eq!(a.checked_add(b), Ok(Ratio::ONE));
        let thousandths = |n| exact(n, 1000).unwrap_or(Ratio::ZERO);
        assert_eq!(decimal(thousandths(5), 2), "0.01");
        assert_eq!(decimal(thousandths(-5), 2), "−0.01");
        assert_eq!(decimal(thousandths(-1), 2), "−1/1000");
        assert_eq!(decimal(thousandths(-4), 2), "−1/250");
        assert_eq!(decimal(thousandths(1234), 0), "1");
    }

    /// S27 item 5: the formatter on its own. A denominator past `i128::MAX / 10` draws its
    /// digits without forming 10·rest; the edge is |value|·10^places, rounded, equal to
    /// `i128::MAX`, and one past it prints the exact `n/d` text.
    #[test]
    fn the_formatter_rounds_to_the_edge_of_i128_and_prints_exact_text_past_it() {
        let ratio = |n, d| exact(n, d).unwrap_or(Ratio::ZERO);
        // 1/(2¹²⁶ + 1): the old `floor_shifted` path formed 10·rest past i128.
        let wide = (1_i128 << 126) + 1;
        assert_eq!(decimal(ratio(1, wide), 2), format!("1/{wide}"));
        assert_eq!(decimal(ratio(-1, wide), 2), format!("−1/{wide}"));
        assert_eq!(decimal(ratio(wide - 1, wide), 2), "1.00");
        assert_eq!(
            decimal(ratio(wide / 2, wide), 0),
            ratio(wide / 2, wide).to_string()
        );
        assert_eq!(decimal(ratio(wide / 2 + 1, wide), 0), "1");
        // Half-way at 0 and 2 places, with the sign.
        assert_eq!(decimal(ratio(1, 2), 0), "1");
        assert_eq!(decimal(ratio(-1, 2), 0), "−1");
        assert_eq!(decimal(ratio(5, 2), 0), "3");
        assert_eq!(decimal(ratio(1, 200), 2), "0.01");
        assert_eq!(decimal(ratio(-1, 200), 2), "−0.01");
        assert_eq!(decimal(ratio(-12_345, 100), 2), "−123.45");
        assert_eq!(decimal(ratio(-123_455, 1000), 2), "−123.46");
        // The edge: i128::MAX/100 at 2 places is i128::MAX hundredths exactly.
        assert_eq!(
            decimal(ratio(i128::MAX, 100), 2),
            "1701411834604692317316873037158841057.27"
        );
        assert_eq!(
            decimal(ratio(-i128::MAX, 100), 2),
            "−1701411834604692317316873037158841057.27"
        );
        // One past: 2¹²⁶/50 is i128::MAX + 1 hundredths, not representable: the exact text
        // (`2¹²⁵/25`), never a clamped or saturated figure. Further past, the same.
        let one_past = ratio(1_i128 << 126, 50);
        assert_eq!(
            decimal(one_past, 2),
            "42535295865117307932921825928971026432/25"
        );
        let past = ratio(i128::MAX, 99);
        assert_eq!(decimal(past, 2), past.to_string());
        // More places than i128 carries: zero still prints; anything else is exact text.
        assert_eq!(decimal(Ratio::ZERO, 40), format!("0.{}", "0".repeat(40)));
        assert_eq!(decimal(ratio(1, 3), 40), "1/3");
    }

    #[test]
    fn exact_price_text_preserves_tiny_values_signs_units_and_true_zero() {
        let unit = Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        };
        for (n, d, places, expected) in [
            (0, 1, 2, "0.00"),
            (123, 100, 2, "1.23"),
            (-123, 100, 2, "−1.23"),
            (1, 3, 2, "0.33"),
            (-2, 3, 2, "−0.67"),
            (1, 201, 2, "1/201"),
            (-1, 201, 2, "−1/201"),
            (1, 200, 2, "0.01"),
            (-1, 200, 2, "−0.01"),
            (1, 3, 0, "1/3"),
            (-1, 3, 0, "−1/3"),
            (i128::MIN, 1, 2, "−170141183460469231731687303715884105728"),
        ] {
            let value = Ratio::new(n, d).expect("valid ratio");
            let shown = decimal(value, places);
            assert_eq!(shown, expected);
            if shown.contains('/') {
                assert_eq!(shown.replace('−', "-").parse::<Ratio>(), Ok(value));
            }
        }
        for (n, sign) in [(1, ""), (-1, "−")] {
            let value = Ratio::new(n, 1_000_000).expect("tiny ratio");
            assert_eq!(
                coins(value, &unit),
                Some(format!("{sign}1/100000000 CMLOC"))
            );
            assert_eq!(percent(value), Some(format!("{sign}1/10000%")));
            let wide = Ratio::new(n * 100, i128::MAX).expect("wide ratio");
            let shown = coins(wide, &unit).expect("representable coin ratio");
            assert_eq!(shown, format!("{sign}1/{} CMLOC", i128::MAX));
            assert_eq!(
                shown
                    .trim_end_matches(" CMLOC")
                    .replace('−', "-")
                    .parse::<Ratio>(),
                Ok(Ratio::new(n, i128::MAX).expect("exact coin ratio")),
            );
        }
        assert_eq!(coins(Ratio::ZERO, &unit), Some("0.00 CMLOC".into()));
        assert_eq!(percent(Ratio::ZERO), Some("0.00%".into()));
        assert_eq!(
            hours_figure(Ratio::new(1, 1000).expect("hours")),
            "< 0.01 h"
        );
    }
    /// A figure past the exact range is none, never a confident zero (S27 round 2): a priced
    /// session whose Σ C has a denominator the coin or mining-rate divide cannot carry shows
    /// its cost and mining time as unknown.
    #[test]
    fn a_figure_past_the_exact_range_is_unknown_never_zero() {
        let unit = Unit {
            symbol: "CMLOC".into(),
            atomic_per_unit: 100,
        };
        // 2¹²⁷ − 1 is prime: no cancellation against the coin or the rate.
        let tiny = exact(1, i128::MAX).unwrap_or(Ratio::ONE);
        let tracker = Tracker {
            cost: tiny,
            ..Tracker::default()
        };
        let rate = MiningRate {
            mined_atomic: 1_200_000,
            epochs_collected: 4,
        };
        let view = tracker.cost_view(&unit, Ok(rate));
        assert_eq!(view.expected_cost, tiny.to_string());
        assert_eq!(view.expected_cost_text, UNKNOWN, "{view:?}");
        assert!(
            matches!(view.mining, MiningTime::Unknown { .. }),
            "{:?}",
            view.mining
        );
        assert_eq!(tracker.session_texts(&unit).0, UNKNOWN);
        // A cost whose percentage of the stake overflows: no slip, never a 0.00% edge.
        let vast = exact(i128::MAX, 3).unwrap_or(Ratio::ONE);
        let slip = tracker.slip(&vast.to_string(), 1, 0, None, &unit);
        assert!(slip.is_none(), "{slip:?}");
    }
}
