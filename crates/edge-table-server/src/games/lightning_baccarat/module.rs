//! Wires the shared command grammar to the boosted book (grill Q35): each
//! [`GameCommand`] becomes one [`BookCommand`] or favourite, each accepted edit one
//! `book_changed` event, each refusal its code with EDGE's text. The walking skeleton
//! (LB-02) implements the `GameModule` seam over this type: a table-drawn module that opens
//! its crate `Table` from table chance, quotes on the crate's unseen shoe and deals each coup
//! through the seat's `play` with the terminal's own draw closure.
use super::{
    book::{Book, BookCommand, BookModel},
    cadence,
    coup::{self, Place},
    notes,
    refusals::{Refusal as Code, STAKE_QUANTUM},
    roster::{self, target_id},
    shoe, statistics, Game, GAME,
};
use crate::{
    cards::ShoeView,
    favourites::BookFacts,
    game::{not_at_this_table, Draws, Edit, GameCommand, GameModule, OpenContext, TargetQuote},
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{refusal_text, Played, Step, TableSeat},
};
use craps_terminal::baccarat::rules::Card;
use craps_terminal::boosted_baccarat::economy;
use craps_terminal::boosted_baccarat::rules::{pay, Bet, Rules, Table};
use craps_terminal::economy::{
    quote::{
        types::QuoteRequest,
        validate::{InvalidBook, ValidateBook},
        QuoteError,
    },
    run_draw::NativeRound,
    units::Cents,
};
use serde_json::Value;

/// The economy's settlement rules of a boosted table (the crate economy's `rules`), owned so the module can lend them to the ledger's quote hook.
pub struct BookRules(&'static Rules);

impl ValidateBook for BookRules {
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook> {
        economy::rules(self.0).validate_book(request)
    }
}

/// One target as the hover shows it before the ledger is asked (grill Q41); the cost of
/// the target is the server's quote path's (LB-02).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetFacts {
    pub id: String,
    pub name: String,
    /// The payout line, with the charge ("5:1 × charge").
    pub payout: String,
    /// The target's stake in the current book.
    pub stake: i64,
    /// The selected chip.
    pub chip: i64,
    /// The target's own maximum stake.
    pub limit: i64,
    /// The most it may hold now: late in the shoe a Pair's fifth of the main book.
    pub live_max: i64,
}

/// One boosted table for one session.
pub struct LightningBaccarat {
    game: &'static Game,
    model: BookModel,
    rules: BookRules,
    seat: Option<TableSeat>,
    /// The current shoe's number and the coups dealt from it.
    place: Place,
    /// The current shoe's burn indicator, read when it was shuffled.
    burn: Option<Card>,
    /// The newest shoe's winners, which every `game_state` carries as its roads (LB-11).
    roads: statistics::ShoeRoads,
}

impl LightningBaccarat {
    /// This game's table on the crate's shoe of `seed`, with nothing spendable until
    /// [`Self::open`].
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self::over(&GAME, Table::new(seed, GAME.rules))
    }

    /// `game` over an existing crate table, which must be of `game`'s rules.
    #[must_use]
    pub fn over(game: &'static Game, table: Table) -> Self {
        let burn = shoe::indicator(&table);
        Self {
            game,
            model: BookModel::from_table(table, 0),
            rules: BookRules(game.rules),
            seat: None,
            place: Place { shoe: 1, coup: 0 },
            burn,
            roads: statistics::ShoeRoads::default(),
        }
    }

    /// Opens the table for an identity with `spendable` atomic units.
    pub fn open(&mut self, spendable: i64) {
        self.model.observe_spendable(spendable);
    }

    /// The shoe's number at this table, from 1, and the coups dealt from it.
    #[must_use]
    pub fn place(&self) -> Place {
        self.place
    }

    /// The quote request of the current book: the crate's book on the crate's unseen shoe
    /// (the crate economy's `request`), the composition the shoe view's `unseen` shows.
    ///
    /// # Errors
    /// `empty_book`, or a shoe the economy cannot read.
    pub fn request(&self) -> Result<QuoteRequest, Refusal> {
        if self.model.book().is_empty() {
            return Err(self.refusal(Code::EmptyBook));
        }
        economy::request(self.model.table(), self.model.book()).map_err(|e| quote_refusal(&e))
    }

    /// The crate's reshuffle before a quote: a new shoe when fewer than six cards remain,
    /// numbered one higher.
    fn reshuffle_if_short(&mut self) {
        if self.model.reshuffle_if_short() {
            self.burn = shoe::indicator(self.model.table());
            self.place = Place {
                shoe: self.place.shoe + 1,
                coup: 0,
            };
        }
    }

    fn seat(&self) -> Result<&TableSeat, Refusal> {
        self.seat.as_ref().ok_or_else(|| {
            Refusal::new("table_unavailable", crate::game::NOT_ON_THIS_NETWORK, None)
        })
    }

    /// The shoe's public view now.
    #[must_use]
    pub fn shoe_view(&self) -> ShoeView {
        shoe::view(self.model.table(), self.place.shoe, self.burn)
    }

    /// Deals the committed book's coup through the seat, exactly as the terminal does
    /// (its app's `draw_round`): the reshuffle, the request, then the seat's `play` whose
    /// draw is the crate's `next_round` and whose gross is the crate's `pay`; then the
    /// crate's `settle`, and the shoe made ready for the next quote, so a new shoe begins
    /// (and is shown) before the quote that conditions on it.
    ///
    /// # Errors
    /// `payable_owed`, an economy failure, or no seat.
    pub fn deal(&mut self, rate: Rate) -> Result<Vec<Step>, Refusal> {
        self.seat()?;
        self.reshuffle_if_short();
        self.roads.follow(self.place.shoe.into());
        let request = self.request()?;
        let rules = self.game.rules;
        let book = self.model.book().clone();
        let late_shoe = self.model.late_shoe();
        let notes = notes::served(self.game);
        let Self {
            model,
            seat,
            rules: book_rules,
            ..
        } = self;
        let seat = seat.as_ref().ok_or_else(|| {
            Refusal::new("table_unavailable", crate::game::NOT_ON_THIS_NETWORK, None)
        })?;
        let played = seat.play(request, book_rules, || {
            let round = model.next_round();
            let gross = pay(&book, &round, rules).iter().map(|s| s.gross).sum();
            (round, Cents(gross))
        })?;
        match played {
            Played::Refused(reason) => Ok(vec![Step::refused(reason, refusal_text(reason))]),
            Played::Drawn(drawn) => {
                let round = drawn.outcome.clone();
                self.place.coup += 1;
                let cadence = cadence::at(rate).unwrap_or(&cadence::NORMAL);
                let (reveal, timeline) =
                    coup::reveal(&book, &round, rules, self.place, late_shoe, cadence, &notes);
                // The charged cards show the roads before this coup; its collection, after.
                let reveal = self.roads.onto(reveal);
                self.roads
                    .record(self.place.shoe.into(), statistics::side(round.hand.winner));
                // The crate settles a book the economy accepted on a round it dealt (Q45);
                // the ledger has settled it whatever the crate says.
                let _settled = self.model.settle(round);
                self.reshuffle_if_short();
                self.roads.follow(self.place.shoe.into());
                let collection = timeline.collection;
                let mut steps = drawn.steps(reveal);
                steps.push(Step::Shoe {
                    view: self.shoe_view(),
                    offset_ms: Some(collection),
                });
                steps.extend(self.roads.onto(vec![coup::collected(
                    self.model.late_shoe(),
                    collection,
                    &notes,
                )]));
                Ok(steps)
            }
        }
    }

    /// The ledger credited the identity, or it deposited: `available` is its new
    /// spendable balance.
    pub fn credited(&mut self, available: i64) {
        self.model.observe_spendable(available);
    }

    /// The book model, read only.
    #[must_use]
    pub fn model(&self) -> &BookModel {
        &self.model
    }

    /// Whether the late-shoe Pair rule is in force, for `game_state` (LB-02).
    #[must_use]
    pub fn late_shoe(&self) -> bool {
        self.model.late_shoe()
    }

    /// The book by roster target ID.
    #[must_use]
    pub fn public_book(&self) -> PublicBook {
        public(self.model.book())
    }

    /// The last settled book, which rebet restores.
    #[must_use]
    pub fn previous_book(&self) -> PublicBook {
        public(self.model.previous())
    }

    /// Public-outcome statistics for the shared drawer and MCP read, newest first.
    /// LB-02's `GameModule` implementation delegates to this projection.
    ///
    /// # Errors
    /// `foreign_outcome` if a history item is not this game's public coup.
    pub fn statistics(&self, history: &[serde_json::Value]) -> Result<serde_json::Value, Refusal> {
        // The roads are the live table's whole shoe, as its game state carries them, whatever
        // the window: empty after opening or a reshuffle (LB-11).
        let mut live = self.roads.clone();
        live.follow(self.place.shoe.into());
        statistics::statistics_at(history, Some(&live))
    }

    /// A refusal as the protocol carries it: the code, EDGE's text and the amount it ran
    /// into (the balance, for an unaffordable edit).
    #[must_use]
    pub fn refusal(&self, code: Code) -> Refusal {
        let live_limit = match code {
            Code::InsufficientBalance => Some(self.model.balance()),
            other => other.live_limit(),
        };
        Refusal::new(code.code(), code.to_string(), live_limit)
    }

    fn target(&self, id: &str) -> Result<Bet, Refusal> {
        roster::bet(id).ok_or_else(|| self.refusal(Code::UnknownTarget))
    }

    fn book_of(&self, book: &PublicBook) -> Result<Book, Refusal> {
        book.iter()
            .map(|(id, stake)| Ok((self.target(id)?, *stake)))
            .collect()
    }

    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: self.public_book(),
            // No Runs at this table (rounds share a shoe), so no ledger book ever holds a target.
            locked: std::collections::BTreeSet::new(),
            total_bet: self.model.total_bet(),
            balance: self.model.balance(),
            // A book change is shown at once: no carried bets open later at this table.
            reveal_at: None,
        }
    }

    /// Applies one edit of the shared grammar: its events, or the refusal that changed
    /// nothing.
    ///
    /// # Errors
    /// The refusal.
    pub fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        let (edit, name) = match command {
            GameCommand::SelectChip { value } => {
                self.apply(BookCommand::SelectChip { value: *value })?;
                return Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]));
            }
            GameCommand::PlaceNeighbours { .. } => {
                return Err(self.refusal(Code::NotAtThisTable));
            }
            GameCommand::PlaceFavourite { book } => {
                let book = self.book_of(book)?;
                self.model
                    .place_book(&book)
                    .map_err(|code| self.refusal(code))?;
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
            GameCommand::Double => (BookCommand::Double, "double"),
            GameCommand::Rebet => (BookCommand::Rebet, "rebet"),
        };
        self.apply(edit)?;
        Ok(Edit::events(vec![self.book_changed(name)]))
    }

    fn apply(&mut self, command: BookCommand) -> Result<(), Refusal> {
        self.model.apply(command).map_err(|code| self.refusal(code))
    }

    /// Closes the book to edits and returns it.
    ///
    /// # Errors
    /// `empty_book` or `bets_closed`.
    pub fn commit(&mut self) -> Result<PublicBook, Refusal> {
        let book = self.model.commit().map_err(|code| self.refusal(code))?;
        Ok(public(&book))
    }

    /// The ledger refused the committed book: it stays and bets reopen.
    pub fn release(&mut self) {
        self.model.release();
    }

    /// One target for the hover and `quote(target)`.
    ///
    /// # Errors
    /// `unknown_target`.
    pub fn target_quote(&self, target: &str) -> Result<TargetFacts, Refusal> {
        let bet = self.target(target)?;
        let words =
            roster::words(self.game, bet).ok_or_else(|| self.refusal(Code::UnknownTarget))?;
        Ok(TargetFacts {
            id: target_id(bet),
            name: words.name.into(),
            payout: words.payout.into(),
            stake: self.model.book().get(&bet).copied().unwrap_or(0),
            chip: self.model.chip(),
            limit: self.game.rules.max(bet),
            live_max: self.model.live_max(bet),
        })
    }

    /// What a favourite of `book` shows: the fewest of the table's chips that make it up;
    /// a card table's book covers no numbers.
    ///
    /// # Errors
    /// `unknown_target`.
    pub fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        let book = self.book_of(book)?;
        let chips = self.game.rules.chips;
        let count = book
            .values()
            .map(|stake| {
                chips
                    .iter()
                    .rev()
                    .fold((0_u32, *stake), |(count, left), chip| {
                        let used = left / chip;
                        (count + u32::try_from(used).unwrap_or(u32::MAX), left % chip)
                    })
                    .0
            })
            .sum();
        // The drawer names the targets the book holds, in the roster's order (LB-11).
        let numbers = self
            .game
            .targets
            .iter()
            .filter(|words| book.get(&words.bet).is_some_and(|stake| *stake > 0))
            .map(|words| words.name.to_owned())
            .collect();
        Ok(BookFacts {
            chips: count,
            numbers,
        })
    }
}

fn quote_refusal(error: &QuoteError) -> Refusal {
    Refusal::new("invalid_book", error.to_string(), None)
}

/// The profit ratio a win pays before the charge, `n` in `n:1` (Banker's 0.95 rounds to 1;
/// the printed `payout_line` says it exactly, with the charge).
fn profit_ratio(rules: &Rules, bet: Bet) -> u16 {
    let ratio = match bet {
        Bet::Player | Bet::Banker => 1,
        Bet::Tie => rules.tie_profit,
        Bet::PlayerPair | Bet::BankerPair => rules.pair_profit,
    };
    u16::try_from(ratio).unwrap_or(u16::MAX)
}

impl GameModule for LightningBaccarat {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.seat = context.seat;
        // One table-chance seed per opening: the crate's shoe and its reshuffles.
        if let Some(seat) = self.seat.as_mut() {
            let seed = seat.chance().next_seed();
            self.model = BookModel::from_table(Table::new(seed, self.game.rules), 0);
            self.burn = shoe::indicator(self.model.table());
            self.place = Place { shoe: 1, coup: 0 };
            self.roads = statistics::ShoeRoads::default();
        }
        LightningBaccarat::open(self, context.spendable);
        let rules = self.game.rules;
        TableInfo {
            game: self.game.id.ledger_name().into(),
            name: self.game.name.into(),
            backend: context.backend,
            unit: context.unit,
            chips: rules.chips.to_vec(),
            limits: TableLimits {
                stake_quantum: STAKE_QUANTUM,
                table_limit: Bet::ALL.into_iter().map(|bet| rules.max(bet)).sum(),
            },
            roster: RosterSummary {
                artifact: format!("artifacts/{}-roster.json", rules.game_id),
                schema: roster::SCHEMA,
                targets: Bet::ALL.len(),
            },
            cadence: super::cadence::served(),
            runs: None,
            // No decision inside a coup: the book is the whole of the player's say.
            actions: Vec::new(),
        }
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn opening(&mut self) -> Vec<Step> {
        self.roads.follow(self.place.shoe.into());
        self.roads.onto(vec![
            Step::Shoe {
                view: self.shoe_view(),
                offset_ms: None,
            },
            Step::GameState {
                state: coup::state(
                    &serde_json::Value::Array(Vec::new()),
                    self.late_shoe(),
                    &notes::served(self.game),
                ),
                offset_ms: None,
            },
        ])
    }

    /// Normal and EDGE's Turbo (LB-09); never Ultra: the table has no Runs (rounds share a
    /// shoe), and the core refuses it with that reason. A pure query (LB-CX10): the rate a
    /// coup plays at is the one the core hands `play_round`.
    fn has_rate(&self, rate: Rate) -> bool {
        cadence::at(rate).is_some()
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.deal(Rate::Normal)
    }

    /// The coup at the rate its `committed` event carries (S6 `play_at_rate`), the same
    /// cadence `play_round` stamps (LB-CX10).
    fn play_at_rate(&mut self, rate: Rate) -> Result<Vec<Step>, Refusal> {
        self.deal(rate)
    }

    /// The coup of public intent `intent`, stamped at the session's rate `rate`, which the
    /// core stamps on the Commit (CR-LB13).
    fn play_round(&mut self, _intent: u64, rate: Rate) -> Result<Vec<Step>, Refusal> {
        self.deal(rate)
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        LightningBaccarat::command(self, command)
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let facts = LightningBaccarat::target_quote(self, target)?;
        let bet = self.target(target)?;
        let table = self.model.table();
        // The cost row's stake: the selected chip, but never above the target's own maximum,
        // which the ledger's book rules would refuse before the quote could answer. Above it
        // the row prices the most the target can take alone (its `stake` says so), and
        // `added` carries the table's `target_limit` refusal of the chip (LB-CX4; an
        // explicitly unavailable cost needs the seam's TargetQuote to change, CR-LB10).
        let alone = economy::request(table, &Book::from([(bet, facts.chip.min(facts.limit))]))
            .map_err(|e| quote_refusal(&e))?;
        let added = table
            .preview_place(bet, facts.chip)
            .map_err(|_| {
                let edit = super::refusals::CrateEdit::Place {
                    bet,
                    amount: facts.chip,
                };
                self.refusal(super::refusals::name(table, &edit).unwrap_or(Code::Unnamed))
            })
            .and_then(|book| economy::request(table, &book).map_err(|e| quote_refusal(&e)));
        // What the balance still covers with its fee, in whole stake steps.
        let rate = self.game.rules.fee_divisor;
        let affordable = (self.model.balance() * rate / (rate + 1)) / STAKE_QUANTUM * STAKE_QUANTUM;
        let spot = (facts.live_max - facts.stake).max(0);
        let (room, room_rule) = if affordable < spot {
            (affordable.max(0), "insufficient_balance")
        } else if facts.live_max < facts.limit {
            (spot, "pair_late_shoe")
        } else {
            (spot, "target_limit")
        };
        Ok(TargetQuote {
            id: facts.id,
            name: facts.name,
            payout: profit_ratio(self.game.rules, bet),
            payout_line: Some(facts.payout.clone()),
            stake: facts.stake,
            chip: facts.chip,
            limit: facts.limit,
            room,
            room_rule,
            alone,
            added,
        })
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        self.request()
    }

    fn rules(&self) -> &dyn ValidateBook {
        &self.rules
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        LightningBaccarat::commit(self)
    }

    fn release(&mut self) {
        LightningBaccarat::release(self);
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let _ = outcome;
        Err(not_at_this_table())
    }

    fn credited(&mut self, available: i64) {
        LightningBaccarat::credited(self, available);
    }

    fn after_movement(&mut self) -> Vec<EventBody> {
        vec![self.book_changed("credited")]
    }

    fn reserved(&self) -> Option<i64> {
        Some(self.model.total_bet() + self.model.fees())
    }

    fn previous_book(&self) -> PublicBook {
        LightningBaccarat::previous_book(self)
    }

    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        LightningBaccarat::describe_book(self, book)
    }

    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        LightningBaccarat::statistics(self, history)
    }
}

fn public(book: &Book) -> PublicBook {
    book.iter()
        .map(|(bet, stake)| (target_id(*bet), *stake))
        .collect()
}
