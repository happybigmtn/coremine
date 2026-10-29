//! The Lantern Wheel's slot (ADR 0001; game `dream-catcher`): the game module behind the seam.
//! It wraps the rule crate's own `rules::Table` for every edit (ADR DC-0002), reads the
//! economy's drawn `NativeRound::Dream` through `Round::gross` for every return, publishes the
//! wheel and places every stop (ADR DC-0001), serves the measured Normal cadence and stamps
//! one Result time at the final stop (ADR DC-0003). It adds no rule, limit or payout.
pub mod cadence;
pub mod outcome;
pub mod roster;
pub mod statistics;

use crate::{
    favourites::BookFacts,
    game::{Edit, GameCommand, GameModule, GameRegistry, OpenContext, TableListing, TargetQuote},
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
};
use craps_terminal::{
    dream_catcher::{
        economy,
        rules::{Bet, Round, Table, CHIPS, STAKE_QUANTUM},
    },
    economy::{
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
    },
};
use roster::{target_id, ALL};
use serde_json::{json, Value};
use std::{cell::Cell, collections::BTreeMap};

/// The game's ID on every surface.
pub const GAME: &str = "dream-catcher";

/// The table's display name.
pub const NAME: &str = "Lantern Wheel";

/// Registers the Lantern Wheel.
pub fn register(registry: &mut GameRegistry) {
    registry.register(
        TableListing::open(
            GameId::DreamCatcher,
            NAME,
            "One wheel, six numbers; ×2 and ×7 spin again",
        ),
        || Box::new(LanternWheel::new()),
    );
}

/// The shared refusal of an empty commit, as at every table.
fn empty_book() -> Refusal {
    Refusal::new("empty_book", "Place a bet first", None)
}

/// One Lantern Wheel table.
pub struct LanternWheel {
    /// The rule crate's table. Its RNG is never used: the economy draws (ADR DC-0002).
    table: Table,
    rules: Box<dyn ValidateBook>,
    chip: i64,
    /// The last settled book, which `rebet` restores (the rule table keeps its own copy
    /// private; this is the same book, read before settlement).
    previous: BTreeMap<Bet, i64>,
    /// How many ×2/×7 stops the round just read had: the Result time's chain term. Set by
    /// every read, a single round's or a Run round's (through `&self`, so a cell), so a
    /// Run round is never timed by the round before it (DC-19).
    bonus_stops: Cell<usize>,
    /// Rounds read at this table, the key of each round's pane, direction and rest point. A
    /// Run round is read through `&self` (its book stays committed), so the count is a cell.
    rounds: Cell<u64>,
    /// Custody's spendable funds, which still count the uncommitted book: the ledger's amount
    /// at `open` and at every `credited` (a credit, deposit, withdrawal or claim).
    spendable: i64,
    /// The rule table's undo entries grouped by the module's edits, oldest first: one per
    /// accepted edit, and one per number a favourite placed, so that one `undo` takes a whole
    /// favourite back (grill Q49). It mirrors the rule table's own 128-deep stack.
    undo_steps: Vec<usize>,
    /// Entries the rule table still holds below the oldest logical step: what is left of a
    /// step its overflow dropped part of. Never undone.
    orphaned: usize,
}

/// How deep the rule table's undo stack goes (`rules::Table::remember`).
const UNDO_DEPTH: usize = 128;

impl Default for LanternWheel {
    fn default() -> Self {
        Self::new()
    }
}

impl LanternWheel {
    #[must_use]
    pub fn new() -> Self {
        Self {
            // Seed 0: the RNG behind the rule table's own demonstration draw is never used.
            table: Table::new(0),
            rules: Box::new(economy::rules()),
            chip: CHIPS[0],
            previous: BTreeMap::new(),
            bonus_stops: Cell::new(0),
            rounds: Cell::new(0),
            spendable: 0,
            undo_steps: Vec::new(),
            orphaned: 0,
        }
    }

    /// Custody's spendable funds less the book: the balance the rule table edits against
    /// (ADR DC-0002). Every edit of the rule table keeps `balance + active` fixed, so this
    /// changes nothing after an edit unless custody moved since: then the balance follows
    /// custody and an undo restores the earlier book, never the balance it was remembered with
    /// (Codex review of d090b5e5). It is not a rule: the rule table still decides every edit.
    fn reconcile(&mut self) {
        self.table.balance = self.spendable - self.table.active();
    }

    /// What `book`, a rule-table preview, adds to the book on the felt.
    fn addition(&self, book: &BTreeMap<Bet, i64>) -> BTreeMap<Bet, i64> {
        book.iter()
            .map(|(bet, stake)| {
                (
                    *bet,
                    stake - self.table.stakes.get(bet).copied().unwrap_or(0),
                )
            })
            .filter(|(_, added)| *added > 0)
            .collect()
    }

    /// A rule table holding the book on the felt, unlocked and with funds for every number's
    /// room, so its previews show what the rule table's clamps add regardless of the balance.
    /// It is never edited and never drawn from.
    fn pricing_table(&self) -> Table {
        let mut table = Table::new(0);
        table.stakes = self.table.stakes.clone();
        table.balance = roster::table_limit();
        table
    }

    /// A drawn round against `book`: its public form, keyed by the table's next round, and
    /// each target's gross return through `Round::gross`.
    fn read(&self, round: &Round, book: &BTreeMap<Bet, i64>) -> (Value, PublicBook) {
        let returns = book
            .iter()
            .map(|(bet, stake)| (target_id(*bet), round.gross(*bet, *stake)))
            .collect();
        self.rounds.set(self.rounds.get() + 1);
        self.bonus_stops.set(outcome::bonus_stops(round));
        let public = outcome::public(round, book, &format!("t{}", self.rounds.get()));
        (public, returns)
    }

    fn public_book(stakes: &BTreeMap<Bet, i64>) -> PublicBook {
        stakes
            .iter()
            .map(|(bet, stake)| (target_id(*bet), *stake))
            .collect()
    }

    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: Self::public_book(&self.table.stakes),
            // The Lantern Wheel locks no single target: the whole book closes at commit.
            locked: std::collections::BTreeSet::new(),
            total_bet: self.table.active(),
            balance: self.table.balance,
            // Lantern Wheel books open at once: no carried layout waits on a round's reveal.
            reveal_at: None,
        }
    }

    /// The rule crate's refusal text under the protocol's code (ADR DC-0002).
    ///
    /// One wording is the module's: a placement on a full number. The rule table clamps the
    /// chip to the number's room before its eligibility check, so a full number's zero
    /// amount reads as the stake step ("Local provisional minimum/step0.10"); the rule that
    /// binds is the number's maximum, so the refusal says so in the rule table's own words for
    /// it, "Target limit reached" (DC-03, spec story 20).
    fn refusal(&self, text: String, target: Option<Bet>) -> Refusal {
        Self::refusal_on(&self.table, text, target)
    }

    /// [`Self::refusal`] of an edit of `table`: the felt itself, or a favourite's running book.
    fn refusal_on(table: &Table, text: String, target: Option<Bet>) -> Refusal {
        let locked = table.locked;
        let at_limit =
            target.is_some_and(|bet| table.stakes.get(&bet).copied().unwrap_or(0) >= bet.limit());
        let (rule, live_limit) = match text.as_str() {
            _ if locked => ("bets_closed", None),
            _ if at_limit => {
                return Refusal::new(
                    "target_limit",
                    "Target limit reached",
                    target.map(Bet::limit),
                )
            }
            "Insufficient balance" | "Insufficient balance to double all wagers" => {
                ("insufficient_balance", Some(table.balance))
            }
            "Target limit reached" => ("target_limit", target.map(Bet::limit)),
            "Bet on all requires affordable available targets" => ("bundle_capacity", None),
            "No edit to undo" => ("nothing_to_undo", None),
            "Double requires unlocked wagers" => ("empty_book", None),
            "Rebet requires empty unlocked book" => ("book_not_empty", None),
            "No affordable previous book" => ("no_affordable_previous_book", None),
            _ if text.starts_with("Local provisional minimum") => {
                ("stake_step", Some(STAKE_QUANTUM))
            }
            _ => ("rule_refused", None),
        };
        Refusal::new(rule, text, live_limit)
    }

    fn target(id: &str) -> Result<Bet, Refusal> {
        roster::bet(id).ok_or_else(|| {
            Refusal::new(
                "unknown_target",
                format!("No target {id} at this table"),
                None,
            )
        })
    }

    fn amount(&self, chips: u32) -> i64 {
        self.chip.saturating_mul(i64::from(chips))
    }

    /// 2×: the rule table's double (each number raised to at most its maximum), naming every
    /// number held at its maximum; a book none of whose numbers can grow is refused at the
    /// first number's maximum (grill Q29).
    fn double(&mut self) -> Result<Edit, Refusal> {
        let held: Vec<Bet> = self
            .table
            .stakes
            .iter()
            .filter(|(bet, stake)| **stake * 2 > bet.limit())
            .map(|(bet, _)| *bet)
            .collect();
        let full = !self.table.locked
            && !self.table.stakes.is_empty()
            && self
                .table
                .stakes
                .iter()
                .all(|(bet, stake)| *stake >= bet.limit());
        if let (true, Some(first)) = (full, held.first()) {
            return Err(Refusal::new(
                "target_limit",
                "Target limit reached",
                Some(first.limit()),
            ));
        }
        self.table
            .double()
            .map_err(|text| self.refusal(text, None))?;
        self.remembered(1);
        self.reconcile();
        let capped: Vec<Value> = held
            .into_iter()
            .map(|bet| {
                json!({
                    "target": target_id(bet),
                    "rule": "target_limit",
                    "reason": "Target limit reached",
                    "live_limit": bet.limit(),
                })
            })
            .collect();
        Ok(Edit {
            events: vec![self.book_changed("double")],
            detail: json!({ "capped": capped }),
        })
    }
}

impl LanternWheel {
    /// Records an accepted edit that pushed `entries` onto the rule table's undo stack. Past
    /// [`UNDO_DEPTH`] the rule table drops its oldest entries one at a time; a logical step
    /// the drop reaches into goes whole (a favourite is all or nothing), and the entries of it
    /// the rule table still holds are counted as orphans: they sit below every logical step
    /// and are never undone.
    fn remembered(&mut self, entries: usize) {
        self.undo_steps.push(entries);
        while self.undo_steps.iter().sum::<usize>() + self.orphaned > UNDO_DEPTH {
            if self.orphaned > 0 {
                self.orphaned -= 1;
            } else {
                let evicted = self.undo_steps.remove(0);
                self.orphaned = evicted - 1;
            }
        }
    }

    /// Undo: the rule table's undo, once for an ordinary edit and once per number for a
    /// favourite, so the whole favourite comes back off the felt in one step. With no logical
    /// step left (only orphaned entries, or none) it refuses and changes nothing.
    fn undo(&mut self) -> Result<Edit, Refusal> {
        let Some(entries) = self.undo_steps.last().copied() else {
            return Err(self.refusal("No edit to undo".into(), None));
        };
        self.table.undo().map_err(|text| self.refusal(text, None))?;
        for _ in 1..entries {
            self.table.undo().map_err(|text| self.refusal(text, None))?;
        }
        self.undo_steps.pop();
        self.reconcile();
        Ok(Edit::events(vec![self.book_changed("undo")]))
    }

    /// A favourite's `book` on the felt, all or nothing and one undo step (grill Q49): every
    /// stake is first placed whole by the rule table on a copy of the felt holding the stakes
    /// before it, in the table's number order; the first it refuses, or clamps to less than
    /// the stake, refuses the whole favourite and nothing is written. Then the same placements
    /// are made on the felt.
    fn place_book(&mut self, book: &PublicBook) -> Result<Edit, Refusal> {
        let mut stakes = BTreeMap::new();
        for (id, stake) in book {
            stakes.insert(Self::target(id)?, *stake);
        }
        if stakes.is_empty() {
            return Err(empty_book());
        }
        let mut running = Table::new(0);
        running.stakes = self.table.stakes.clone();
        running.balance = self.table.balance;
        running.locked = self.table.locked;
        for (bet, stake) in &stakes {
            let before = running.stakes.get(bet).copied().unwrap_or(0);
            running
                .place(*bet, *stake)
                .map_err(|text| Self::refusal_on(&running, text, Some(*bet)))?;
            if running.stakes.get(bet).copied().unwrap_or(0) - before < *stake {
                // The rule table clamped the stake to the number's room: it does not fit.
                return Err(Refusal::new(
                    "target_limit",
                    "Target limit reached",
                    Some(bet.limit()),
                ));
            }
        }
        for (bet, stake) in &stakes {
            self.table
                .place(*bet, *stake)
                .map_err(|text| self.refusal(text, Some(*bet)))?;
        }
        self.remembered(stakes.len());
        self.reconcile();
        Ok(Edit::events(vec![self.book_changed("place_favourite")]))
    }
}

impl GameModule for LanternWheel {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.table = Table::new(0);
        self.undo_steps.clear();
        self.orphaned = 0;
        self.spendable = context.spendable;
        self.reconcile();
        self.chip = CHIPS[0];
        TableInfo {
            game: GAME.into(),
            name: NAME.into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: STAKE_QUANTUM,
                table_limit: roster::table_limit(),
            },
            roster: RosterSummary {
                artifact: "dream-catcher-roster.json".into(),
                schema: roster::SCHEMA,
                targets: Bet::ALL.len(),
            },
            cadence: cadence::table(),
            // No player decisions inside a round (S4): a lantern chain spins on its own.
            actions: Vec::new(),
            // The core sets the Run offer from the backend and the listing (CM-50).
            runs: None,
        }
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        let name = match command {
            GameCommand::SelectChip { value } => {
                if !CHIPS.contains(value) {
                    return Err(Refusal::new(
                        "chip_unavailable",
                        "That chip is not offered at this table",
                        None,
                    ));
                }
                self.chip = *value;
                return Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]));
            }
            GameCommand::Double => return self.double(),
            GameCommand::Place { target, chips } if target == ALL => {
                let amount = self.amount(*chips);
                self.table
                    .all(amount)
                    .map_err(|text| self.refusal(text, None))?;
                "place"
            }
            GameCommand::Place { target, chips } => {
                let bet = Self::target(target)?;
                let amount = self.amount(*chips);
                self.table
                    .place(bet, amount)
                    .map_err(|text| self.refusal(text, Some(bet)))?;
                "place"
            }
            GameCommand::Undo => return self.undo(),
            GameCommand::Clear => {
                let held = !self.table.stakes.is_empty();
                self.table
                    .clear()
                    .map_err(|text| self.refusal(text, None))?;
                if !held {
                    // The rule table remembers no clear of an empty felt.
                    self.reconcile();
                    return Ok(Edit::events(vec![self.book_changed("clear")]));
                }
                "clear"
            }
            GameCommand::Rebet => {
                self.table
                    .rebet()
                    .map_err(|text| self.refusal(text, None))?;
                "rebet"
            }
            GameCommand::PlaceFavourite { book } => return self.place_book(book),
            GameCommand::Remove { .. } | GameCommand::PlaceNeighbours { .. } => {
                return Err(Refusal::new(
                    "not_at_this_table",
                    "This table takes chips back with undo",
                    None,
                ));
            }
        };
        self.remembered(1);
        self.reconcile();
        Ok(Edit::events(vec![self.book_changed(name)]))
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let chip = self.chip;
        if target == ALL {
            // ALL SIX is a bundle: `payout: 0` means "no single payout" (grill F4).
            let stake = self.table.active();
            let limit = roster::table_limit();
            let room = (limit - stake).min(self.table.balance).max(0);
            // The cost row is what placing ALL SIX would add: the rule table's own clamped,
            // full-target-skipping addition (grill Q57), whatever the balance. A disposable
            // rule table holding the same book, unlocked and funded for every number's room,
            // computes it, so a low balance changes the admissibility row (the real table's
            // refusal, below), never the book being priced (Codex review of 1d2e8fd0). Only
            // when every number is full does that table refuse too; nothing is left to add,
            // and the row prices the chip on each number alone, as a full number's own row does.
            let preview = self.table.preview_all(chip);
            let alone = self.pricing_table().preview_all(chip).map_or_else(
                |_| Bet::ALL.into_iter().map(|bet| (bet, chip)).collect(),
                |book| self.addition(&book),
            );
            let added = preview
                .map(|book| economy::request(&book))
                .map_err(|text| self.refusal(text, None));
            return Ok(TargetQuote {
                id: ALL.into(),
                name: "ALL SIX".into(),
                payout: 0,
                payout_line: None,
                stake,
                chip,
                limit,
                room,
                room_rule: if limit - stake <= self.table.balance {
                    "target_limit"
                } else {
                    "insufficient_balance"
                },
                alone: economy::request(&alone),
                added,
            });
        }
        let bet = Self::target(target)?;
        let stake = self.table.stakes.get(&bet).copied().unwrap_or(0);
        let (room, room_rule) = [
            (bet.limit() - stake, "target_limit"),
            (self.table.balance, "insufficient_balance"),
        ]
        .into_iter()
        .min_by_key(|(room, _)| *room)
        .unwrap_or((0, "target_limit"));
        let added = self
            .table
            .preview_place(bet, chip)
            .map(|book| economy::request(&book))
            .map_err(|text| self.refusal(text, Some(bet)));
        Ok(TargetQuote {
            id: target_id(bet),
            name: bet.label(),
            payout: u16::try_from(bet.number()).unwrap_or(u16::MAX),
            payout_line: None,
            stake,
            chip,
            limit: bet.limit(),
            room: room.max(0),
            room_rule,
            alone: economy::request(&BTreeMap::from([(bet, chip)])),
            added,
        })
    }

    /// ALL SIX's cost row holds several numbers; its per-number room is one number's live
    /// limit, and every number's is the same (each one's maximum profit is the 20,000 to 1
    /// cap), so One stands for the bundle.
    fn target_limit_request(&self, target: &str) -> Option<QuoteRequest> {
        (target == ALL).then(|| economy::request(&BTreeMap::from([(Bet::One, self.chip)])))
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.table.stakes.is_empty() {
            return Err(empty_book());
        }
        Ok(economy::request(&self.table.stakes))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        if self.table.stakes.is_empty() {
            return Err(empty_book());
        }
        self.table
            .commit()
            .map_err(|text| self.refusal(text, None))?;
        // The rule table forgets its undo at commit.
        self.undo_steps.clear();
        self.orphaned = 0;
        Ok(Self::public_book(&self.table.stakes))
    }

    fn release(&mut self) {
        // The rule table has no unlock: the ledger refused, so the book stays and bets reopen.
        self.table.locked = false;
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::Dream(round) = outcome else {
            return Err(Refusal::new(
                "foreign_outcome",
                "The ledger returned another game's outcome",
                None,
            ));
        };
        let round: Round = round.clone();
        let book = self.table.stakes.clone();
        let (public, returns) = self.read(&round, &book);
        self.table
            .settle(round)
            .map_err(|text| self.refusal(text, None))?;
        self.previous = book;
        Ok((public, returns))
    }

    fn run_outcome(&self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let NativeRound::Dream(round) = outcome else {
            return Err(Refusal::new(
                "foreign_outcome",
                "The ledger returned another game's outcome",
                None,
            ));
        };
        if !self.table.locked {
            return Err(Refusal::new("not_committed", "No book is committed", None));
        }
        Ok(self.read(round, &self.table.stakes))
    }

    fn run_hold_ms(&self, rate: Rate) -> u64 {
        cadence::run_hold_ms(rate)
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
        self.reconcile();
    }

    fn reveal_after_ms(&self, round: &str, rate: Rate) -> u64 {
        cadence::reveal_after_ms(round, self.bonus_stops.get(), rate)
    }

    fn has_rate(&self, rate: Rate) -> bool {
        cadence::stop_ms(rate).is_some()
    }

    fn previous_book(&self) -> PublicBook {
        Self::public_book(&self.previous)
    }

    /// The fewest of the table's chips per stake (the chips each divide the next, so the
    /// largest first is fewest) and no numbers list: every target is one number (grill Q48).
    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        let mut chips = 0_u32;
        for (id, stake) in book {
            Self::target(id)?;
            let (count, _) = CHIPS
                .iter()
                .rev()
                .fold((0_i64, *stake), |(count, left), chip| {
                    (count + left / chip, left % chip)
                });
            chips = chips.saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
        }
        Ok(BookFacts {
            chips,
            numbers: Vec::new(),
        })
    }

    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        let foreign = |reason: String| Refusal::new("foreign_outcome", reason, None);
        let figures = statistics::statistics(history).map_err(foreign)?;
        serde_json::to_value(figures).map_err(|error| foreign(error.to_string()))
    }
}
