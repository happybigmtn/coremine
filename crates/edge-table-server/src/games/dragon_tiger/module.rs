//! Meridian Dragon Tiger's wiring: the only file that joins the slot's parts to the server
//! (grill Q200). Each `GameModule` method is one line into its part: the book and its
//! refusals ([`super::book`]), the hand and the shoe ([`super::round`]), the public outcome
//! ([`super::outcome`]), the statistics ([`super::statistics`]) and the roster
//! ([`super::roster`]). The table is table-drawn (seam ADR 0002): it plays its hand through
//! the seat's wallet on the economy's recoverable Dragon path.
use super::{
    book::{self, BookModel, BookRefusal},
    disclose, roster,
    round::{self, Hold, Resumed},
    statistics,
};
use crate::{
    backend::BackendRefusal,
    favourites::BookFacts,
    game::{
        Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext, TableListing, TargetQuote,
        NOT_ON_THIS_NETWORK,
    },
    protocol::{EventBody, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{Step, TableSeat},
};
use craps_terminal::{
    dragon_tiger::{
        economy,
        rules::{Bet, Table, CHIPS, STAKE_QUANTUM},
    },
    economy::{
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
    },
};
use serde_json::{json, Value};

/// The working title (ADR 0008).
pub const NAME: &str = "Meridian Dragon Tiger";

/// The round in one line.
pub const ROUND: &str = "two cards from one shoe, one to each side; the higher card wins";

/// The roster artifact the browser reads.
pub const ARTIFACT: &str = "dragon-tiger-roster.json";

/// Atomic units per chip unit this table's amounts are written in (`ensure_native_unit`).
const NATIVE_UNIT: u64 = 100;

/// Lists Meridian Dragon Tiger, open where the backend offers a table seat, with its roster's
/// targets as an agent's examples.
pub fn register(registry: &mut GameRegistry) {
    let targets = Bet::ALL.map(roster::target_id);
    let listing = TableListing::open(GameId::DragonTiger, NAME, ROUND)
        .with_targets(&targets)
        .table_drawn();
    registry.register(listing, || Box::new(MeridianDragonTiger::new()));
}

/// The table's own settlement rules for the ledger's `validate_book` hook.
struct Rules;

impl ValidateBook for Rules {
    fn validate_book(
        &self,
        request: &QuoteRequest,
    ) -> Result<(), craps_terminal::economy::quote::validate::InvalidBook> {
        economy::rules().validate_book(request)
    }
}

/// One session's table.
pub struct MeridianDragonTiger {
    model: BookModel,
    seat: Option<TableSeat>,
    hold: Hold,
    /// The financial tail of a hand open settled (`resume_dragon`), kept for the opening.
    resumed: Option<Resumed>,
    /// The compose disclosures last published ([`disclose`]): an edit republishes them only
    /// when they changed.
    published: Option<Value>,
    /// The commit recovered a shoe its quote was not of: the hand is refused `quote_changed`
    /// with the recovered shoe, which only the round can publish (DT-21).
    requote: bool,
    /// The spendable amount the served snapshot showed when the book was committed: a hand
    /// refused after money moved (another table's owed book paid, a competing hand) publishes
    /// the balance it leaves (DT-21).
    shown: Option<i64>,
}

impl Default for MeridianDragonTiger {
    fn default() -> Self {
        Self::new()
    }
}

impl MeridianDragonTiger {
    #[must_use]
    pub fn new() -> Self {
        Self {
            model: BookModel::new(Table::new(0), 0),
            seat: None,
            hold: Hold::Required(NOT_ON_THIS_NETWORK.into()),
            resumed: None,
            published: None,
            requote: false,
            shown: None,
        }
    }

    /// The recovered hand's financial tail, when open settled one: its book, stakes, gross,
    /// settlement rows and the balance after it.
    #[must_use]
    pub fn resumed(&self) -> Option<&Resumed> {
        self.resumed.as_ref()
    }

    /// Everything the table publishes at open: a recovered hand's `settled` (naming its book)
    /// and `credited` (never its reveal again, C9), then the shoe. The shared opening carries
    /// only `Shoe` and `GameState` today (DT-02 seam request R1), so [`GameModule::opening`]
    /// serves the shoe alone until the core takes the tail.
    #[must_use]
    pub fn opening_steps(&self) -> Vec<Step> {
        let mut steps = self
            .resumed
            .as_ref()
            .map(Resumed::steps)
            .unwrap_or_default();
        steps.extend(self.shoe_opening());
        steps
    }

    /// Whether a dealt hand is owed: the core holds its round committed until
    /// [`GameModule::catch_up`] settles it, so bets stay closed.
    fn owes(&self) -> bool {
        matches!(self.hold, Hold::Owed(_))
    }

    fn shoe_opening(&self) -> Vec<Step> {
        // A failed or opaque recovery has no verified public shoe to advertise.
        if matches!(self.hold, Hold::Required(_) | Hold::Recover) {
            return Vec::new();
        }
        round::view(self.model.table())
            .map(|view| Step::Shoe {
                view,
                offset_ms: None,
            })
            .into_iter()
            .collect()
    }

    /// Recovers the shoe of a committed book after an `economy_error`. Recovering never pays:
    /// an accepted hand is refused until reopening.
    fn recover(&mut self) -> Result<(), Refusal> {
        let quoted_shoe = self.model.table().next_coup_shoe();
        let seat = self
            .seat
            .as_mut()
            .ok_or_else(|| Refusal::new("table_unavailable", NOT_ON_THIS_NETWORK, None))?;
        round::clear(seat, &mut self.model, &mut self.hold)?;
        // Core checked any supplied ID before this hook. A restored composition must be
        // quoted again instead of accepting on different terms: the round refuses it with the
        // recovered shoe, which a refused commit could not publish.
        self.requote = quoted_shoe != self.model.table().next_coup_shoe();
        Ok(())
    }

    /// The compose disclosures now, when the table has a seat to quote through.
    fn disclosures(&self) -> Option<Value> {
        self.seat
            .as_ref()
            .map(|seat| disclose::compose(seat.wallet(), &self.model))
    }

    /// The compose disclosures, when they changed since they were last published.
    fn republish(&mut self) -> Option<Value> {
        let state = self.disclosures()?;
        if self.published.as_ref() == Some(&state) {
            return None;
        }
        self.published = Some(state.clone());
        Some(state)
    }

    /// A refused hand's steps (`steps` ends with the refusal): a moved spendable amount is
    /// published as a carry of the unaccepted book (a bare `credited` would clear it), and
    /// with it or a recovered shoe the disclosures they change, all before the refusal.
    fn refused(&mut self, mut steps: Vec<Step>, moved: bool) -> Vec<Step> {
        let refusal = steps.pop();
        // The refusal reopens bets: the disclosures published with it are of an open book.
        self.model.release();
        if moved {
            steps.push(Step::Carried {
                book: self.model.book(),
                locked: std::collections::BTreeSet::new(),
                total_bet: self.model.total_bet(),
                balance: self.model.balance(),
                offset_ms: None,
            });
        }
        if !steps.is_empty() {
            if let Some(state) = self.republish() {
                steps.push(Step::GameState {
                    state,
                    offset_ms: None,
                });
            }
        }
        steps.extend(refusal);
        steps
    }

    /// The compose disclosures published now, changed or not, as the step that serves them
    /// `offset_ms` after the Commit (`None`: at once).
    fn publish(&mut self, offset_ms: Option<u64>) -> Option<Step> {
        let state = self.disclosures()?;
        self.published = Some(state.clone());
        Some(Step::GameState { state, offset_ms })
    }
}

/// The placeholder cadence (DT-07 measures it): the hand's events in order, each step's
/// offset from the Commit in milliseconds.
fn cadence() -> Value {
    json!({
        "source": "placeholder: order only; DT-07 replaces it with the measured cadence",
        "order": ["accepted", "dealt dragon", "turned dragon", "dealt tiger", "turned tiger",
                  "outcome_determined", "settled",
                  "credited", "shoe"],
        "offsets_ms": {
            "dealt_dragon": round::offsets::DRAGON_LAND,
            "turned_dragon": round::offsets::DRAGON,
            "dealt_tiger": round::offsets::TIGER_LAND,
            "turned_tiger": round::offsets::TIGER,
            "outcome_determined": round::offsets::RESULT,
            "shoe": round::offsets::CREDIT,
            "new_shoe": round::offsets::NEW_SHOE,
        },
    })
}

impl GameModule for MeridianDragonTiger {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        let mut spendable = context.spendable;
        self.seat = context.seat;
        self.resumed = None;
        if context.unit.atomic_per_unit != NATIVE_UNIT {
            // Validate the carrier unit before recovery can move any money or chance.
            self.model = BookModel::new(Table::new(0), spendable);
            self.hold = Hold::Required(format!(
                "This table counts 100 atomic units per chip; the ledger counts {}",
                context.unit.atomic_per_unit
            ));
        } else if let Some(seat) = self.seat.as_mut() {
            let opened = round::open(seat);
            if let Some(resumed) = &opened.resumed {
                spendable = resumed.available;
            }
            self.resumed = opened.resumed;
            self.hold = opened.hold;
            self.model = BookModel::new(opened.table, spendable);
        }
        // The served snapshot starts on the rail's first chip; the model agrees with it
        // (seam gap: `TableInfo` names no default chip).
        let _ = self
            .model
            .command(&GameCommand::SelectChip { value: CHIPS[0] });
        TableInfo {
            game: GameId::DragonTiger.ledger_name().into(),
            name: NAME.into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: STAKE_QUANTUM,
                table_limit: Bet::ALL.into_iter().map(Bet::max).sum(),
            },
            roster: RosterSummary {
                artifact: ARTIFACT.into(),
                schema: roster::SCHEMA,
                targets: Bet::ALL.len(),
            },
            cadence: cadence(),
            // No decisions, and no Runs: rounds share a shoe (`SharedShoe`).
            actions: Vec::new(),
            runs: None,
        }
    }

    fn opening(&mut self) -> Vec<Step> {
        let mut steps = self.shoe_opening();
        // A joining viewer is served the disclosures whole, changed or not.
        if !steps.is_empty() {
            steps.extend(self.publish(None));
        }
        steps
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        let seat = self
            .seat
            .as_mut()
            .ok_or_else(|| Refusal::new("table_unavailable", NOT_ON_THIS_NETWORK, None))?;
        let played = if std::mem::take(&mut self.requote) {
            round::requoted(self.model.table())
        } else {
            round::play(seat, &mut self.model, &mut self.hold)
        };
        // The hand charged its stakes and paid what it paid (or nothing, while it is owed):
        // the closing disclosures are of the balance it leaves, not the one before it.
        self.model.observe_spendable(seat.available());
        let moved = self
            .shown
            .take()
            .is_some_and(|shown| shown != self.model.spendable());
        let mut steps = match played {
            Ok(steps) => steps,
            // Money moved before the refusal: the round carries it, so the refusal is a step.
            Err(refusal) if moved => vec![Step::Refused(BackendRefusal {
                reason: refusal.reason,
                rule: refusal.rule,
                live_limit: refusal.live_limit,
            })],
            Err(refusal) => return Err(refusal),
        };
        if matches!(steps.last(), Some(Step::Refused(_))) {
            return Ok(self.refused(steps, moved));
        }
        // A dealt hand moved the shoe: the next hand's disclosures show with its closing shoe.
        let closing = steps.iter().rev().find_map(|step| match step {
            Step::Shoe { offset_ms, .. } => Some(*offset_ms),
            _ => None,
        });
        // Every dealt hand ends with them, changed or not, so a hand's steps are always the same.
        if let Some(offset_ms) = closing {
            steps.extend(self.publish(offset_ms));
        }
        Ok(steps)
    }

    fn catch_up(&mut self) -> Option<Result<Vec<Step>, Refusal>> {
        let caught = round::catch_up(self.seat.as_ref()?, &mut self.model, &mut self.hold)?;
        // The settled hand paid and reopened betting: its tail ends with the disclosures of the
        // shoe and balance it leaves, changed or not, as a dealt hand's steps do.
        Some(caught.map(|mut steps| {
            steps.extend(self.publish(None));
            steps
        }))
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        // The owed hand's round is still committed: its `credited` clears the felt, so a book
        // composed before it settles would vanish from the served snapshot.
        if self.owes() {
            return Err(BookRefusal::BetsClosed.into());
        }
        if let Some(seat) = self.seat.as_ref() {
            self.model.observe_spendable(seat.available());
        }
        let mut edit = self.model.command(command)?;
        if let Some(state) = self.republish() {
            edit.events.push(EventBody::GameState {
                state,
                reveal_at: None,
            });
        }
        Ok(edit)
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let facts = self.model.target_facts(target)?;
        let bet = book::target_bet(target)?;
        let shoe = self.model.table().next_coup_shoe();
        let target_room = (facts.limit - facts.stake).max(0);
        let balance = self.model.balance().max(0);
        let (room, room_rule) = if balance < target_room {
            (balance, "balance")
        } else {
            (target_room, "target_limit")
        };
        Ok(TargetQuote {
            id: facts.id,
            name: facts.name,
            payout: facts.payout,
            payout_line: Some(facts.payout_line),
            stake: facts.stake,
            chip: facts.chip,
            limit: facts.limit,
            room,
            room_rule,
            alone: economy::request([(&bet, &facts.chip)], shoe),
            added: if self.owes() {
                Err(BookRefusal::BetsClosed.into())
            } else {
                self.model
                    .added(bet)
                    .map(|book| economy::request(&book, shoe))
                    .map_err(Refusal::from)
            },
        })
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.model.stakes().is_empty() {
            return Err(BookRefusal::EmptyBook.into());
        }
        Ok(round::request(&self.model))
    }

    fn rules(&self) -> &dyn ValidateBook {
        &Rules
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        // A requote belongs to this commit's recovery alone: an earlier refused commit never
        // leaves one behind for a correctly quoted hand.
        self.requote = false;
        self.shown = Some(self.model.spendable());
        if let Hold::Owed(payable) = &self.hold {
            return Err(round::owed(payable));
        }
        // The book commits before the shoe is recovered: a commit the book refuses (an empty
        // book) never recovers a shoe that only the round could publish.
        let book = self.model.commit()?;
        if matches!(self.hold, Hold::Recover) {
            if let Err(refusal) = self.recover() {
                self.model.release();
                return Err(refusal);
            }
        }
        Ok(book)
    }

    fn release(&mut self) {
        self.model.release();
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let _ = outcome;
        Err(crate::game::not_at_this_table())
    }

    fn credited(&mut self, available: i64) {
        self.model.observe_spendable(available);
    }

    /// A deposit, withdrawal or claim moved the spendable balance: the bet menu's refusals and
    /// admission's warning are republished when the move changed them.
    fn after_movement(&mut self) -> Vec<EventBody> {
        self.republish()
            .map(|state| EventBody::GameState {
                state,
                reveal_at: None,
            })
            .into_iter()
            .collect()
    }

    fn previous_book(&self) -> PublicBook {
        self.model.previous_book()
    }

    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        book::describe_book(book)
    }

    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        statistics::served(history, &self.model.table().next_coup_shoe())
    }
}
