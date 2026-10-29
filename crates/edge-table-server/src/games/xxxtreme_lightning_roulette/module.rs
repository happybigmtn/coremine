//! Stormglass Roulette behind the game module seam (XLR-01): a ledger-drawn table over the
//! 157-target roster. The ledger draws and settles (`play_recoverable(book,
//! FreshIndependent)`); this module turns the shared grammar into book edits, builds the
//! quote request with the rule crate's `economy::request`, names the table rules
//! (`economy::rules()`), folds the drawn round into its public outcome (ADR 0001) and
//! stamps the Result from the branch-aware cadence (XLR-07). It never draws, and money moves
//! only in the ledger: the book model is told the spendable amount and closes its book at
//! settlement.
//!
//! The book is XLR-02's model (XLR-04): `select_chip`, `place`, `remove`, `undo`, `clear`,
//! `double` (its detail names the targets held at their maximum) and `rebet`, each refusal a
//! value in American Roulette's rule vocabulary. `place_neighbours` is refused
//! `not_at_this_table`. `place_favourite` adds a saved book as one edit, all or nothing, and a
//! favourite naming a target this wheel has not got (American Roulette's `split-0-00`) is
//! refused `unknown_target` whole; `describe_book` gives a favourite's fewest chips and the
//! numbers it covers in felt order (XLR-18). The statistics drawer's figures are
//! `statistics.rs`'s (XLR-17).
use super::{
    book::{self, Applied, Book, BookCommand, BookModel, Phase},
    cadence,
    outcome::{self, Foreign},
    roster::{self, target_id},
    statistics,
};
use crate::{
    favourites::BookFacts,
    game::{
        Availability, Edit, GameCommand, GameModule, GameRegistry, OpenContext, TableListing,
        TargetQuote,
    },
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
};
use craps_terminal::{
    economy::{
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
    },
    xxxtreme_lightning_roulette::{
        economy,
        rules::{Bet, CHIPS, STAKE_QUANTUM, TABLE_LIMIT},
    },
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The table's display name (ADR 0008 working title; CR-G1 clears it).
pub const NAME: &str = "Stormglass Roulette";

/// The lobby's round line, its maximum read from the roster's strike range.
#[must_use]
pub fn round_line() -> String {
    let [_, max] = roster::strike_range();
    format!(
        "single-zero roulette; numbers are struck for up to {}× before every spin",
        thousands(max)
    )
}

fn thousands(value: u16) -> String {
    let text = value.to_string();
    let mut out = String::new();
    for (index, digit) in text.chars().enumerate() {
        if index > 0 && (text.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Registers Stormglass Roulette in its slot.
pub fn register(registry: &mut GameRegistry) {
    let mut listing = TableListing::open(GameId::XxxtremeLightningRoulette, NAME, &round_line());
    // The module reads no Run round's outcome until XLR-21 (`run_outcome` refuses), so the
    // listing offers no Runs: the server then makes no offer and refuses a Run before any
    // ledger reservation or draw (Codex 0768b8ce B1; SR-11 stays open for the shared gate).
    listing.runs = Availability {
        available: false,
        reason: Some("Runs unavailable: Stormglass Runs arrive with XLR-21".into()),
    };
    registry.register(listing, || Box::new(Stormglass::new()));
}

/// The racetrack this table has not got: refused before the book model is asked.
fn not_at_this_table() -> Refusal {
    Refusal::new(
        "not_at_this_table",
        "This table has no racetrack: place each number on the felt",
        None,
    )
}

/// One Stormglass Roulette table: XLR-02's book model behind the shared grammar.
pub struct Stormglass {
    model: BookModel,
    /// The committed spin's strike plan, recorded by `outcome()` for the Result stamp the
    /// core asks for next (ADR 0002; SR-1 pending), and forgotten at the next commit.
    plan: Option<cadence::Plan>,
    rules: Box<dyn ValidateBook>,
}

impl Default for Stormglass {
    fn default() -> Self {
        Self::new()
    }
}

impl Stormglass {
    #[must_use]
    pub fn new() -> Self {
        Self {
            model: BookModel::new(0),
            plan: None,
            rules: Box::new(economy::rules()),
        }
    }

    /// The book model's refusal in the shared vocabulary: its rule, this table's words and
    /// the live amount it ran into (the balance for the balance rules).
    fn refusal(&self, refusal: book::Refusal) -> Refusal {
        let live_limit = match refusal {
            book::Refusal::InsufficientBalance | book::Refusal::ChipUnaffordable { .. } => {
                Some(self.model.balance())
            }
            other => other.live_limit(),
        };
        let reason = match refusal {
            book::Refusal::BetsClosed => BETS_CLOSED.to_owned(),
            other => other.to_string(),
        };
        Refusal::new(refusal.rule(), reason, live_limit)
    }

    fn apply(&mut self, command: BookCommand) -> Result<Applied, Refusal> {
        self.model
            .apply(command)
            .map_err(|refusal| self.refusal(refusal))
    }

    fn target(&self, id: &str) -> Result<Bet, Refusal> {
        roster::bet(id).ok_or_else(|| self.refusal(book::Refusal::UnknownTarget))
    }

    /// A favourite's book by roster ID, refused `unknown_target` whole when any ID is not on
    /// this wheel.
    fn book_of(&self, book: &PublicBook) -> Result<Book, Refusal> {
        book.iter()
            .map(|(id, stake)| Ok((self.target(id)?, *stake)))
            .collect()
    }

    fn public(book: &Book) -> PublicBook {
        book.iter()
            .map(|(bet, stake)| (target_id(*bet), *stake))
            .collect()
    }

    /// 2×: every target doubled, each held at its maximum (the terminal table's double); the
    /// reply's detail names each target that held, with its rule and limit.
    fn double(&mut self) -> Result<Edit, Refusal> {
        let applied = self.apply(BookCommand::Double)?;
        let capped: Vec<Value> = applied
            .capped
            .into_iter()
            .map(|bet| {
                let refusal = self.refusal(book::Refusal::TargetLimit { limit: bet.limit() });
                json!({
                    "target": target_id(bet),
                    "rule": refusal.rule,
                    "reason": refusal.reason,
                    "live_limit": refusal.live_limit,
                })
            })
            .collect();
        Ok(Edit {
            events: vec![self.book_changed("double")],
            detail: json!({ "capped": capped }),
        })
    }

    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: Self::public(self.model.book()),
            // No ledger book outlives a round here: nothing is held (S12).
            locked: std::collections::BTreeSet::new(),
            total_bet: self.model.active(),
            balance: self.model.balance(),
            // A book edit is shown as it happens; only a round's result is paced.
            reveal_at: None,
        }
    }
}

/// A bet while the committed book is in play (story 28).
const BETS_CLOSED: &str = "Bets are closed until this spin ends";

impl GameModule for Stormglass {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.model = BookModel::new(context.spendable);
        TableInfo {
            game: roster::GAME.into(),
            name: NAME.into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: STAKE_QUANTUM,
                table_limit: TABLE_LIMIT,
            },
            roster: RosterSummary {
                artifact: roster::FILE.into(),
                schema: roster::SCHEMA,
                targets: roster::artifact().targets.len(),
            },
            cadence: cadence::table(),
            // A roulette table offers no decisions (S4).
            actions: Vec::new(),
            // The server fills Run offers in (CM-50) from the economy's listing alone; this
            // module still refuses every Run (`run_outcome`'s default) until XLR-21, so that
            // offer is not yet committable (XLR-03 fix round 1, seam request SR-11).
            runs: None,
        }
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        if self.model.phase() == Phase::Committed {
            return Err(self.refusal(book::Refusal::BetsClosed));
        }
        let (edit, name) = match command {
            GameCommand::SelectChip { value } => {
                self.apply(BookCommand::SelectChip { value: *value })?;
                return Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]));
            }
            GameCommand::Double => return self.double(),
            GameCommand::PlaceNeighbours { .. } => return Err(not_at_this_table()),
            GameCommand::PlaceFavourite { book } => {
                let book = self.book_of(book)?;
                self.model
                    .place_book(&book)
                    .map_err(|refusal| self.refusal(refusal))?;
                return Ok(Edit::events(vec![self.book_changed("place_favourite")]));
            }
            GameCommand::Place { target, chips } => (
                BookCommand::Place {
                    target: self.target(target)?,
                    chips: *chips,
                },
                "place",
            ),
            GameCommand::Remove { target } => (
                BookCommand::Remove {
                    target: self.target(target)?,
                },
                "remove",
            ),
            GameCommand::Undo => (BookCommand::Undo, "undo"),
            GameCommand::Clear => (BookCommand::Clear, "clear"),
            GameCommand::Rebet => (BookCommand::Rebet, "rebet"),
        };
        self.apply(edit)?;
        Ok(Edit::events(vec![self.book_changed(name)]))
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let bet = self.target(target)?;
        let stake = self.model.book().get(&bet).copied().unwrap_or(0);
        let chip = self.model.chip();
        let rooms = [
            (bet.limit() - stake, "target_limit"),
            (self.model.balance(), "insufficient_balance"),
            (TABLE_LIMIT - self.model.active(), "table_limit"),
        ];
        let (room, room_rule) = rooms
            .into_iter()
            .min_by_key(|(room, _)| *room)
            .unwrap_or((0, "target_limit"));
        let added = self
            .model
            .preview(BookCommand::Place {
                target: bet,
                chips: 1,
            })
            .map(|book| economy::request(&book))
            .map_err(|refusal| self.refusal(refusal));
        Ok(TargetQuote {
            id: target_id(bet),
            name: bet.label(),
            payout: bet.profit_ratio(),
            // Every payout here is a whole `n:1`, which `payout` says exactly; a straight's
            // struck value is the outcome's.
            payout_line: None,
            stake,
            chip,
            limit: bet.limit(),
            room: room.max(0),
            room_rule,
            // The chip alone, as `place` would stake it: never above the target's maximum.
            alone: economy::request([(&bet, &chip.min(bet.limit()))]),
            added,
        })
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.model.book().is_empty() {
            return Err(self.refusal(book::Refusal::EmptyBook));
        }
        Ok(economy::request(self.model.book()))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        let book = self
            .model
            .commit()
            .map_err(|refusal| self.refusal(refusal))?;
        self.plan = None;
        Ok(Self::public(&book))
    }

    fn release(&mut self) {
        self.model.release();
    }

    fn outcome(&mut self, native: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let round = outcome::round(native).map_err(|foreign| match foreign {
            Foreign::Game => Refusal::new(
                "foreign_outcome",
                "The ledger returned another game's outcome",
                None,
            ),
            Foreign::Invalid(reason) => Refusal::new("foreign_outcome", reason, None),
        })?;
        let returns: PublicBook = self
            .model
            .book()
            .iter()
            .map(|(bet, stake)| {
                (
                    target_id(*bet),
                    stake * i64::from(round.return_multiple(*bet)),
                )
            })
            .collect();
        let folded = outcome::fold(round);
        let plan = cadence::Plan::of(&folded);
        let public = serde_json::to_value(folded)
            .map_err(|error| Refusal::new("foreign_outcome", error.to_string(), None))?;
        self.model
            .settle(round)
            .map_err(|refusal| self.refusal(refusal))?;
        self.plan = Some(plan);
        Ok((public, returns))
    }

    fn credited(&mut self, available: i64) {
        self.model.observe_spendable(available);
    }

    fn reveal_after_ms(&self, round: &str, rate: Rate) -> u64 {
        cadence::reveal_after_ms(round, rate, self.plan)
    }

    fn has_rate(&self, rate: Rate) -> bool {
        cadence::has_rate(rate)
    }

    fn previous_book(&self) -> PublicBook {
        Self::public(self.model.previous())
    }

    /// The fewest chips (the largest that fits first, which the 0.10 chip always finishes)
    /// and the covered numbers in felt order: 0, then 1 to 36.
    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        let book = self.book_of(book)?;
        let chips = book
            .values()
            .map(|stake| {
                CHIPS
                    .iter()
                    .rev()
                    .fold((0_u32, *stake), |(chips, left), chip| {
                        let used = u32::try_from(left / chip).unwrap_or(u32::MAX);
                        (chips.saturating_add(used), left % chip)
                    })
                    .0
            })
            .fold(0_u32, u32::saturating_add);
        let covered: BTreeSet<u8> = book.keys().flat_map(|bet| bet.numbers()).collect();
        let numbers = covered.into_iter().map(|n| n.to_string()).collect();
        Ok(BookFacts { chips, numbers })
    }

    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        let foreign = |reason: String| Refusal::new("foreign_outcome", reason, None);
        let figures = statistics::statistics(history).map_err(foreign)?;
        serde_json::to_value(figures).map_err(|error| foreign(error.to_string()))
    }
}
