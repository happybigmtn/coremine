//! Blackjack's module (seam S4, the game's walking skeleton): one rule-crate `Table` per
//! identity at this game, from table chance (generation 0 first), kept for the server's life
//! so every deal is the continuation the economy's owner replays. The book is the table's
//! (BJ ADR 0004); a deal is committed through `Wallet::commit_blackjack` on the live table,
//! every decision through `Wallet::decide_blackjack` only (its contingent stake is read from
//! the acknowledged transition, never debited twice), and the call that ends the players'
//! turn completes the dealer's hand and settles the book (`settle_carrying`), as the
//! terminal's `settle_if_final` does (BJ ADR 0002). No rule, price or draw is restated here:
//! wiring only.
use super::{
    book::{self, Placement},
    cadence, favourite,
    offers::{self, Action, HandIds},
    roster, shoe, stage, statistics, NAME,
};
use crate::{
    decide::{added_stake, DecideRefusal, Offer},
    favourites::BookFacts,
    game::{
        not_at_this_table, Draws, Edit, GameCommand, GameModule, OpenContext, TargetQuote,
        NOT_ON_THIS_NETWORK,
    },
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{Step, TableSeat},
};

/// The undo depth the native table keeps (`rules.rs`, `Table::place`): the oldest book goes
/// first.
const UNDO_DEPTH: usize = 128;
use craps_terminal::{
    blackjack::{
        economy::{contingent, Rules, Variant},
        rules::{Bet, Decision, Money, Phase, Settlement, Table, CHIPS, SEATS},
    },
    economy::{
        journal::events::StakeKind,
        quote::{
            types::{GameId, QuoteRequest},
            validate::ValidateBook,
        },
        run_draw::NativeRound,
        units::{BookId, Cents},
    },
};
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};

/// The identity's live table at this game, kept across openings of it in one server's life:
/// the economy's owner replays every deal from the first book's seed, so a later deal must
/// come from the same table (S4 plan, "Lineage"). Reopening after a restart needs the
/// owner's `restore_blackjack` (E1). The module's count of the table's shoe goes with it.
pub type Lineage = Rc<RefCell<Option<(Table, shoe::Count)>>>;

fn empty() -> Value {
    Value::Object(serde_json::Map::new())
}

fn no_seat() -> Refusal {
    Refusal::new("table_unavailable", NOT_ON_THIS_NETWORK, None)
}

fn economy_error(error: &impl std::fmt::Display) -> Refusal {
    Refusal::new("economy_error", format!("Economy error: {error}"), None)
}

/// The wire word of a contingent stake's kind.
const fn kind_word(kind: StakeKind) -> &'static str {
    match kind {
        StakeKind::Split => "split",
        StakeKind::Double => "double",
        StakeKind::Insurance => "insurance",
    }
}

/// The round on the table: its economy book, the committed book's public form, the hands'
/// public IDs, and the bankroll the economy's owner funds its decisions from.
#[derive(Clone)]
struct Round {
    book: BookId,
    committed: PublicBook,
    ids: HandIds,
    /// The owner replays every decision on the table's balance as it was at the deal, less
    /// the stakes the round's decisions added (`RoundScript.available`): money that reaches
    /// the account later (another session's deposit, a Run's reservation released) never
    /// funds a decision there, and a decision the replay cannot fund is an owner-journal
    /// fault, not a refusal (codex c9892844 #2, BJ-21). The slot funds decisions from the
    /// lesser of this and the spendable balance until the owner's lane fixes it (CR-BJ7).
    bankroll: Money,
}

/// One session's Blackjack table.
pub struct Blackjack {
    lineage: Lineage,
    seat: Option<TableSeat>,
    table: Table,
    spendable: Money,
    chip: Money,
    /// The book: an ordered placement list (ADR 0004), and the module's undo of it.
    list: Vec<Placement>,
    undo: Vec<Vec<Placement>>,
    /// The last dealt book, which rebet restores.
    previous: Vec<Placement>,
    /// Closed to edits from `commit` until the round settles or is refused.
    committed: bool,
    round: Option<Round>,
    rules: Rules,
    /// Which shoe the table deals from, and the hole card's (ADR 0003).
    shoe: shoe::Count,
    /// The felt as the last stage's stamps left it (BJ-08).
    felt: cadence::Felt,
    /// The pace the round in play is stamped at: its `committed` rate's (BJ-11).
    pace: &'static cadence::Pace,
}

impl Blackjack {
    /// A table on `lineage`, the identity's table at this game.
    #[must_use]
    pub fn new(lineage: Lineage) -> Self {
        Self {
            lineage,
            seat: None,
            table: Table::new(0),
            spendable: 0,
            chip: CHIPS[0],
            list: Vec::new(),
            undo: Vec::new(),
            previous: Vec::new(),
            committed: false,
            round: None,
            rules: Variant::Classic.rules(),
            shoe: shoe::Count::default(),
            felt: cadence::Felt::default(),
            pace: &cadence::NORMAL,
        }
    }

    /// `list` on a scratch table with the spendable, for rule checks and quotes.
    fn staked(&self, list: &[Placement]) -> Result<Table, Refusal> {
        book::scratch(self.spendable, list)
    }

    fn changed(&self, command: &str, detail: Value) -> Edit {
        let total = book::total(&self.list);
        Edit {
            events: vec![EventBody::BookChanged {
                command: command.into(),
                book: book::public_book(&self.list),
                locked: std::collections::BTreeSet::new(),
                total_bet: total,
                balance: self.spendable - total,
                reveal_at: None,
            }],
            detail,
        }
    }

    /// Adopts `next` as one undoable edit when the crate takes it.
    fn adopt(
        &mut self,
        next: Vec<Placement>,
        command: &str,
        detail: Value,
    ) -> Result<Edit, Refusal> {
        self.staked(&next)?;
        if self.undo.len() == UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo.push(std::mem::replace(&mut self.list, next));
        Ok(self.changed(command, detail))
    }

    fn target(id: &str) -> Result<(usize, Bet), Refusal> {
        roster::target(id).ok_or_else(|| book::unknown_target(id))
    }

    fn edit(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::Place { target, chips } => {
                let (seat, bet) = Self::target(target)?;
                let amount = self.chip.saturating_mul(Money::from(*chips));
                let mut next = self.list.clone();
                book::append(&mut next, (seat, bet, self.chip, Money::from(*chips)));
                let detail = json!({ "target": target, "requested": amount, "effective": amount });
                self.adopt(next, "place", detail)
            }
            GameCommand::Remove { target } => {
                let (seat, bet) = Self::target(target)?;
                let next = book::remove(&self.list, seat, bet).ok_or_else(|| {
                    Refusal::new("nothing_on_target", format!("Nothing on {target}"), None)
                })?;
                // The replay refuses a side bet left without its Main (grill Q86): said as
                // what the player removes, not what they place.
                self.adopt(next, "remove", empty()).map_err(|refusal| {
                    if refusal.rule == "side_needs_main" {
                        Refusal::new("side_needs_main", "Remove the spot's side bets first", None)
                    } else {
                        refusal
                    }
                })
            }
            GameCommand::Undo => {
                // The saved book is staked again on today's balance (a withdrawal may have
                // left too little for it); a refusal keeps the book and the history.
                let list = self
                    .undo
                    .last()
                    .ok_or_else(|| Refusal::new("nothing_to_undo", "Nothing to undo", None))?;
                self.staked(list)?;
                self.list = self.undo.pop().unwrap_or_default();
                Ok(self.changed("undo", empty()))
            }
            GameCommand::Clear => {
                if self.list.is_empty() {
                    return Err(book::empty_book());
                }
                self.adopt(Vec::new(), "clear", empty())
            }
            GameCommand::Double => {
                if self.list.is_empty() {
                    return Err(book::empty_book());
                }
                self.adopt(book::doubled(&self.list), "double", empty())
            }
            GameCommand::Rebet => {
                if !self.list.is_empty() {
                    return Err(Refusal::new(
                        "book_not_empty",
                        "Clear the book to place the previous one",
                        None,
                    ));
                }
                if self.previous.is_empty() {
                    return Err(Refusal::new("no_previous_book", "No previous book", None));
                }
                self.adopt(
                    book::from_public(&book::public_book(&self.previous))?,
                    "rebet",
                    empty(),
                )
            }
            GameCommand::PlaceFavourite { book: favourite } => {
                let next = book::adding_public(self.spendable, &self.list, favourite)?;
                self.adopt(next, "place_favourite", empty())
            }
            GameCommand::SelectChip { .. } | GameCommand::PlaceNeighbours { .. } => {
                Err(not_at_this_table())
            }
        }
    }

    fn seat(&self) -> Result<&TableSeat, Refusal> {
        self.seat.as_ref().ok_or_else(no_seat)
    }

    /// The book's added principal as the economy's record holds it.
    fn added(seat: &TableSeat, book: BookId) -> Money {
        seat.wallet()
            .economy()
            .state()
            .books
            .get(&book)
            .map_or(0, |record| record.added_stake.0)
    }

    /// The crate's table balance is the identity's spendable (the round's stakes are debited),
    /// within a round never more than the owner's bankroll for it.
    fn sync_balance(&mut self) {
        if let Some(seat) = self.seat.as_ref() {
            let spendable = seat.available();
            self.table.balance = self
                .round
                .as_ref()
                .map_or(spendable, |round| spendable.min(round.bankroll));
        }
    }

    /// What the round offers now, with the economy's room on each stake-adding offer.
    fn offers(&mut self) -> Vec<Offer> {
        self.sync_balance();
        let Some(round) = self.round.as_ref() else {
            return Vec::new();
        };
        let mut offers = offers::offers(&mut self.table, &round.ids);
        if let Some(seat) = self.seat.as_ref() {
            let room = seat.wallet().contingent_room(round.book).0;
            for offer in offers.iter_mut().filter(|offer| offer.stake.is_some()) {
                offer.room = Some(room);
                // The economy's room, when the balance is not already the reason (Q103).
                if offer.unavailable.is_none() {
                    offer.unavailable = Action::from_word(&offer.action).and_then(|action| {
                        offers::reason(&self.table, action.decision(), Some(room))
                    });
                }
            }
        }
        offers
    }

    /// The stage's end: the game state and the next offers while the players decide; or, once
    /// the players' turn is over, the dealer's completion, the outcome and the settlement in
    /// this same call (ADR 0002), the game state following the hole card's `turned` (G13).
    fn conclude(&mut self, steps: &mut Vec<Step>) -> Result<(), Refusal> {
        // A copy: the game states below borrow `self` mutably.
        let Some(round) = self.round.clone() else {
            return Ok(());
        };
        if matches!(self.table.phase, Phase::Insurance | Phase::Player) {
            let state = self.view(true, None);
            steps.push(Step::GameState {
                state,
                offset_ms: Some(0),
            });
            let offers = self.offers();
            steps.push(Step::Offered { offers });
            return Ok(());
        }
        if self.table.phase != Phase::Dealer {
            return Err(Refusal::new(
                "table_rule",
                "The hand is neither deciding nor complete",
                None,
            ));
        }
        self.table
            .complete_dealer()
            .map_err(|message| Refusal::new("table_rule", message, None))?;
        steps.extend(stage::dealer(&self.table));
        let state = self.view(false, None);
        steps.push(Step::GameState {
            state,
            offset_ms: Some(0),
        });
        let results = self
            .table
            .projected_settlements()
            .ok_or_else(|| Refusal::new("table_rule", "The dealer's hand is not complete", None))?;
        let gross = Variant::Classic.gross(&results);
        let (outcome, returns) =
            stage::outcome(&self.table, &round.ids, &round.committed, &results);
        steps.push(Step::Outcome {
            outcome,
            returns,
            offset_ms: 0,
        });
        // The settled stage, its stakes from the results before `settle` zeroes them (G2).
        let state = self.view(false, Some(&results));
        steps.push(Step::GameState {
            state,
            offset_ms: Some(0),
        });
        // The crate's own settlement keeps the table the continuation the owner replays.
        self.table
            .settle()
            .map_err(|message| Refusal::new("table_rule", message, None))?;
        let book = round.book;
        let seat = self.seat()?;
        steps.extend(seat.settle(
            book,
            Cents(gross),
            Variant::Classic.earned(&results, &self.table),
        ));
        self.finish();
        Ok(())
    }

    /// The game state of the table now (see [`stage::game_state`]). The stage's shoe steps
    /// (`shoe::Count::stage`, BJ-04) stamp the shoe's number once a reshuffle is counted.
    fn view(&mut self, hole_down: bool, settled: Option<&[Settlement]>) -> Value {
        self.sync_balance();
        let Some(round) = self.round.as_ref() else {
            return Value::Null;
        };
        stage::game_state(
            &self.table,
            &round.ids,
            &round.committed,
            stage::View {
                hole_down,
                settled,
                shoe: self.shoe.number(),
            },
        )
    }

    /// The round is over: the book becomes the previous book and bets reopen.
    fn finish(&mut self) {
        self.round = None;
        self.committed = false;
        self.previous = std::mem::take(&mut self.list);
        self.undo.clear();
    }

    /// Deals the book staked on the live table, accepted as `book`: the deal's steps.
    fn deal(&mut self, book: BookId, accepted: Step) -> Result<Vec<Step>, Refusal> {
        let dealt = self.table.deal().and_then(|()| self.table.reveal_opening());
        if let Err(message) = dealt {
            // Before chance: the accepted book is voided, as the terminal does.
            book::unstake(&mut self.table);
            let seat = self.seat()?;
            let voided = seat.wallet().economy_mut().void(book);
            return Err(Refusal::new(
                "table_rule",
                match voided {
                    Ok(_) => message,
                    Err(error) => format!("{message} · economy error: {error}"),
                },
                None,
            ));
        }
        let ids = HandIds::dealt(&self.table);
        self.round = Some(Round {
            book,
            committed: book::public_book(&self.list),
            ids,
            // The live table's own balance after the stakes: what the owner's replay holds.
            bankroll: self.table.balance,
        });
        let mut steps = vec![accepted];
        if let Some(round) = self.round.as_ref() {
            steps.extend(stage::deal(&self.table, &round.ids));
        }
        self.conclude(&mut steps)?;
        Ok(steps)
    }
}

/// The table goes back to the identity's lineage when the session leaves it (a round is
/// never in flight then: the core refuses to open another table until it settles).
impl Drop for Blackjack {
    fn drop(&mut self) {
        if self.seat.is_some() {
            let table = std::mem::replace(&mut self.table, Table::new(0));
            *self.lineage.borrow_mut() = Some((table, self.shoe));
        }
    }
}

impl GameModule for Blackjack {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        self.seat = context.seat;
        let kept = self.lineage.borrow_mut().take();
        (self.table, self.shoe) = match (kept, self.seat.as_mut()) {
            (Some(kept), _) => kept,
            // The identity's first table at this game takes the next chance generation.
            (None, Some(seat)) => (
                Table::new(seat.chance().next_seed()),
                shoe::Count::default(),
            ),
            (None, None) => (Table::new(0), shoe::Count::default()),
        };
        let cadence = cadence::table(&context.backend);
        TableInfo {
            game: GameId::Blackjack.ledger_name().into(),
            name: NAME.into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: 1,
                table_limit: roster::table_limit(),
            },
            roster: RosterSummary {
                artifact: roster::ARTIFACT.into(),
                schema: roster::SCHEMA,
                targets: SEATS * Bet::ALL.len(),
            },
            cadence,
            actions: Action::table_actions(),
            // Rounds share a shoe and wait for decisions: no Runs (the economy's SharedShoe).
            runs: None,
        }
    }

    fn opening(&mut self) -> Vec<Step> {
        vec![Step::Shoe {
            view: self.shoe.view(&self.table),
            offset_ms: None,
        }]
    }

    /// The roster the felt prints (BJ-25 #6): every target's minimum, limit and payout lines
    /// from the rule crate, the same figures as the checked-in roster artifact, so the
    /// browser prints the terms this table pays and keeps only EDGE's labels.
    fn printed(&self) -> Option<Value> {
        serde_json::to_value(roster::artifact()).ok()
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
            return Err(book::bets_closed());
        }
        self.edit(command)
    }

    /// Refused while a round is in flight: a quote is conditioned on the shoe's unseen
    /// composition, which leaves the hole card out while it is down, so its digest or price
    /// would name the hole (Codex review of S4, P1).
    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        if self.committed {
            return Err(book::bets_closed());
        }
        let (seat, bet) = Self::target(target)?;
        let stake = book::stake(&self.list, seat, bet);
        let balance = self.spendable - book::total(&self.list);
        let headroom = bet.maximum() - stake;
        let (room, room_rule) = if balance < headroom {
            (balance, "balance")
        } else {
            (headroom, "target_limit")
        };
        // The chip alone: on a side bet, beside the spot's Main as the book holds it, since the
        // economy prices a side bet only beside its Main; without one there is nothing to price.
        let main = book::stake(&self.list, seat, Bet::Main);
        let mut alone_list = Vec::new();
        if bet != Bet::Main {
            if main == 0 {
                return Err(book::side_needs_main());
            }
            for &run in self
                .list
                .iter()
                .filter(|(s, b, _, _)| *s == seat && *b == Bet::Main)
            {
                book::append(&mut alone_list, run);
            }
        }
        let alone_table = book::scratch(Money::MAX / 4, &alone_list)?;
        let mut added_list = self.list.clone();
        book::append(&mut added_list, (seat, bet, self.chip, 1));
        Ok(TargetQuote {
            id: target.into(),
            name: format!("Spot {} {}", seat + 1, roster::label(bet)),
            payout: 1,
            // Every target's printed table: a side bet's categories, and the Main's 3:2 natural
            // beside its even-money win, which `payout` (a whole `n:1`) cannot say (BJ-05).
            payout_line: Some(
                roster::payouts(bet)
                    .iter()
                    .map(|line| format!("{} {}:{}", line.name, line.pays, line.per))
                    .collect::<Vec<_>>()
                    .join(" / "),
            ),
            stake,
            chip: self.chip,
            limit: bet.maximum(),
            room: room.max(0),
            room_rule,
            alone: book::on_live(
                &self.table,
                Variant::Classic.request_with(&alone_table, seat, bet, self.chip),
            ),
            added: self
                .staked(&added_list)
                .map(|table| book::request(&self.table, &table)),
        })
    }

    /// A side bet's live limit is of its own leg; `target_quote` prices it beside its Main
    /// (CR-BJ6 §2). A Main is priced alone, so it needs none.
    fn target_limit_request(&self, target: &str) -> Option<QuoteRequest> {
        let (seat, bet) = roster::target(target)?;
        if bet == Bet::Main || self.committed {
            return None;
        }
        let empty = book::scratch(Money::MAX / 4, &[]).ok()?;
        Some(book::on_live(
            &self.table,
            Variant::Classic.request_with(&empty, seat, bet, self.chip),
        ))
    }

    /// Refused while a round is in flight, as `target_quote` is.
    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.committed {
            return Err(book::bets_closed());
        }
        if self.list.is_empty() {
            return Err(book::empty_book());
        }
        Ok(book::request(&self.table, &self.staked(&self.list)?))
    }

    fn rules(&self) -> &dyn ValidateBook {
        &self.rules
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        if self.committed {
            return Err(book::bets_closed());
        }
        if self.list.is_empty() {
            return Err(book::empty_book());
        }
        self.staked(&self.list)?
            .can_deal()
            .map_err(|message| Refusal::new("main_first", message, None))?;
        self.committed = true;
        Ok(book::public_book(&self.list))
    }

    /// A refused deal changed nothing on the live table (it was staked on a copy, G3): the
    /// book stays on the felt and bets reopen.
    fn release(&mut self) {
        self.committed = false;
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let _ = outcome;
        Err(not_at_this_table())
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        let seat = self.seat.as_ref().ok_or_else(no_seat)?;
        // ADR 0004: the live table cleared, its balance the spendable, the list placed.
        book::stake_live(&mut self.table, seat.available(), &self.list)?;
        let table = &self.table;
        let request = Variant::Classic.request(table);
        let committed = seat.commit_native(&request, |wallet| wallet.commit_blackjack(table));
        match committed {
            Ok(Ok((book, accepted))) => {
                let before = shoe::remaining(&self.table);
                let shown = self.shoe.number();
                let sides = self.list.iter().any(|&(_, bet, _, _)| bet != Bet::Main);
                let mut steps = self.deal(book, accepted)?;
                self.shoe.stage(&self.table, before, 0, true, &mut steps);
                self.felt = cadence::Felt::new_round(shown);
                cadence::stamp(
                    &mut steps,
                    &mut self.felt,
                    &cadence::Stage::Deal { sides },
                    self.pace,
                );
                Ok(steps)
            }
            Ok(Err(refused)) => {
                book::unstake(&mut self.table);
                Ok(vec![refused])
            }
            Err(refusal) => {
                book::unstake(&mut self.table);
                Err(refusal)
            }
        }
    }

    /// The deal of a round committed at `rate`: every stage of it is stamped at that rate's pace.
    fn play_at_rate(&mut self, rate: Rate) -> Result<Vec<Step>, Refusal> {
        self.pace = cadence::pace(rate);
        self.play()
    }

    fn decide(&mut self, offer: &Offer) -> Result<Vec<Step>, DecideRefusal> {
        let action = Action::from_word(&offer.action).ok_or(DecideRefusal::NotOffered)?;
        let decision = action.decision();
        let (book, turn) = {
            let round = self.round.as_ref().ok_or(DecideRefusal::NoRound)?;
            let turn = self.table.turn;
            let target = turn.and_then(|(seat, hand)| round.ids.target(seat, hand));
            if !action.table_wide() && offer.target != target {
                return Err(DecideRefusal::NotOffered);
            }
            (round.book, turn)
        };
        self.sync_balance();
        let seat = self.seat.as_ref().ok_or(DecideRefusal::NoRound)?;
        let stake = contingent(&self.table, decision);
        // The economy's refusals outrank the table's (the terminal's order, grill Q104).
        if let Some((amount, _)) = stake {
            let room = seat.wallet().contingent_room(book).0;
            if amount > room {
                return Err(DecideRefusal::Economy(Refusal::new(
                    "contingent_room",
                    format!(
                        "{} needs {amount}; the book's priced room is {room}",
                        decision.name()
                    ),
                    Some(room),
                )));
            }
            let available = seat.available();
            if amount > available {
                return Err(DecideRefusal::Economy(Refusal::new(
                    "insufficient_balance",
                    offers::reason(&self.table, decision, None).unwrap_or_else(|| {
                        format!("{} needs {amount}; available {available}", decision.name())
                    }),
                    Some(available),
                )));
            }
        }
        // Then the table's own verdict (grill Q104), worded from public facts (Q103).
        if self.table.can_decide(decision).is_err() {
            let why = offers::reason(&self.table, decision, None);
            return Err(DecideRefusal::Unfunded(why.unwrap_or_default()));
        }
        let before = Self::added(seat, book);
        seat.wallet()
            .decide_blackjack(book, decision)
            .map_err(|error| DecideRefusal::Economy(economy_error(&error)))?;
        // Acknowledged: from here a failure is the table's, and the round needs recovery.
        let after = Self::added(seat, book);
        let kind = stake.map_or("", |(_, kind)| kind_word(kind));
        let mut steps: Vec<Step> = added_stake(before, after, kind)?.into_iter().collect();
        let left = shoe::remaining(&self.table);
        self.table
            .decide(decision)
            .map_err(|_| DecideRefusal::RecoveryRequired)?;
        if let (Some(round), Some((amount, _))) = (self.round.as_mut(), stake) {
            round.bankroll = round.bankroll.saturating_sub(amount);
        }
        if let (Some(round), Some(turn)) = (self.round.as_mut(), turn) {
            match decision {
                Decision::Hit | Decision::Double => {
                    steps.extend(stage::drawn(&self.table, &round.ids, turn));
                }
                Decision::Split => {
                    round.ids.split(turn.0, turn.1);
                    steps.extend(stage::split(&self.table, &round.ids, turn));
                }
                Decision::Stand
                | Decision::Insure
                | Decision::DeclineInsurance
                | Decision::CashOut => {}
            }
        }
        self.conclude(&mut steps)
            .map_err(|_| DecideRefusal::RecoveryRequired)?;
        // A split's first `dealt` moves the parent's second card: not a draw (G7).
        let moves = usize::from(decision == Decision::Split);
        self.shoe.stage(&self.table, left, moves, false, &mut steps);
        let stage = if action.table_wide() {
            cadence::Stage::Insurance
        } else {
            cadence::Stage::Decision {
                hand: offer.target.clone().unwrap_or_default(),
                split: decision == Decision::Split,
                double: decision == Decision::Double,
            }
        };
        // The round keeps the rate it was committed at (seam Q96): a rate chosen mid-hand
        // applies from the next round.
        cadence::stamp(&mut steps, &mut self.felt, &stage, self.pace);
        Ok(steps)
    }

    fn previous_book(&self) -> PublicBook {
        book::public_book(&self.previous)
    }

    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        favourite::facts(book)
    }

    /// Normal and Turbo (BJ-11): the cadence table times both; Ultra needs Runs, which rounds
    /// that share a shoe never have.
    fn has_rate(&self, rate: Rate) -> bool {
        matches!(rate, Rate::Normal | Rate::Turbo)
    }

    /// BJ-13: each settled round's outcome reads as BJ-18's [`statistics::PublicRound`] (one
    /// that does not, such as a round whose hole card is unturned, is `foreign_outcome`, never
    /// a figure) and the figures are BJ-18's reducer's. The shell's drawer still counts by
    /// `spins`, so `spins` repeats `rounds` (CR-BJ4 §3 asks for a game-neutral count).
    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        let foreign = |reason: String| Refusal::new("foreign_outcome", reason, None);
        let rounds: Vec<statistics::PublicRound> = history
            .iter()
            .map(|outcome| serde_json::from_value(outcome.clone()))
            .collect::<Result<_, _>>()
            .map_err(|error| foreign(error.to_string()))?;
        let figures = statistics::statistics(&rounds);
        let mut value =
            serde_json::to_value(&figures).map_err(|error| foreign(error.to_string()))?;
        value["spins"] = json!(figures.rounds);
        Ok(value)
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximum_book_and_undo_storage_scale_with_runs_instead_of_chip_count() {
        let mut game = Blackjack::new(Rc::default());
        game.spendable = 3_000_000;
        game.chip = CHIPS[0];
        let mut chips = 0;
        for seat in 0..SEATS {
            for bet in Bet::ALL {
                let count = u32::try_from(bet.maximum() / CHIPS[0])
                    .unwrap_or_else(|_| unreachable!("bounded native maximum"));
                chips += count;
                game.edit(&GameCommand::Place {
                    target: roster::target_id(seat, bet),
                    chips: count,
                })
                .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
            }
        }
        assert_eq!(chips, 60_000);
        assert_eq!(book::total(&game.list), 3_000_000);
        assert_eq!(game.list.len(), 15, "one counted run per target");

        // The native table snapshots each placement: one undo must remove the entire
        // last run, proving replay placed its aggregate rather than each chip.
        let mut native = game
            .staked(&game.list)
            .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        native
            .undo()
            .unwrap_or_else(|error| unreachable!("{error}"));
        assert_eq!(native.active(), 3_000_000 - Bet::TwentyOneThree.maximum());

        // A hostile count is still refused by the native target limit before adoption.
        let depth = game.undo.len();
        let refused = game.edit(&GameCommand::Place {
            target: "hand-1.main".into(),
            chips: 60_000,
        });
        assert_eq!(
            refused.err().map(|refusal| refusal.rule),
            Some("target_limit".into())
        );
        assert_eq!(game.undo.len(), depth);
        assert_eq!(book::total(&game.list), 3_000_000);

        // Repeated edits retain at most 128 compressed books, independent of 60,000 chips.
        for _ in 0..UNDO_DEPTH {
            game.edit(&GameCommand::Remove {
                target: "hand-1.main".into(),
            })
            .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        }
        assert_eq!(game.undo.len(), UNDO_DEPTH);
        assert_eq!(
            game.undo.iter().map(Vec::len).sum::<usize>(),
            UNDO_DEPTH * 15
        );
        for _ in 0..UNDO_DEPTH {
            game.edit(&GameCommand::Undo)
                .unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
        }
        assert!(game.undo.is_empty());
        assert_eq!(book::total(&game.list), 3_000_000);
        assert_eq!(game.list.len(), 15);
    }
}
