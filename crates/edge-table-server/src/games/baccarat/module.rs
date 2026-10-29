//! Baccarat's module (seam S3, the game's walking skeleton): one rule-crate table from one
//! table-chance seed per opening, its shoe reshuffled before a coup's quote as the crate does
//! (D72), the submitted book (ADR BA-0003) quoted on the shoe's unseen composition and played
//! through the table seat with a draw closure that deals the coup and returns its gross, as
//! the terminal does. No rule, price or draw is restated: wiring only.
use super::{book, coup, refusals, roster, shoe, submission, NAME};
use crate::{
    game::{not_at_this_table, Draws, Edit, GameCommand, GameModule, OpenContext, TargetQuote},
    protocol::{EventBody, PublicBook, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{refusal_text, Played, Step, TableSeat},
};
use craps_terminal::{
    baccarat::{
        economy::{self, BookRules},
        rules::{Bet, Money, Table, CHIPS, RESHUFFLE_BELOW},
    },
    economy::{
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
        units::Cents,
    },
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The table's commission mode as its public game state (No Commission is BA-05's).
const MODE: &str = "commission";

fn bets_closed() -> Refusal {
    Refusal::new(
        "bets_closed",
        "The coup is being dealt; wait for the result",
        None,
    )
}

fn empty_book() -> Refusal {
    Refusal::new("empty_book", "Place a chip first", None)
}

/// Whether a play must show the shoe before its quote: a reshuffle now, or one an earlier
/// errored play left unshown.
fn shoe_due(reshuffled: bool, unshown: bool) -> bool {
    reshuffled || unshown
}

/// Whether a shoe stays owed after a play: kept while plays error before returning their
/// steps, however many in a row, and cleared once a play's steps carry it (Codex review of
/// daf1081b).
fn shoe_owed_after(due: bool, errored: bool) -> bool {
    due && errored
}

/// One session's Baccarat table.
pub struct Baccarat {
    seat: Option<TableSeat>,
    table: Table,
    /// The shoe's number at this table, from 1.
    shoe: u32,
    /// A reshuffle the stream has not yet shown (a round refused after its shuffle).
    unshown_shoe: bool,
    spendable: i64,
    chip: Money,
    /// The module's own undo of stakes (grill Q34), one entry per accepted edit.
    undo: Vec<BTreeMap<Bet, Money>>,
    rules: BookRules,
    committed: bool,
    /// What the commit's submission changed, published before the coup's cards (Q71).
    submitted: Vec<submission::Change>,
    /// The game state last published: the felt's marks (decision D1).
    published: Value,
}

impl Default for Baccarat {
    fn default() -> Self {
        Self::new()
    }
}

impl Baccarat {
    #[must_use]
    pub fn new() -> Self {
        let table = Table::new(0);
        Self {
            seat: None,
            rules: economy::rules(&table),
            table,
            shoe: 1,
            unshown_shoe: false,
            spendable: 0,
            chip: CHIPS[0],
            undo: Vec::new(),
            committed: false,
            submitted: Vec::new(),
            published: json!({ "mode": MODE }),
        }
    }

    fn view_step(&self, offset_ms: Option<u64>) -> Step {
        Step::Shoe {
            view: shoe::view(&self.table, self.shoe),
            offset_ms,
        }
    }

    /// The crate's table balance is the spendable less the book (grill Q35).
    fn sync_balance(&mut self) {
        self.table.balance = self.spendable - self.table.active();
    }

    fn changed(&self, command: &str, detail: Value) -> Edit {
        let total = self.table.active();
        Edit {
            events: vec![EventBody::BookChanged {
                command: command.into(),
                book: book::public_book(&self.table.stakes),
                locked: std::collections::BTreeSet::new(),
                total_bet: total,
                balance: self.spendable - total,
                reveal_at: None,
            }],
            detail,
        }
    }

    /// Replaces the table with `next` as one undoable edit.
    fn accept(&mut self, next: Table, command: &str, detail: Value) -> Edit {
        self.undo.push(self.table.stakes.clone());
        self.table = next;
        self.changed(command, detail)
    }

    fn target(id: &str) -> Result<Bet, Refusal> {
        roster::bet(id).ok_or_else(|| book::unknown_target(id))
    }

    /// The table as the next coup will play it: the submission pass applied.
    fn submitted(&self) -> Result<Table, Refusal> {
        let mut candidate = self.table.clone();
        submission::submit(&mut candidate)?;
        Ok(candidate)
    }

    /// The quote of `table`'s book on the composition the next coup is dealt from: the shoe
    /// view's `unseen`, or a fresh shoe while the view shows the cut card out (the crate's
    /// `next_coup_shoe`, Baccarat grill Q48; the reshuffle itself waits for `prepare_coup`).
    fn request(&self, table: &Table) -> QuoteRequest {
        economy::request(
            &table.stakes,
            self.table.next_coup_shoe(),
            table.no_commission,
        )
    }

    /// The crate's own room for `bet`: its `Table::quote` of an unbounded amount with the
    /// balance out of the way (the caller bounds it by the balance), clipped by the crate to
    /// the side wager's allowance or the target's maximum, and the rule that binds.
    fn crate_room(&self, bet: Bet) -> (Money, &'static str) {
        let mut unbounded = self.table.clone();
        unbounded.balance = Money::MAX;
        match unbounded.quote(bet, Money::MAX) {
            Ok(quote) => {
                // The crate clips to the allowance, then to the maximum: the last clip binds.
                let binding = quote
                    .warnings
                    .iter()
                    .map(|w| refusals::warning(w))
                    .rfind(|code| ["allowance_reached", "maximum_reached"].contains(code));
                let rule = if binding == Some("allowance_reached") {
                    "side_allowance"
                } else {
                    "target_limit"
                };
                (quote.effective, rule)
            }
            Err(message) => (0, refusals::code(&message)),
        }
    }

    /// The stake the tooltip prices `bet` at: the chip, raised to the target's minimum (a
    /// lone chip under it is not a book the ledger validates; Codex reviews of b2f907cf,
    /// ce0c5d72 and 81db0738).
    fn priced_stake(&self, bet: Bet) -> Money {
        self.chip.max(bet.limits().0)
    }

    /// The tooltip's cost book of `bet` (S3 review; Q75): the target alone or, for a side bet
    /// the crate limits by the main stake, the side beside the least Player stake that admits
    /// it, read from the crate's own coefficient, so the ledger can price it as a book. The
    /// ledger's live limit is read on the side's own leg (`target_limit_request`).
    fn alone(&self, bet: Bet) -> QuoteRequest {
        self.alone_at(bet, self.priced_stake(bet))
    }

    /// `alone` with `bet`'s own leg at `amount`: a staked target's tag (S27 item 3). The
    /// one-chip book's leg may be raised to the minimum, so the server cannot find it at the
    /// chip. A side bet's Player leg keeps the one the one-chip book needs.
    fn alone_at(&self, bet: Bet, amount: Money) -> QuoteRequest {
        let stake = self.priced_stake(bet);
        let mut book = BTreeMap::from([(bet, amount)]);
        if let Some(&(numerator, denominator)) = self.table.policy.coefficients.get(&bet) {
            if numerator > 0 && denominator > 0 {
                let needed = (stake * denominator + numerator - 1) / numerator;
                book.insert(Bet::Player, needed.max(Bet::Player.limits().0));
            }
        }
        economy::request(&book, self.table.next_coup_shoe(), self.table.no_commission)
    }

    /// The felt's marks as the table's public state (BA-03 decision D1): what DEAL would
    /// return or trim now, from the crate's own submission projection, and the clip of the
    /// placement just made (`detail`'s allowance or maximum warning).
    fn marks(&self, detail: &Value) -> Value {
        let mut state = json!({ "mode": MODE });
        let projection: Vec<submission::Change> = self
            .table
            .submission_projection()
            .map(|projected| {
                projected
                    .changes
                    .into_iter()
                    .map(|(bet, previewed, submitted)| submission::Change {
                        bet,
                        previewed,
                        submitted,
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !projection.is_empty() {
            state["projection"] = submission::public(&projection);
        }
        let clipped = detail["warnings"].as_array().is_some_and(|warnings| {
            warnings
                .iter()
                .any(|w| w == "allowance_reached" || w == "maximum_reached")
        });
        if clipped {
            state["clip"] = json!({
                "target": detail["target"],
                "chip": detail["chip"],
                "effective": detail["effective"],
                "warnings": detail["warnings"],
            });
        }
        state
    }

    /// `edit` with the felt's marks appended when they changed.
    fn publish_marks(&mut self, mut edit: Edit) -> Edit {
        let state = self.marks(&edit.detail);
        if state != self.published {
            self.published = state.clone();
            edit.events.push(EventBody::GameState {
                state,
                reveal_at: None,
            });
        }
        edit
    }

    fn edit(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        let empty = || Value::Object(serde_json::Map::new());
        match command {
            GameCommand::Place { target, chips } => {
                let bet = Self::target(target)?;
                let (next, detail) = book::place(&self.table, bet, self.chip, *chips)?;
                Ok(self.accept(next, "place", detail))
            }
            GameCommand::Remove { target } => {
                let bet = Self::target(target)?;
                if !self.table.stakes.contains_key(&bet) {
                    return Err(Refusal::new(
                        "nothing_on_target",
                        format!("Nothing on {}", refusals::name(bet)),
                        None,
                    ));
                }
                let mut next = self.table.clone();
                next.remove(bet, self.chip).map_err(|message| {
                    let refused = refusals::refusal(&message, Some(bet));
                    if refused.rule == "side_dependent" {
                        // The side bets the main stake holds up, by the crate's own flag.
                        let sides: Vec<Bet> = self
                            .table
                            .stakes
                            .keys()
                            .copied()
                            .filter(|side| side.constrained())
                            .collect();
                        refusals::side_dependent(&sides)
                    } else {
                        refused
                    }
                })?;
                Ok(self.accept(next, "remove", empty()))
            }
            GameCommand::Undo => {
                let stakes = self
                    .undo
                    .pop()
                    .ok_or_else(|| Refusal::new("nothing_to_undo", "Nothing to undo", None))?;
                self.table.stakes = stakes;
                Ok(self.changed("undo", empty()))
            }
            GameCommand::Clear => {
                if self.table.stakes.is_empty() {
                    return Err(empty_book());
                }
                let mut next = self.table.clone();
                next.clear();
                Ok(self.accept(next, "clear", empty()))
            }
            GameCommand::Double => {
                let (next, detail) = book::double(&self.table)?;
                Ok(self.accept(next, "double", detail))
            }
            GameCommand::Rebet => {
                if !self.table.stakes.is_empty() {
                    return Err(Refusal::new(
                        "book_not_empty",
                        "Clear the book to place the previous one",
                        None,
                    ));
                }
                let mut next = self.table.clone();
                next.repeat()
                    .map_err(|message| refusals::refusal(&message, None))?;
                Ok(self.accept(next, "rebet", empty()))
            }
            GameCommand::PlaceFavourite { book: favourite } => {
                let next = book::place_book(&self.table, favourite)?;
                Ok(self.accept(next, "place_favourite", empty()))
            }
            GameCommand::SelectChip { .. } | GameCommand::PlaceNeighbours { .. } => {
                Err(not_at_this_table())
            }
        }
    }
}

impl GameModule for Baccarat {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        self.seat = context.seat;
        // Each opening takes the table's next chance generation: a new shoe every time.
        // Without a seat no coup can be dealt (`play` refuses), and the table still shows a
        // fresh, undealt shoe 1 rather than the last shoe renumbered.
        self.table = Table::new(
            self.seat
                .as_mut()
                .map_or(0, |seat| seat.chance().next_seed()),
        );
        self.shoe = 1;
        self.unshown_shoe = false;
        self.undo.clear();
        self.committed = false;
        self.submitted.clear();
        self.published = json!({ "mode": MODE });
        self.rules = economy::rules(&self.table);
        self.sync_balance();
        // The crate has per-target maxima only (grill Q24): the table limit is their sum, a
        // number the protocol requires that never binds.
        let table_limit = Bet::ALL.into_iter().map(|bet| bet.limits().1).sum();
        TableInfo {
            game: GameId::Baccarat.ledger_name().into(),
            name: NAME.into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: 1,
                table_limit,
            },
            roster: RosterSummary {
                artifact: roster::ARTIFACT.into(),
                schema: roster::SCHEMA,
                targets: Bet::ALL.len(),
            },
            cadence: coup::cadence(),
            actions: Vec::new(),
            runs: None,
        }
    }

    fn opening(&mut self) -> Vec<Step> {
        vec![
            self.view_step(None),
            Step::GameState {
                state: json!({ "mode": MODE }),
                offset_ms: None,
            },
        ]
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        if let GameCommand::SelectChip { value } = command {
            if !CHIPS.contains(value) {
                return Err(Refusal::new(
                    "chip_unavailable",
                    format!("{value} is not a chip at this table"),
                    None,
                ));
            }
            self.chip = *value;
            return Ok(Edit::events(vec![EventBody::ChipSelected { chip: *value }]));
        }
        if self.committed {
            return Err(bets_closed());
        }
        self.sync_balance();
        let edit = self.edit(command)?;
        Ok(self.publish_marks(edit))
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let bet = Self::target(target)?;
        // A target this mode does not offer (Banker Six at Commission) has no tooltip to
        // price: the crate's refusal says why.
        if let Err(message) = self.table.quote(bet, Money::MAX) {
            let refused = refusals::refusal(&message, Some(bet));
            if refused.rule == "mode_required" {
                return Err(refused);
            }
        }
        let line = bet.ratio();
        let payout = line
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|whole| whole.parse::<u16>().ok())
            .unwrap_or(0);
        let stake = self.table.stakes.get(&bet).copied().unwrap_or(0);
        let (_, limit) = bet.limits();
        let balance = self.spendable - self.table.active();
        let mut room = self.crate_room(bet);
        if balance < room.0 {
            room = (balance, "balance");
        }
        let mut sync = self.table.clone();
        sync.balance = balance;
        let added = book::place(&sync, bet, self.chip, 1).and_then(|(next, _)| {
            let mut submitted = next;
            submitted
                .submit()
                .map_err(|message| refusals::refusal(&message, None))?;
            Ok(self.request(&submitted))
        });
        Ok(TargetQuote {
            id: roster::target_id(bet).into(),
            name: refusals::name(bet).into(),
            payout,
            payout_line: (line != format!("{payout}:1")).then(|| line.to_owned()),
            stake,
            chip: self.chip,
            limit,
            room: room.0.max(0),
            room_rule: room.1,
            alone: self.alone(bet),
            added,
        })
    }

    fn target_limit_request(&self, target: &str) -> Option<QuoteRequest> {
        let bet = roster::bet(target)?;
        bet.constrained().then(|| {
            economy::request(
                [(&bet, &self.priced_stake(bet))],
                self.table.next_coup_shoe(),
                self.table.no_commission,
            )
        })
    }

    fn staked_alone(&self, target: &str, amount: i64) -> Option<QuoteRequest> {
        let bet = roster::bet(target)?;
        Some(self.alone_at(bet, amount))
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        let submitted = self.submitted()?;
        Ok(self.request(&submitted))
    }

    fn rules(&self) -> &dyn ValidateBook {
        &self.rules
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        if self.committed {
            return Err(bets_closed());
        }
        self.sync_balance();
        self.submitted = submission::submit(&mut self.table)?;
        // The submission released the preview's chips: Undo starts from the submitted
        // book, whether the coup is dealt or the ledger refuses it (ADR BA-0003).
        self.undo.clear();
        self.committed = true;
        Ok(book::public_book(&self.table.stakes))
    }

    /// The submitted book stays on the felt (ADR BA-0003): the snapshot already shows it,
    /// Undo starts from it (`commit` cleared the stack) and Rebet restores the preview the
    /// crate's `submit` recorded. The crate's private `submitted` flag stays set; it only
    /// decides whether `settle` records a preview, and every coup here is submitted first.
    fn release(&mut self) {
        self.committed = false;
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let _ = outcome;
        Err(not_at_this_table())
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        // Without a seat nothing is dealt, burned or reshuffled.
        let Some(seat) = self.seat.as_ref() else {
            return Err(Refusal::new(
                "table_unavailable",
                crate::game::NOT_ON_THIS_NETWORK,
                None,
            ));
        };
        let mut steps = Vec::new();
        // The crate reshuffles before the quote when the cut card has come out (D72).
        let reshuffles = self.table.shoe_remaining < RESHUFFLE_BELOW;
        let coup = self
            .table
            .prepare_coup()
            .map_err(|message| refusals::refusal(&message, None))?;
        if reshuffles {
            self.shoe += 1;
        }
        let announce = shoe_due(reshuffles, self.unshown_shoe);
        if announce {
            steps.push(self.view_step(Some(0)));
        }
        // The submission's changes at their spots, before the first card (Q71); the felt's
        // marks of the composed book end with it.
        let changes = std::mem::take(&mut self.submitted);
        let rest = json!({ "mode": MODE });
        if !changes.is_empty() {
            steps.push(Step::GameState {
                state: json!({ "mode": MODE, "submission": submission::public(&changes) }),
                offset_ms: Some(0),
            });
        } else if self.published != rest {
            steps.push(Step::GameState {
                state: rest.clone(),
                offset_ms: Some(0),
            });
        }
        let request = economy::request(
            &self.table.stakes,
            self.table.unseen(),
            self.table.no_commission,
        );
        let rules = economy::rules(&self.table);
        let table = &mut self.table;
        let played = seat.play(request, &rules, move || {
            let hand = table.deal_coup(coup);
            let gross = table.gross(&hand);
            (hand, Cents(gross))
        });
        let played = match played {
            Ok(played) => {
                self.unshown_shoe = shoe_owed_after(announce, false);
                played
            }
            Err(refusal) => {
                // The shuffle stands; the next round shows it first. None of these steps
                // reaches the felt, so `published` keeps the marks the felt still shows and
                // the reopened book's next edit replaces them (review round 1, finding 1).
                self.unshown_shoe = shoe_owed_after(announce, true);
                return Err(refusal);
            }
        };
        // Every coup that returns ends with the felt's marks cleared (review round 1).
        self.published = rest.clone();
        match played {
            Played::Refused(reason) => {
                if !changes.is_empty() {
                    // The refused coup's submission marks end with it: the felt reopens on
                    // the submitted book with no "at DEAL" plate left on it. The core stops
                    // at `refused`, so the clearing state goes before it.
                    steps.push(Step::GameState {
                        state: rest,
                        offset_ms: Some(0),
                    });
                }
                steps.push(Step::refused(reason, refusal_text(reason)));
            }
            Played::Drawn(drawn) => {
                let hand = drawn.outcome.clone();
                let (mut reveal, last) = coup::card_steps(&hand);
                reveal.push(self.view_step(Some(last)));
                if !changes.is_empty() {
                    // The marks have done their work once the cards are out.
                    reveal.push(Step::GameState {
                        state: json!({ "mode": MODE }),
                        offset_ms: Some(last),
                    });
                }
                self.table.settle(hand.clone());
                reveal.push(Step::Outcome {
                    outcome: coup::outcome(&hand, MODE, self.shoe, self.table.round_number),
                    returns: coup::returns(&self.table.settlements),
                    offset_ms: last + coup::RESULT_AFTER_LAST_MS,
                });
                self.undo.clear();
                self.committed = false;
                steps.extend(drawn.steps(reveal));
            }
        }
        Ok(steps)
    }

    fn previous_book(&self) -> PublicBook {
        book::public_book(&self.table.last_preview)
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
        self.sync_balance();
    }
}

#[cfg(test)]
mod tests {
    use super::{shoe_due, shoe_owed_after};

    #[test]
    fn a_reshuffle_stays_owed_across_consecutive_errored_plays_until_a_play_returns() {
        // The cut card came out: the first play reshuffles and errors.
        let mut owed = false;
        let due = shoe_due(true, owed);
        assert!(due);
        owed = shoe_owed_after(due, true);
        assert!(owed, "the shoe is owed after the first error");
        // The second play does not reshuffle again and also errors.
        let due = shoe_due(false, owed);
        assert!(due, "the second play still owes the shoe");
        owed = shoe_owed_after(due, true);
        assert!(owed, "and still owes it after a second error");
        // The recovering play shows it before its quote, then nothing is owed.
        let due = shoe_due(false, owed);
        assert!(due, "the recovering play shows the new shoe first");
        owed = shoe_owed_after(due, false);
        assert!(!owed);
        assert!(!shoe_due(false, owed));
    }
}
