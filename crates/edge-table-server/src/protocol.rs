//! The versioned public event stream and the public snapshot (spec "The Table Server"): one
//! schema every transport shares (MCP replies now, the browser's WebSocket next), and the
//! snapshot as a pure function of the stream, [`Snapshot::fold`]. The server itself builds
//! the snapshot it serves with that same fold, so there is no second copy of table state
//! that could drift from what a viewer can rebuild.
//!
//! Amounts are integers of the ledger's atomic unit (hundredths of a COREMINE on the local
//! ledger). No event carries a future draw: an outcome appears only in
//! `outcome_determined`, after the backend has determined and settled it.
use crate::cards::{PublicCard, ShoeView};
use crate::decide::Offer;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The event schema's version; every event carries it as `v`. Version 2 adds `game_state`
/// and the snapshot's `game`, and the card protocol's `dealt`, `turned` and `shoe` with the
/// snapshot's `cards` and `shoe` (ADR 0004), and books that outlive the round (ADR 0006:
/// `book_changed.locked`, `settled.book_id`, the snapshot's `locked`); every addition is
/// omitted when empty, so a game that uses none of them differs from version 1 only in this
/// number.
pub const EVENT_SCHEMA: u32 = 2;

/// How many outcomes the snapshot's history keeps, newest first.
pub const HISTORY_DEPTH: usize = 100;

/// A book as the protocol carries it: each target ID's stake.
pub type PublicBook = BTreeMap<String, i64>;

/// A Playback Rate (ADR 0004): when rounds execute and how they are revealed, never what
/// they cost or pay. It belongs to the session, is shared by every viewer and applies from the
/// next round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rate {
    /// The reference's Normal timing, about 15 s to the Result.
    #[default]
    Normal,
    /// The reference's Fast timing, about 7–8 s to the Result, a full spin every round.
    Turbo,
    /// A Run compressed into about one breath (CM-51).
    Ultra,
}

impl Rate {
    /// The rate's name on every surface.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Turbo => "turbo",
            Self::Ultra => "ultra",
        }
    }
}

/// One event of the public stream, numbered from 1 in the order the server emitted it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicEvent {
    pub v: u32,
    pub seq: u64,
    #[serde(flatten)]
    pub body: EventBody,
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventBody {
    /// A table was opened (or reopened): everything a viewer needs to draw it.
    TableOpened {
        table: TableInfo,
        balance: i64,
        /// The table's printed roster as its game serves it (each target's figures and
        /// payout lines, opaque to the core and the shell): the terms the felt prints come
        /// from the server that pays them. Omitted where the game serves none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        printed: Option<Value>,
    },
    ChipSelected {
        chip: i64,
    },
    /// The book after an edit, with the total bet and what is left to place. After
    /// `credited`, `command: "carry"` puts back the layout that rides into the next round;
    /// after a movement, a game whose book reserves a fee sends its authoritative `balance`;
    /// `locked` names its targets held by open ledger books (omitted when empty), which
    /// `remove` refuses and `clear` and `double` skip. A carry may be stamped `reveal_at`:
    /// when its round's bets open, on the presentation clock (omitted: at once).
    BookChanged {
        command: String,
        book: PublicBook,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        locked: BTreeSet<String>,
        total_bet: i64,
        balance: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reveal_at: Option<u64>,
    },
    /// The session's Playback Rate changed; it applies from the next Commit.
    RateChanged {
        rate: Rate,
    },
    /// The book was committed and is closed to edits.
    Committed {
        intent: u64,
        book: PublicBook,
        stake: i64,
        /// The Commit on the server's presentation clock (Unix milliseconds).
        at: u64,
        /// The Playback Rate the round is revealed at: the session's at the Commit.
        #[serde(default)]
        rate: Rate,
    },
    /// The ledger admitted the book on these terms.
    Accepted {
        intent: u64,
        book_id: String,
        quote_id: String,
        stake: i64,
        fees: i64,
        expected_cost: String,
        credit: String,
        run: Option<String>,
    },
    /// The round waits for a decision (S4): what is on offer, at public decision revision
    /// `revision` (the decisions the round has taken), which a `decide` must name. Without an
    /// `intent` (omitted on the wire) the offers are a table's between-round options, such as a
    /// standing toggle or a commission mode, and the phase does not change.
    Offered {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        intent: Option<u64>,
        offers: Vec<Offer>,
        revision: u32,
    },
    /// A decision was taken; `at` (presentation clock, Unix milliseconds) anchors the
    /// `reveal_at` of the stage it starts.
    Decided {
        intent: u64,
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        revision: u32,
        at: u64,
    },
    /// A decision added principal to the round's book (double, split, insurance): derived
    /// from the economy's acknowledged transition, never a second debit. Its kind is
    /// `stake_kind` on the wire, since `kind` names the event.
    StakeAdded {
        intent: u64,
        book_id: String,
        amount: i64,
        #[serde(rename = "stake_kind")]
        kind: String,
    },
    /// The game's outcome and each target's gross return.
    OutcomeDetermined {
        intent: u64,
        outcome: Value,
        returns: PublicBook,
        /// When the Result is revealed, on the server's presentation clock (Unix
        /// milliseconds): the game's cadence table at the session's Playback Rate.
        reveal_at: u64,
        /// Set only on a held round's recovery: the presentation anchor `reveal_at` counts
        /// from (the recovery's, not the held Commit's, MB-61), so a client plans the draw
        /// from it and never replays the wait the hold already was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reveal_from: Option<u64>,
        /// Set with `reveal_from`: the Playback Rate the held round was committed at, which its
        /// Result offset was timed at. A page opened after the Commit never saw it (MB-63).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recovered_rate: Option<Rate>,
        /// Set with `reveal_from`: the held round's accepted book ID (MB-63).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recovered_book_id: Option<String>,
    },
    /// What only the open table's game has (bought cards, a point and its
    /// contracts): it replaces the snapshot's `game` whole. `reveal_at` paces a table-drawn
    /// round's state on the presentation clock, when the state belongs to a reveal.
    GameState {
        state: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reveal_at: Option<u64>,
    },
    /// The book settled: `net` is what the player gained (negative: lost). `book_id` names
    /// the ledger book whenever the intent has more than one (absent: its only book).
    Settled {
        intent: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        book_id: Option<String>,
        gross: i64,
        paid_now: i64,
        queued: i64,
        net: i64,
        /// When it is revealed, on the presentation clock (Unix milliseconds), when the
        /// game's cadence reveals settlement with the Result.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reveal_at: Option<u64>,
    },
    /// The balance after settlement; bets are open again. `reveal_at` as for `settled`.
    Credited {
        intent: u64,
        balance: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reveal_at: Option<u64>,
    },
    /// COREMINE moved from the identity's own wallet into custody.
    Deposited(AccountMove),
    /// COREMINE left custody for the identity's own wallet.
    Withdrawn(AccountMove),
    /// Distribution credits moved into the available balance.
    Claimed(AccountMove),
    /// A committed Run started (spec "The Run composer and committed Runs"): its length,
    /// the Run quote (C exactly N·C), what it reserved, and who started it (`browser` or
    /// `mcp`, which decides whether a hidden tab pauses it).
    RunStarted {
        run: u64,
        runs: u32,
        rate: Rate,
        origin: Origin,
        projection_id: String,
        /// One round's stake; the book is the one on the felt.
        stake: i64,
        total_stake: i64,
        expected_cost: String,
        credit: String,
        worst_outlay: i64,
        sum_max_profit: i64,
        reserved: i64,
        /// When it started, on the presentation clock (Unix milliseconds).
        at: u64,
    },
    /// Round `index` of the open Run settled: its net, the Run's cumulative net (the
    /// realized path's next point) and when the next round is scheduled.
    RunRound {
        run: u64,
        index: u32,
        intent: u64,
        net: i64,
        cumulative: i64,
        next_at: u64,
    },
    /// The Run holds before round `before_round`: `player` (Space) or `tab_hidden` (its
    /// writer's tab has been hidden for 2 s, on the local ledger).
    RunPaused {
        run: u64,
        before_round: u32,
        reason: RunPause,
    },
    RunResumed {
        run: u64,
        next_at: u64,
    },
    /// Enter: every remaining round plays as fast as the ledger allows, in order.
    RunFinishing {
        run: u64,
    },
    /// The Run ended; its summary, identical in form for a gain or a loss.
    RunFinished {
        run: u64,
        summary: RunSummary,
    },
    /// A card reached its spot: face up with its card, or face down (`card: null`) until
    /// `turned`. `index` counts the spot's cards from 0.
    Dealt {
        intent: u64,
        spot: String,
        index: u32,
        card: Option<PublicCard>,
        reveal_at: u64,
    },
    /// A face-down card was turned.
    Turned {
        intent: u64,
        spot: String,
        index: u32,
        card: PublicCard,
        reveal_at: u64,
    },
    /// The shoe's public view: at the table's opening, at each shuffle and after each round.
    Shoe {
        view: ShoeView,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reveal_at: Option<u64>,
    },
    /// A tournament session's edge add-back (ADR TM-0001): the settled book's exact
    /// expected cost `cost` (an exact ratio of atomic points), the whole points `credited` for
    /// it (the add-back accumulator's step, which can be 0 or negative) and the spendable
    /// balance after. It is published with the book's result: `reveal_at` is the Result's
    /// reveal on the presentation clock, when the standings take it.
    AddedBack {
        intent: u64,
        book_id: String,
        cost: String,
        credited: i64,
        balance: i64,
        reveal_at: u64,
    },
    /// A command changed nothing, or the ledger refused an intent.
    Refused {
        command: String,
        intent: Option<u64>,
        #[serde(flatten)]
        refusal: Refusal,
    },
}

/// How a Run ended: the summary tile's figures and its one sentence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub runs: u32,
    pub played: u32,
    /// The Run's realized net over the rounds played.
    pub net: i64,
    /// The expected net of the rounds played, exactly (−C × played).
    pub expected: String,
    /// Whether the net ended inside the projection's 90% range at that round, when the
    /// projection has a checkpoint there (always at the full length).
    pub inside: Option<bool>,
    pub ended: RunEnd,
    /// The round the Run stopped before, when it stopped short.
    pub before_round: Option<u32>,
    pub refusal: Option<Refusal>,
    /// The spendable balance once the reservation is released.
    pub available: i64,
    /// `×1000 · Net −24.10 · expected −31.58 · inside the 90% range`.
    pub text: String,
}

/// The open Run as a viewer draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunState {
    pub run: u64,
    pub runs: u32,
    pub played: u32,
    pub origin: Origin,
    pub projection_id: String,
    pub expected_cost: String,
    pub reserved: i64,
    /// The cumulative net after each round, from 0: the realized path.
    pub path: Vec<i64>,
    pub next_at: u64,
    pub paused: Option<RunPause>,
    pub finishing: bool,
}

/// Who started a Run: a browser tab pauses it when hidden (on the local ledger); an agent's
/// does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Browser,
    Mcp,
}

impl Origin {
    /// The origin of a command from transport session `caller` (a browser socket is `ws-n`).
    #[must_use]
    pub fn of(caller: &str) -> Self {
        if caller.starts_with("ws-") {
            Self::Browser
        } else {
            Self::Mcp
        }
    }
}

/// Why a Run holds before its next round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunPause {
    /// Space (`pause_run`).
    Player,
    /// The writer's tab has been hidden for 2 s (local ledger only).
    TabHidden,
}

/// How a Run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunEnd {
    /// Every round played at the Run's pace.
    Completed,
    /// Enter: the remaining rounds played as fast as the ledger allows.
    Finished,
    /// Esc (`stop_run`) before the next round.
    Stopped,
    /// A capacity, funds, limit or budget refusal before a round.
    Refused,
}

/// An account movement and the balances after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountMove {
    /// Atomic units moved.
    pub amount: i64,
    /// The spendable balance after it.
    pub available: i64,
    /// The identity's own wallet after it, outside custody.
    pub wallet: i64,
    /// Distribution credits still unclaimed.
    pub claimable: i64,
}

/// A refusal value: why, the stable rule name, and the limit it ran into when it has one.
/// An exhausted identity budget is a refusal that also carries its [`Budget`]; a reply then
/// says `budget{rule, used, remaining, resets_at}` instead of `refused{…}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub reason: String,
    pub rule: String,
    pub live_limit: Option<i64>,
    /// Boxed, with `risk`, to keep every `Result<_, Refusal>` small.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<Box<Budget>>,
    /// A tournament risk refusal's figures (`tournament_risk`, F39), in atomic points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<Box<RiskFigures>>,
}

/// The open risk, the refused command's risk, the cap and the room left, in atomic points
/// (a book's risk is the ceiling of its result's standard deviation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskFigures {
    pub open: i64,
    pub book: i64,
    pub cap: i64,
    pub room: i64,
}

impl Refusal {
    #[must_use]
    pub fn new(rule: &str, reason: impl Into<String>, live_limit: Option<i64>) -> Self {
        Self {
            reason: reason.into(),
            rule: rule.into(),
            live_limit,
            budget: None,
            risk: None,
        }
    }

    /// The refusal of an exhausted identity budget.
    #[must_use]
    pub fn budget(budget: Budget) -> Self {
        Self {
            reason: match budget.resets_at {
                Some(resets_at) => format!(
                    "Identity budget {}: {} used, {} left until {resets_at}",
                    budget.rule, budget.used, budget.remaining
                ),
                None => format!(
                    "Identity budget {}: {} used, {} left",
                    budget.rule, budget.used, budget.remaining
                ),
            },
            rule: budget.rule.clone(),
            live_limit: i64::try_from(budget.remaining).ok(),
            budget: Some(Box::new(budget)),
            risk: None,
        }
    }
}

/// An identity budget's state (spec "Identity budgets"): what its period used, the room left
/// and when the period resets (Unix seconds; `None` while no period is open, as for a
/// projection-CPU budget nothing has been charged to yet). A command that meets the bound is
/// answered `budget{rule, used, remaining, resets_at}` instead of `ok`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    pub rule: String,
    pub used: u64,
    pub remaining: u64,
    pub resets_at: Option<i64>,
}

/// A table as a viewer draws it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableInfo {
    pub game: String,
    pub name: String,
    /// The ledger backend: `local` or `devnet`.
    pub backend: String,
    pub unit: Unit,
    pub chips: Vec<i64>,
    pub limits: TableLimits,
    pub roster: RosterSummary,
    /// The game module's cadence table: cue durations per Playback Rate and backend.
    pub cadence: Value,
    /// The table's decision vocabulary (S4): each action's word, key, label and the phases
    /// it can be offered in. Omitted for a table without decisions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<crate::decide::TableAction>,
    /// The Run lengths this table offers, set by the server from the backend and the game
    /// (absent while the table offers no Runs).
    #[serde(default)]
    pub runs: Option<RunOffer>,
}

/// The Run lengths a table offers (spec "The Run composer"): the composer commits up to
/// `committable` rounds and only projects longer Runs, up to `projectable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunOffer {
    pub committable: u32,
    pub projectable: u32,
}

/// The currency amounts are counted in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unit {
    pub symbol: String,
    /// Atomic units per whole coin.
    pub atomic_per_unit: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableLimits {
    pub stake_quantum: i64,
    pub table_limit: i64,
}

/// Which roster the table's target IDs come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterSummary {
    pub artifact: String,
    pub schema: u32,
    pub targets: usize,
}

/// Where the session's book is in its round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// No table is open.
    #[default]
    Closed,
    Open,
    Committed,
    /// A committed round waits for the player's decision (S4).
    Deciding,
}

/// The public snapshot: the state a viewer renders, derived from the event stream alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub schema: u32,
    /// The last event folded in.
    pub seq: u64,
    pub table: Option<TableInfo>,
    pub phase: Phase,
    pub chip: Option<i64>,
    pub book: PublicBook,
    pub total_bet: i64,
    /// What is left to place: the spendable balance less the book.
    pub balance: i64,
    /// The committed intent awaiting its result.
    pub intent: Option<u64>,
    /// The open game's outcomes since the last game change, newest first, at most
    /// [`HISTORY_DEPTH`]. Reopening the same game preserves them.
    pub history: Vec<Value>,
    /// The last round's net, summed over its settlements, until the next commit.
    pub last_net: Option<i64>,
    /// The open Run.
    pub run: Option<RunState>,
    /// The last Run's summary, until the next commit or Run.
    #[serde(default)]
    pub last_run: Option<RunSummary>,
    /// The session's Playback Rate: the next round's.
    #[serde(default)]
    pub rate: Rate,
    /// The open table's own state, from its last `game_state`; omitted while it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<Value>,
    /// What a deciding round offers; empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Offer>,
    /// The revision a `decide` must name while the round decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offers_revision: Option<u32>,
    /// The round's cards by spot (`null` while face down), cleared at the next `committed`;
    /// omitted while there are none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cards: BTreeMap<String, Vec<Option<PublicCard>>>,
    /// The latest shoe view; omitted at a table without a shoe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoe: Option<ShoeView>,
    /// The book's targets held by open ledger books, from the last `book_changed`;
    /// omitted while there are none.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub locked: BTreeSet<String>,
    /// The open table's printed roster, from its `table_opened`; omitted where the game
    /// serves none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printed: Option<Value>,
}

impl Snapshot {
    /// A table opened (or reopened): a fresh snapshot of it, keeping the session's rate and
    /// the history of the same game.
    fn open(&mut self, seq: u64, table: &TableInfo, balance: i64, printed: Option<Value>) {
        *self = Self {
            schema: EVENT_SCHEMA,
            seq,
            chip: table.chips.first().copied(),
            table: Some(table.clone()),
            printed,
            phase: Phase::Open,
            balance,
            history: self.take_history_for(&table.game),
            rate: self.rate,
            ..Self::default()
        };
    }

    /// Offers a round waits on make it `deciding`; between-round offers leave the phase alone.
    fn offer(&mut self, round: bool, offers: &[Offer], revision: u32) {
        if round {
            self.phase = Phase::Deciding;
        }
        self.offers = offers.to_vec();
        self.offers_revision = Some(revision);
    }

    /// The snapshot after `events`, from nothing.
    #[must_use]
    pub fn fold(events: &[PublicEvent]) -> Self {
        let mut snapshot = Self {
            schema: EVENT_SCHEMA,
            ..Self::default()
        };
        for event in events {
            snapshot.apply(event);
        }
        snapshot
    }

    fn place_card(&mut self, spot: &str, index: u32, card: Option<PublicCard>) {
        let cards = self.cards.entry(spot.to_owned()).or_default();
        let at = usize::try_from(index).unwrap_or(usize::MAX);
        if at >= cards.len() {
            cards.resize(at.saturating_add(1), None);
        }
        if let Some(slot) = cards.get_mut(at) {
            *slot = card;
        }
    }

    /// An opening can keep outcomes only when they already belong to that game.
    fn take_history_for(&mut self, game: &str) -> Vec<Value> {
        if self.table.as_ref().is_some_and(|open| open.game == game) {
            std::mem::take(&mut self.history)
        } else {
            Vec::new()
        }
    }

    /// Folds one more event in.
    pub fn apply(&mut self, event: &PublicEvent) {
        self.seq = event.seq;
        if self.apply_run(&event.body) {
            return;
        }
        if self.apply_decision(&event.body) {
            return;
        }
        match &event.body {
            EventBody::TableOpened {
                table,
                balance,
                printed,
            } => self.open(event.seq, table, *balance, printed.clone()),
            EventBody::ChipSelected { chip } => self.chip = Some(*chip),
            EventBody::RateChanged { rate } => self.rate = *rate,
            EventBody::BookChanged {
                book,
                locked,
                total_bet,
                balance,
                ..
            } => {
                self.book.clone_from(book);
                self.locked.clone_from(locked);
                self.total_bet = *total_bet;
                self.balance = *balance;
            }
            EventBody::Committed { intent, .. } => {
                self.phase = Phase::Committed;
                self.intent = Some(*intent);
                self.last_net = None;
                if self.run.is_none() {
                    self.last_run = None;
                }
                self.cards.clear();
            }
            EventBody::Dealt {
                spot, index, card, ..
            } => self.place_card(spot, *index, *card),
            EventBody::Turned {
                spot, index, card, ..
            } => self.place_card(spot, *index, Some(*card)),
            EventBody::Shoe { view, .. } => self.shoe = Some(view.clone()),
            EventBody::OutcomeDetermined { outcome, .. } => {
                self.history.insert(0, outcome.clone());
                self.history.truncate(HISTORY_DEPTH);
            }
            EventBody::GameState { state, .. } => self.game = Some(state.clone()),
            EventBody::Settled { net, .. } => {
                self.last_net = Some(self.last_net.unwrap_or(0) + net);
            }
            // A Run's round leaves its book on the felt and its chips locked.
            EventBody::Credited { balance, .. } if self.run.is_some() => {
                self.intent = None;
                self.balance = *balance;
            }
            EventBody::Credited { balance, .. } => {
                self.phase = Phase::Open;
                self.offers.clear();
                self.offers_revision = None;
                self.intent = None;
                self.book.clear();
                self.locked.clear();
                self.total_bet = 0;
                self.balance = *balance;
            }
            EventBody::Deposited(moved)
            | EventBody::Withdrawn(moved)
            | EventBody::Claimed(moved) => {
                self.balance = moved.available - self.reserved();
            }
            EventBody::AddedBack { balance, .. } => self.balance = balance - self.reserved(),
            EventBody::Refused {
                intent: Some(_), ..
            } => {
                self.phase = Phase::Open;
                self.offers.clear();
                self.offers_revision = None;
                self.intent = None;
            }
            EventBody::Accepted { .. }
            | EventBody::Offered { .. }
            | EventBody::Decided { .. }
            | EventBody::StakeAdded { .. }
            | EventBody::Refused { intent: None, .. }
            | EventBody::RunStarted { .. }
            | EventBody::RunRound { .. }
            | EventBody::RunPaused { .. }
            | EventBody::RunResumed { .. }
            | EventBody::RunFinishing { .. }
            | EventBody::RunFinished { .. } => {}
        }
    }

    /// Folds a round's decision event in (S4): its offers, a decision taken and the stake
    /// a decision added; `false` for any other event.
    fn apply_decision(&mut self, body: &EventBody) -> bool {
        match body {
            EventBody::Offered {
                intent,
                offers,
                revision,
            } => self.offer(intent.is_some(), offers, *revision),
            EventBody::Decided { .. } => {
                self.phase = Phase::Committed;
                self.offers.clear();
            }
            EventBody::StakeAdded { amount, .. } => {
                self.total_bet += amount;
                self.balance -= amount;
            }
            _ => return false,
        }
        true
    }

    /// Folds a Run lifecycle event in; `false` for any other event.
    fn apply_run(&mut self, body: &EventBody) -> bool {
        match body {
            EventBody::RunStarted {
                run,
                runs,
                origin,
                projection_id,
                expected_cost,
                reserved,
                at,
                ..
            } => {
                self.phase = Phase::Committed;
                self.last_run = None;
                self.last_net = None;
                self.run = Some(RunState {
                    run: *run,
                    runs: *runs,
                    played: 0,
                    origin: *origin,
                    projection_id: projection_id.clone(),
                    expected_cost: expected_cost.clone(),
                    reserved: *reserved,
                    path: vec![0],
                    next_at: *at,
                    paused: None,
                    finishing: false,
                });
            }
            EventBody::RunRound {
                index,
                cumulative,
                next_at,
                ..
            } => {
                if let Some(run) = self.run.as_mut() {
                    run.played = *index;
                    run.path.push(*cumulative);
                    run.next_at = *next_at;
                }
            }
            EventBody::RunPaused { reason, .. } => {
                if let Some(run) = self.run.as_mut() {
                    run.paused = Some(*reason);
                }
            }
            EventBody::RunResumed { next_at, .. } => {
                if let Some(run) = self.run.as_mut() {
                    run.paused = None;
                    run.next_at = *next_at;
                }
            }
            EventBody::RunFinishing { .. } => {
                if let Some(run) = self.run.as_mut() {
                    run.finishing = true;
                    run.paused = None;
                }
            }
            EventBody::RunFinished { summary, .. } => {
                self.run = None;
                self.phase = Phase::Open;
                self.intent = None;
                self.balance = summary.available - self.total_bet;
                self.last_run = Some(summary.clone());
            }
            _ => return false,
        }
        true
    }
}

impl Snapshot {
    /// What the book holds back from the available balance: its stake less the locked
    /// targets', which open ledger books have already taken.
    #[must_use]
    pub fn reserved(&self) -> i64 {
        let locked: i64 = self
            .locked
            .iter()
            .filter_map(|target| self.book.get(target))
            .sum();
        self.total_bet - locked
    }
}
