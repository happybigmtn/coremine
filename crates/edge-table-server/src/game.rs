//! The game module seam (spec "The game module seam"): what each game gives the Table
//! Server. A module owns its book model over its roster, turns the shared command grammar
//! into book edits and public events, builds the quote request for its book, names its
//! table rules for the ledger's `validate_book` hook, reads its own outcome, and publishes
//! its cadence table. Settlement stays in the game's adapter and `rules.rs`, behind the
//! ledger backend.
//!
//! Modules plug in through a [`GameRegistry`]; the server core never names a game.
use crate::price::{PricedBet, TablePrice};
use crate::{
    backend::{Admissibility, LiveLimit, QuoteView},
    decide::{DecideRefusal, Offer},
    favourites::BookFacts,
    protocol::{EventBody, PublicBook, Rate, Refusal, TableInfo, Unit},
    seat::{Step, TableSeat},
};
use craps_terminal::economy::{
    quote::{
        types::{GameId, QuoteRequest},
        validate::ValidateBook,
    },
    run_draw::NativeRound,
    run_pricing,
    run_projection::{self, MethodSlot},
};
use serde::Serialize;
use serde_json::Value;

/// A book edit in the shared grammar, each the meaning of one key of the game's key map.
/// Targets and chips are the roster's IDs and the table's denominations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameCommand {
    SelectChip {
        value: i64,
    },
    Place {
        target: String,
        chips: u32,
    },
    /// A racetrack bundle: one chip on the pocket `centre` and `count` wheel neighbours
    /// each side.
    PlaceNeighbours {
        centre: String,
        count: u8,
    },
    /// One chip off `target`.
    Remove {
        target: String,
    },
    Undo,
    Clear,
    Rebet,
    Double,
    /// A saved favourite's book, added to the felt as one edit, all or nothing.
    PlaceFavourite {
        book: PublicBook,
    },
}

/// What an accepted edit did: the events it emits and the reply's `ok` detail (such as the
/// targets a double held at their maximum).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub events: Vec<EventBody>,
    pub detail: Value,
}

impl Edit {
    /// An edit whose reply carries no detail.
    #[must_use]
    pub fn events(events: Vec<EventBody>) -> Self {
        Self {
            events,
            detail: Value::Object(serde_json::Map::new()),
        }
    }
}

/// One target as the hover tooltip shows it, before the ledger is asked: what the table
/// knows, and the books the server quotes for the cost row and the admissibility.
#[derive(Clone, Debug)]
pub struct TargetQuote {
    pub id: String,
    pub name: String,
    /// The profit ratio paid on a win, `n` in `n:1` (its whole part where it is not whole).
    pub payout: u16,
    /// The payout as the table prints it, where `payout` cannot say it (`0.95:1`,
    /// `25:1 / 200:1`, `1:1 – 30:1`); `None` where `payout` is exact.
    pub payout_line: Option<String>,
    /// The target's stake in the current book.
    pub stake: i64,
    /// The selected chip.
    pub chip: i64,
    /// The target's own maximum stake.
    pub limit: i64,
    /// What the table still lets the target take (its maximum, the balance and the table
    /// limit), and the rule of whichever binds.
    pub room: i64,
    pub room_rule: &'static str,
    /// The selected chip on this target alone: the cost row's book.
    pub alone: QuoteRequest,
    /// The current book with the chip added, or the table's refusal of that placement.
    pub added: Result<QuoteRequest, Refusal>,
}

/// A target's ledger reading from a table that owns its admission (`GameModule::quote_plan`):
/// whether its next commit would admit what the selected chip adds, and the target's live
/// single-bet limit, both on the table's own draw. Each is its own result, as the backend's
/// readings are: the admission is read only of a placement the table accepts
/// (`TargetQuote::added`), so a failure to read it never hides the table's own refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetAdmission {
    pub admissibility: Result<Admissibility, Refusal>,
    pub live_limit: Result<LiveLimit, Refusal>,
}

/// A count-aware quote of a bundle target (MB-30: a target naming a count of units): what the table
/// computes in Rust; the core adds the ledger's cost of `alone` and the house's verdict on
/// `after`. The target's single-leg live-limit probe ([`TargetQuote::alone`]) stays separate.
#[derive(Clone, Debug)]
pub struct BundleQuote {
    /// Units in the bundle.
    pub count: u64,
    /// The price of one unit.
    pub price: i64,
    /// The bundle's own stake: `count` × `price`.
    pub stake: i64,
    /// The book's units and stake after the purchase.
    pub count_after: u64,
    pub total_after: i64,
    /// The room left under each table limit after the purchase, by the limit's rule name, in
    /// atomic units (0 where the limit is reached or passed).
    pub room: Vec<(&'static str, i64)>,
    /// The bundle alone, when it can be built (the ledger prices it).
    pub alone: Option<QuoteRequest>,
    /// The would-be book, when it can be built (the house answers it).
    pub after: Option<QuoteRequest>,
    /// The most units the table lets one book hold: the house's room is searched up to it.
    pub max_count: u64,
    /// The table's request for a book of `count` units at `price`, or `None` above its
    /// limit: the core asks the house about books larger than `after` with it.
    pub request: fn(count: u64, price: i64) -> Option<QuoteRequest>,
}

impl BundleQuote {
    /// The room left under the house after the purchase (MB-30), in atomic units: the
    /// largest book of `count_after..=max_count` units that `admits` (the house's verdict on
    /// a request), found by halving, less the book after the purchase. A multi-unit book's
    /// house exposure is not linear in one leg's live limit, so the house is asked about
    /// whole books. 0 when it refuses the would-be book (pass `after_admitted`); capped by
    /// the table's unit limit, past which no book is built to ask about.
    ///
    /// # Errors
    /// Whatever `admits` returns.
    pub fn house_room<E>(
        &self,
        after_admitted: bool,
        mut admits: impl FnMut(&QuoteRequest) -> Result<bool, E>,
    ) -> Result<i64, E> {
        if !after_admitted {
            return Ok(0);
        }
        let (mut lo, mut hi) = (self.count_after, self.max_count.max(self.count_after));
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            let ok = match (self.request)(mid, self.price) {
                Some(request) => admits(&request)?,
                None => false,
            };
            if ok {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let units = i64::try_from(lo - self.count_after).unwrap_or(i64::MAX);
        Ok(units.saturating_mul(self.price))
    }
}

/// Why a table-drawn table offers no Runs: they are played through the ledger, which this
/// table does not draw (S2; Codex review codex-139aff31).
pub const TABLE_DRAWN_RUNS: &str = "Runs unavailable · not offered at this table yet";

/// A table as the lobby lists it: its working title (ADR 0008), its round in one line,
/// whether it can be opened and why not, and whether it offers a projection and Runs, in
/// the economy's own words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableListing {
    pub game: String,
    pub name: String,
    /// The round in one line ("one spin of a double-zero wheel").
    pub round: String,
    pub available: bool,
    /// Why the table cannot be opened, when it cannot.
    pub reason: Option<String>,
    pub projection: Availability,
    pub runs: Availability,
    /// A few of the table's roster target IDs, as examples for an agent (S6: the tool
    /// descriptions name no game's targets; each table names its own).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    /// The shared grammar's tools only this table takes (others refuse them
    /// `not_at_this_table`), each with what it does here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<TableCommand>,
    /// The table's price, from the economy's law rows (S23): the edge on the lobby tile's
    /// price tag and the quote line's terms. Absent for a table that serves none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<TablePrice>,
    /// How the table's rounds are drawn; a table-drawn table needs a table seat.
    #[serde(skip)]
    pub draws: Draws,
}

/// A tool of the shared grammar that a table takes and others do not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableCommand {
    pub tool: String,
    /// What it does at this table, with example arguments.
    pub description: String,
}

/// How a game's rounds are drawn (ADR 0002).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Draws {
    /// The core admits the book and the ledger draws the economy's native round.
    #[default]
    Ledger,
    /// The game plays its round through a table seat and returns its steps.
    Table,
}

/// What `open` gives a table: the identity's spendable balance, the ledger backend's name
/// and currency, and, for a table-drawn game on a backend with a local economy, its seat.
#[derive(Debug)]
pub struct OpenContext {
    pub spendable: i64,
    pub backend: String,
    pub unit: Unit,
    pub seat: Option<TableSeat>,
}

/// Why a table-drawn table cannot be opened on a backend that offers no table seat.
pub const NOT_ON_THIS_NETWORK: &str = "Not on this network yet";

/// The refusal of a command the open table's game does not have.
#[must_use]
pub fn not_at_this_table() -> Refusal {
    Refusal::new("not_at_this_table", "This table has no such command", None)
}

/// What a table refused on this ledger tells the developer to do: start the funded local
/// profile (`serve --funded-local`, CR-MB1 "Decision for local play").
pub const FUNDED_LOCAL_HINT: &str = "start with --funded-local";

/// Why a table whose smallest book this ledger refuses at admission cannot be opened: the
/// economy's rule, then [`FUNDED_LOCAL_HINT`].
#[must_use]
pub fn refused_on_this_ledger(refusal: &Refusal) -> String {
    format!(
        "{}: this ledger's house admits not even the table's smallest book; {FUNDED_LOCAL_HINT}",
        refusal.reason
    )
}

/// Why a listed table whose module has not landed cannot be opened.
pub const ARRIVING: &str = "Arriving: this table is being built";

impl TableListing {
    /// An open table of the economy's `game`, with its projection and Runs lines from the
    /// economy (see [`Availability::projection`] and [`Availability::runs`]).
    #[must_use]
    pub fn open(game: GameId, name: &str, round: &str) -> Self {
        Self {
            game: game.ledger_name().into(),
            name: name.into(),
            round: round.into(),
            available: true,
            reason: None,
            projection: Availability::projection(game),
            runs: Availability::runs(game),
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        }
    }

    /// The listing with its price, read from the law rows `bets` are quoted from (see
    /// [`TablePrice::of`]). A table whose rows cannot be read is listed without a price,
    /// never with a typed one.
    #[must_use]
    pub fn priced(mut self, bets: &[PricedBet<'_>]) -> Self {
        self.price = TablePrice::of(bets).ok();
        self
    }

    /// The listing with example roster targets an agent can place on.
    #[must_use]
    pub fn with_targets(mut self, targets: &[&str]) -> Self {
        self.targets = targets.iter().map(|t| (*t).to_owned()).collect();
        self
    }

    /// The listing with a tool only this table takes, and what it does here.
    #[must_use]
    pub fn with_command(mut self, tool: &str, description: &str) -> Self {
        self.commands.push(TableCommand {
            tool: tool.into(),
            description: description.into(),
        });
        self
    }

    /// The listing of a table-drawn game.
    #[must_use]
    pub fn table_drawn(self) -> Self {
        // A Run is played through the ledger (`TableInfo.runs`); a table-drawn table commits
        // none, so its listing does not offer what the economy prices but the table cannot play.
        let runs = if self.runs.available {
            Availability::unavailable(TABLE_DRAWN_RUNS)
        } else {
            self.runs
        };
        Self {
            draws: Draws::Table,
            runs,
            ..self
        }
    }

    /// The listing as a backend without table seats shows it: a table-drawn table is not on
    /// its network.
    #[must_use]
    pub fn without_seats(&self) -> Self {
        let mut listing = self.clone();
        if listing.draws == Draws::Table && listing.available {
            listing.available = false;
            listing.reason = Some(NOT_ON_THIS_NETWORK.into());
        }
        listing
    }

    /// A game's slot before its module lands: listed with the [`ARRIVING`] reason, and
    /// refused `table_unavailable` when opened.
    #[must_use]
    pub fn arriving(game: GameId, name: &str, round: &str) -> Self {
        Self {
            available: false,
            reason: Some(ARRIVING.into()),
            ..Self::open(game, name, round)
        }
    }
}

/// Whether something is offered, and why not when it is not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Availability {
    pub available: bool,
    pub reason: Option<String>,
}

impl Availability {
    #[must_use]
    pub fn offered() -> Self {
        Self {
            available: true,
            reason: None,
        }
    }

    #[must_use]
    pub fn unavailable(reason: &str) -> Self {
        Self {
            available: false,
            reason: Some(reason.into()),
        }
    }

    /// Whether `project` has a method for `game` (`run_projection::method_slot`); where it
    /// has none, the player-facing reason the economy gives for Runs
    /// (`UnavailableReason::message()`), never the developer's reservation.
    #[must_use]
    pub fn projection(game: GameId) -> Self {
        match (
            run_projection::method_slot(game),
            run_pricing::availability(game),
        ) {
            (MethodSlot::IndependentDraws, _) => Self::offered(),
            (MethodSlot::Reserved(_), Err(reason)) => Self::unavailable(reason.message()),
            (MethodSlot::Reserved(_), Ok(())) => {
                Self::unavailable("No projection for this table yet")
            }
        }
    }

    /// Runs for `game`: offered where the economy prices them, otherwise the economy's
    /// disclosure (`run_pricing::availability`). A table commits them only when its game
    /// reads a Run's outcome (`GameModule::run_outcome`) and the ledger draws its rounds.
    #[must_use]
    pub fn runs(game: GameId) -> Self {
        match run_pricing::availability(game) {
            Ok(()) => Self::offered(),
            Err(reason) => Self::unavailable(reason.message()),
        }
    }
}

/// One game behind the seam. A module instance is one session's table.
pub trait GameModule {
    /// The table as the viewer draws it, opened for an identity with `context.spendable`
    /// atomic units on the backend `context.backend` counting in `context.unit`; a
    /// table-drawn game also receives its seat.
    fn open(&mut self, context: OpenContext) -> TableInfo;

    /// What the table shows right after `table_opened`, before any round: its shoe, its
    /// public game state. Only unpaced `Shoe` and `GameState` steps belong here; the core
    /// emits them in order with no stamp. None by default.
    fn opening(&mut self) -> Vec<Step> {
        Vec::new()
    }

    /// The chip the table selects at opening when it is not the ladder's first (MB-30): the
    /// core announces it as `chip_selected` right after `table_opened`, so every fold shows
    /// the price the table quotes and books. `None` (the default): the ladder's first.
    fn selected_chip(&self) -> Option<i64> {
        None
    }

    /// The table's printed roster, served on `table_opened` (and so in the snapshot): the
    /// figures and payout lines the felt prints, so a client prints the terms this server
    /// pays rather than a copy of its own. Opaque to the core. None by default.
    fn printed(&self) -> Option<Value> {
        None
    }

    /// How the game's rounds are drawn; ledger-drawn unless the game says otherwise.
    fn draws(&self) -> Draws {
        Draws::Ledger
    }

    /// Plays the committed book of a table-drawn game through its seat and returns the
    /// round's steps in order (`accepted` or `refused`, the reveal, `settled`, `credited`).
    ///
    /// # Errors
    /// A refusal before anything was accepted (the book is released): an owed payable, or a
    /// ledger-drawn game, which is never asked.
    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        Err(not_at_this_table())
    }

    /// [`Self::play`] for a round committed at Playback Rate `rate` (the rate its `committed`
    /// event carries), so a game that paces its reveal by rate stamps that rate's offsets. The
    /// core plays table-drawn rounds through this; a game whose reveal ignores the rate keeps
    /// the default, which plays as [`Self::play`].
    ///
    /// # Errors
    /// As [`Self::play`].
    fn play_at_rate(&mut self, rate: Rate) -> Result<Vec<Step>, Refusal> {
        let _ = rate;
        self.play()
    }

    /// The rest of a round whose steps stopped at `accepted` (the economy accepted its book
    /// and could not settle it yet; the core holds the round committed): its reveal,
    /// `settled` and `credited` once the economy settles that same book. `None` when the
    /// game holds no such round.
    ///
    /// # Errors
    /// `round_unsettled` while the economy still cannot settle it; the round stays held.
    fn catch_up(&mut self) -> Option<Result<Vec<Step>, Refusal>> {
        None
    }

    /// [`Self::play`] for the round of public intent `intent` at Playback Rate `rate`, for a
    /// game whose cadence stamps its steps from them; others play as
    /// [`Self::play_at_rate`] (which, by default, plays as [`Self::play`]). The core plays
    /// table-drawn rounds through this.
    ///
    /// # Errors
    /// As [`Self::play`].
    fn play_round(&mut self, intent: u64, rate: Rate) -> Result<Vec<Step>, Refusal> {
        let _ = intent;
        self.play_at_rate(rate)
    }

    /// Why the table cannot be left now (ADR 0006): a contract the ledger holds open until
    /// a later round resolves it, in the game's words ("Pass Line working on 6 — roll until
    /// it resolves"). While it is `Some`, `open_table` is refused with it.
    fn obligation(&self) -> Option<String> {
        None
    }

    /// Takes `offer`, one of the deciding round's offers that `decide` admitted (S4): the
    /// game makes its native owner call (the money authority: the economy's typed
    /// decision, never a second stake debit) and returns the stage's steps, revealed after the
    /// `decided` that the core emits first: any `StakeAdded` read from the acknowledged
    /// transition, the reveal, and either the next `Offered` or the round's settlement.
    ///
    /// # Errors
    /// A refusal before the owner acknowledged anything (`Economy`), which changes nothing;
    /// or `RecoveryRequired` when the table failed after the owner acknowledged, which stops
    /// the round's decisions. A game without decisions offers none.
    fn decide(&mut self, offer: &Offer) -> Result<Vec<Step>, DecideRefusal> {
        let _ = offer;
        Err(DecideRefusal::NotOffered)
    }

    /// Applies one edit: the events it emits, or the refusal that changed nothing.
    ///
    /// # Errors
    /// The refusal value.
    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal>;

    /// One target for the hover tooltip and `quote(target)`.
    ///
    /// # Errors
    /// The target is not on the table's roster.
    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal>;

    /// The bundle `target` names, counted (MB-30); `None` (the default) for a target that is
    /// not a bundle.
    fn bundle_quote(&self, target: &str) -> Option<BundleQuote> {
        let _ = target;
        None
    }

    /// The one-leg request the ledger's live single-bet limit of `target` is read on, where
    /// the tooltip's priced request (`TargetQuote::alone`) carries more than that target's
    /// leg: a target the economy prices only beside another (a side bet beside its spot's
    /// main bet, CR-BJ6 §2). `None` by default: `alone` is that one leg.
    fn target_limit_request(&self, target: &str) -> Option<QuoteRequest> {
        let _ = target;
        None
    }

    /// `target` alone at its staked `amount`, the book its tag is priced on (S27 item 3), for a
    /// table whose one-chip book (`TargetQuote::alone`) may have no leg at the selected chip: a
    /// lone chip raised to the target's minimum. A context leg keeps its one-chip stake. `None`
    /// by default: the server sets the one-chip book's leg at the chip to `amount`.
    fn staked_alone(&self, target: &str, amount: i64) -> Option<QuoteRequest> {
        let _ = (target, amount);
        None
    }

    /// The tooltip's admission and live limit of `target`, from a table that owns its
    /// admission: its books ride a draw it keeps, or one more chip joins a book of several
    /// targets (a pending contract draw, a one-roll book of several legs). `None` by default:
    /// the backend reads `TargetQuote::added` and the live limit of `alone` on a fresh draw.
    fn target_admission(&self, target: &str) -> Option<TargetAdmission> {
        let _ = target;
        None
    }

    /// The quote request for the current book.
    ///
    /// # Errors
    /// The book is empty.
    fn quote_request(&self) -> Result<QuoteRequest, Refusal>;

    /// A table-drawn game's quote for its complete submission plan, when it owns the
    /// ordered admission preflight. Other games use the backend's single-book quote.
    fn quote_plan(&self) -> Option<Result<QuoteView, Refusal>> {
        None
    }

    /// How many new ledger books the next commit would submit. Continuing books the
    /// ledger already holds needs no new admission budget.
    fn admission_books(&self) -> u64 {
        1
    }

    /// Whether the next commit adds no exposure beyond obligations already admitted: it
    /// submits no new book and no added or increased stake, and only collects a payout the
    /// table already owes or plays out contracts the ledger already holds. Duty of care
    /// admits such a commit under every limit, so money already at stake is never stranded
    /// (CR-29). None by default.
    fn adds_no_exposure(&self) -> bool {
        false
    }

    /// The table's own settlement rules, for the ledger's `validate_book` hook.
    fn rules(&self) -> &dyn ValidateBook;

    /// Closes the book to edits and returns the book it commits. A game whose rules change
    /// the book at commit (a submission pass that trims or removes previews) returns the
    /// changed book; the core then announces it as `book_changed {command: "submit"}` before
    /// `committed`, with the difference back in the balance.
    ///
    /// # Errors
    /// The book is empty or already committed.
    fn commit(&mut self) -> Result<PublicBook, Refusal>;

    /// The ledger refused the committed book: it stays on the table and bets reopen.
    fn release(&mut self);

    /// Reads the drawn outcome against the committed book: its public form and each
    /// target's gross return. The book becomes the previous book.
    ///
    /// # Errors
    /// The outcome is another game's, or no book is committed.
    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal>;

    /// Reads a Run round's drawn outcome against the committed book, which stays committed
    /// for the next round (a Run's chips are locked for the whole Run): its public form and
    /// each target's gross return. A game without Runs refuses.
    ///
    /// # Errors
    /// The outcome is another game's, no book is committed, or the game has no Runs.
    fn run_outcome(&self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let _ = outcome;
        Err(Refusal::new(
            "runs_unavailable",
            "This table commits no Runs",
            None,
        ))
    }

    /// How long a Run holds a round's Result before its next round commits, at Playback
    /// Rate `rate`, from the game's cadence table.
    fn run_hold_ms(&self, rate: Rate) -> u64 {
        let _ = rate;
        0
    }

    /// The ledger credited the identity: `available` is its new spendable balance.
    fn credited(&mut self, available: i64);

    /// Seam requests R9 and R10: the events an account movement (deposit, withdrawal, claim)
    /// or a round's credit produces at this table, emitted in that reply right after
    /// `deposited`, `withdrawn`, `claimed` or the round's `credited`, and after
    /// [`Self::credited`]. A game whose book reserves more than its stakes (a fee) returns a
    /// `book_changed` carrying the authoritative balance (spendable less stakes and fees), and
    /// a `chip_selected` when the movement or the credit lowered the chip. A game whose
    /// balance is spendable less `total_bet` returns nothing.
    fn after_movement(&mut self) -> Vec<EventBody> {
        Vec::new()
    }

    /// Seam request R9: what the book on the felt reserves (stakes plus fees), when that
    /// differs from `total_bet`; withdrawal admission keeps it in the account. `None`: the
    /// book reserves exactly its `total_bet`.
    fn reserved(&self) -> Option<i64> {
        None
    }

    /// How long after its Commit round `round` (the ledger's public book ID) reveals its
    /// Result at Playback Rate `rate`, from the game's cadence table; a game without one
    /// reveals at once.
    fn reveal_after_ms(&self, round: &str, rate: Rate) -> u64 {
        let _ = (round, rate);
        0
    }

    /// The last settled book, which rebet restores (empty before the first round).
    fn previous_book(&self) -> PublicBook {
        PublicBook::new()
    }

    /// What a favourite of `book` shows: the fewest of the table's chips that make it up and
    /// the numbers it covers (a game that names none shows one chip per target).
    ///
    /// # Errors
    /// A target that is not on the table's roster.
    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        Ok(BookFacts {
            chips: u32::try_from(book.len()).unwrap_or(u32::MAX),
            numbers: Vec::new(),
        })
    }

    /// The statistics drawer's figures for `history`, the identity's own outcomes at this
    /// game, newest first (a JSON object the server adds the game, the window and the
    /// history to). A game without statistics refuses.
    ///
    /// # Errors
    /// `statistics_unavailable`, or an outcome the game cannot read.
    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        let _ = history;
        Err(Refusal::new(
            "statistics_unavailable",
            "This table has no statistics",
            None,
        ))
    }

    /// Whether the economy, on the ledger behind `seat`, admits the table's smallest book now
    /// (a table-drawn game's listing probe, MB-27): its quote and admission, writing nothing.
    /// The identity's own balance is not the probe's concern; a purchase shows it. A game
    /// that does not say is admitted.
    ///
    /// # Errors
    /// The economy's refusal of the smallest book (its rule and words).
    fn admits_smallest_book(&self, seat: &TableSeat) -> Result<(), Refusal> {
        let _ = seat;
        Ok(())
    }

    /// Whether the game's cadence table has Playback Rate `rate`; a session cannot choose a
    /// rate its table has not got. Every game has Normal.
    fn has_rate(&self, rate: Rate) -> bool {
        rate == Rate::Normal
    }

    /// The game's ledger (S21; internal engineering, never served): every rule and every
    /// mechanism the table uses, named once as data, which the server checks at open and
    /// evaluates into the numbers it serves (the snapshot's `math`, each quote's `slip`). A
    /// game registers its own beside its other seams, usually as
    /// `Ledger::parse(include_str!("ledger.json"))`. None by default: a table without a
    /// ledger serves no math, and its screen is unchanged.
    fn hooks(&self) -> crate::hooks::Ledger {
        crate::hooks::Ledger::none()
    }
}

type Factory = Box<dyn Fn() -> Box<dyn GameModule>>;

/// The games a Table Server offers, in lobby order.
#[derive(Default)]
pub struct GameRegistry {
    entries: Vec<(TableListing, Option<Factory>)>,
    /// Ledgers attached to games from outside their modules (`serve --ledger-fixture`, for
    /// journeys): each replaces its game's own.
    ledgers: std::collections::BTreeMap<String, crate::hooks::Ledger>,
}

impl GameRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The registry every Table Server starts with: every game's slot, in lobby order
    /// ([`crate::games::register_all`]).
    #[must_use]
    pub fn standard() -> Self {
        let mut registry = Self::new();
        crate::games::register_all(&mut registry);
        registry
    }

    /// Adds a game; a later registration of the same game replaces the earlier one, in
    /// its place in the lobby.
    pub fn register(
        &mut self,
        listing: TableListing,
        factory: impl Fn() -> Box<dyn GameModule> + 'static,
    ) {
        self.insert(listing, Some(Box::new(factory)));
    }

    /// Lists a table no module serves yet: a slot whose listing says why it is not open.
    pub fn list(&mut self, listing: TableListing) {
        self.insert(listing, None);
    }

    fn insert(&mut self, listing: TableListing, factory: Option<Factory>) {
        let entry = (listing, factory);
        match self
            .entries
            .iter()
            .position(|(e, _)| e.game == entry.0.game)
        {
            Some(at) => self.entries[at] = entry,
            None => self.entries.push(entry),
        }
    }

    /// Attaches `ledger` to `game`'s tables in place of the ledger its module registers: a
    /// test fixture (a journey's stub ledger), never a game's own registration.
    pub fn attach_ledger(&mut self, game: &str, ledger: crate::hooks::Ledger) {
        self.ledgers.insert(game.to_owned(), ledger);
    }

    /// The ledger attached to `game` from outside its module, if any.
    #[must_use]
    pub fn attached_ledger(&self, game: &str) -> Option<&crate::hooks::Ledger> {
        self.ledgers.get(game)
    }

    /// Every table, in lobby order.
    pub fn listings(&self) -> impl Iterator<Item = &TableListing> {
        self.entries.iter().map(|(listing, _)| listing)
    }

    /// Every table, in lobby order, as an identity with `seat` (or without one) sees it: a
    /// table-drawn table is not on a network without seats, and is unavailable, with
    /// [`refused_on_this_ledger`], where the ledger refuses its smallest book.
    #[must_use]
    pub fn listings_at(&self, seat: Option<&TableSeat>) -> Vec<TableListing> {
        self.entries
            .iter()
            .map(|(listing, factory)| match (seat, factory) {
                (None, _) => listing.without_seats(),
                (Some(seat), Some(factory))
                    if listing.available && listing.draws == Draws::Table =>
                {
                    match factory().admits_smallest_book(seat) {
                        Ok(()) => listing.clone(),
                        Err(refusal) => TableListing {
                            available: false,
                            reason: Some(refused_on_this_ledger(&refusal)),
                            ..listing.clone()
                        },
                    }
                }
                (Some(_), _) => listing.clone(),
            })
            .collect()
    }

    /// The listing of `game`, if it is listed.
    #[must_use]
    pub fn listing(&self, game: &str) -> Option<&TableListing> {
        self.listings().find(|listing| listing.game == game)
    }

    /// A new table of `game`.
    ///
    /// # Errors
    /// `unknown_table` for a game that is not listed; `table_unavailable`, with the
    /// listing's reason, for one that is listed but not open.
    pub fn open(&self, game: &str) -> Result<Box<dyn GameModule>, Refusal> {
        let (listing, factory) = self
            .entries
            .iter()
            .find(|(listing, _)| listing.game == game)
            .ok_or_else(|| Refusal::new("unknown_table", format!("No table named {game}"), None))?;
        match factory {
            Some(factory) if listing.available => Ok(factory()),
            _ => Err(Refusal::new(
                "table_unavailable",
                listing
                    .reason
                    .clone()
                    .unwrap_or_else(|| format!("{} is not open", listing.name)),
                None,
            )),
        }
    }
}
