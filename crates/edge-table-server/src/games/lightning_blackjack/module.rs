//! Leyden Twenty-One behind the game module seam: wiring only, one line per concern (grill
//! log Q88). The book is [`book`], the carry read [`carry`], the betting state [`state`], the
//! refusals [`refusals`](super::refusals), the roster [`roster`] and the table geometry
//! [`geometry`](super::geometry). The seat,
//! the deal, decisions and settlement are the walking skeleton in [`round`].
use super::{
    book::{self, Book, Lowered},
    carry::{self, CarryLedger, Keeper, NoCarry},
    offers::Action,
    refusals::{BookRefusal, RoundRefusal},
    roster,
    round::{self, Round},
    state, statistics,
};
use crate::{
    decide::{DecideRefusal, Offer},
    favourites::BookFacts,
    game::{Draws, Edit, GameCommand, GameModule, OpenContext, TargetQuote},
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{Step, TableSeat},
};
use craps_terminal::blackjack::economy::{Boost, Variant};
use craps_terminal::blackjack::rules::{Bet, Table};
use craps_terminal::economy::{
    quote::{types::QuoteRequest, validate::ValidateBook},
    run_draw::NativeRound,
};
use craps_terminal::lightning_blackjack::rules::{Lightning, CHIPS};
use serde::Serialize;
use serde_json::{json, Value};
use std::{cell::RefCell, fmt, rc::Rc};

/// What one identity's tables retain across table switches: the last table's [`Kept`], and
/// the module's `expired` notices for the statistics drawer (LJ-11), which outlive any table.
#[derive(Default)]
pub struct Retained {
    pub kept: Option<Kept>,
    pub notices: statistics::Notices,
}

/// One identity's [`Retained`], shared by every table the registry builds for it.
pub type Lineage = Rc<RefCell<Retained>>;

/// What a table leaves its identity's next table of this game: its shoe and offer cursor,
/// and a payout its last hand still owes (the seat keeps the payable itself; the table keeps
/// which book is its own and the charge that awaits it, so a reopened table neither names
/// its own book another session's nor drops the `carry_on_payable` notice).
pub struct Kept {
    pub table: Table,
    pub lightning: Lightning,
    pub owing: Option<Owing>,
    /// The carry the table showed and where the journal ended then, so a charge forfeited or
    /// redeemed while the player was at another game is told once on return (Codex df9c20c0
    /// B2).
    pub keeper: Keeper,
    /// A recovered payout this table settled but did not publish yet: the next table
    /// publishes it at its next reply (Codex 6514a211 B5).
    pub unpublished: bool,
}

/// A payout this table's last hand owes: its book, and the charge it earned, if any.
#[derive(Clone, Copy, Debug)]
pub struct Owing {
    pub book: craps_terminal::economy::units::BookId,
    pub awaiting: Option<(u8, i64)>,
    /// The hand, as the lineage's hands played after it (statistics: the kept charge's hand).
    pub hand: u64,
}

/// The game's ID on every surface.
pub const GAME: &str = "lightning-blackjack";

/// The table's name on screen (ADR 0008's working title for this run).
pub const NAME: &str = "Leyden Twenty-One";

/// The one roster target (ADR 0001).
pub const MAIN: &str = "hand-1.main";

/// The live table's configuration, as the terminal's `App` sets it (F2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Configuration {
    pub max_hands: usize,
    pub double_after_split: bool,
    pub reshuffle_every_round: bool,
}

/// What the hover tooltip and `quote("hand-1.main")` add to the shared target quote: the
/// payout line, the cost of the Main with its fee and the cover now (grill log Q99). The live
/// maximum is the economy's, known once a quote has been projected (Q137).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TargetFacts {
    pub id: String,
    pub name: String,
    pub payout_line: String,
    pub stake: i64,
    pub chip: i64,
    pub limit: i64,
    pub live_maximum: Option<i64>,
    pub fee: i64,
    pub cost: i64,
    pub cover: i64,
    pub covered: i64,
}

/// One Leyden Twenty-One table.
pub struct LeydenTable {
    pub(super) table: Table,
    pub(super) lightning: Lightning,
    pub(super) book: Book,
    ledger: Box<dyn CarryLedger>,
    /// The account's carry as the table last read and showed it (ADR 0002).
    pub(super) keeper: Keeper,
    /// The selection's lowerings at the last change, oldest first (F16).
    lowered: Vec<Lowered>,
    /// Whether `lowered` arose outside a reply (an account movement or a hand's end) and no
    /// `chip_selected` has carried it yet: the next reply reports it (LJ-16).
    unreported_lowering: bool,
    /// The book's balance after an account movement, reported at the head of the next reply:
    /// the seam's `credited` emits nothing, and the movement's own event folds the Main alone
    /// (LJ-16; seam request R9 moves it into the movement's response).
    pub(super) unreported_book: Option<EventBody>,
    rules: Box<dyn ValidateBook>,
    pub(super) seat: Option<TableSeat>,
    pub(super) round: Option<Round>,
    /// This table's last hand, when its payout became a payable the ledger has not settled.
    pub(super) owed: Option<craps_terminal::economy::units::BookId>,
    /// The last hand's settled outcome while its cards still lie on the table (until the next
    /// deal or opening): the between-hands `game_state` carries it as `resting`, so a reloaded
    /// page restores the hands' totals and result words from it (LJ-22).
    pub(super) resting: Option<Value>,
    /// The owed hand, as the lineage's hands played after it.
    pub(super) owed_hand: u64,
    /// This table's owed payout settled but its settlement is not public yet: the next reply
    /// publishes it, unless the shared core's commit recovery does first (LJ-23).
    unpublished: bool,
    lineage: Lineage,
}

impl LeydenTable {
    /// A table whose shoe and offer draw come from `seed`, not yet seated at a ledger.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self::with_ledger(seed, Box::new(NoCarry))
    }

    /// A table that reads the account's carry from `ledger`.
    #[must_use]
    pub fn with_ledger(seed: u64, ledger: Box<dyn CarryLedger>) -> Self {
        let (table, lightning) = book::configured(seed);
        Self {
            table,
            lightning,
            book: Book::new(0),
            ledger,
            keeper: Keeper::default(),
            lowered: Vec::new(),
            unreported_lowering: false,
            unreported_book: None,
            rules: Box::new(Variant::Lightning(Boost::default()).rules()),
            seat: None,
            round: None,
            owed: None,
            resting: None,
            owed_hand: 0,
            unpublished: false,
            lineage: Rc::default(),
        }
    }

    /// One hand's outcome was published (the statistics window's clock); returns the hand,
    /// as the hands played after it.
    pub(super) fn played(&self) -> u64 {
        let mut retained = self.lineage.borrow_mut();
        retained.notices.hands_played += 1;
        retained.notices.hands_played
    }

    /// The ledger booked a charge of `multiplier` that hand `hand` earned (statistics), once:
    /// a hand earns at most one charge, and whichever request recovers its payout records it
    /// (LJ-28).
    pub(super) fn kept(&self, hand: u64, multiplier: u8) {
        let kept = &mut self.lineage.borrow_mut().notices.kept;
        if !kept.iter().any(|(earned, _)| *earned == hand) {
            kept.push((hand, multiplier));
        }
    }

    pub(super) fn on_lineage(lineage: Lineage) -> Self {
        let mut table = Self::new(0);
        table.lineage = lineage;
        table
    }

    /// The live table's configuration fields.
    #[must_use]
    pub fn configuration(&self) -> Configuration {
        Configuration {
            max_hands: self.table.max_hands,
            double_after_split: self.table.double_after_split,
            reshuffle_every_round: self.table.reshuffle_every_round,
        }
    }

    /// `game_state` now (ADR 0001, betting part), as JSON.
    #[must_use]
    pub fn game_state(&self) -> Value {
        if let Some(round) = &self.round {
            return round::game_state(&self.table, &self.lightning, round, true, json!({}));
        }
        let mut value = serde_json::to_value(state::betting(
            &self.book,
            self.keeper.held(),
            &self.lowered,
            self.keeper.notice(),
        ))
        .unwrap_or(Value::Null);
        value["offer"] = Value::Null;
        value["consumed"] = Value::Null;
        value["resting"] = self.resting.clone().unwrap_or(Value::Null);
        value
    }

    /// The target quote's table-side facts.
    ///
    /// # Errors
    /// The target is not this table's.
    pub fn target_facts(&self, target: &str) -> Result<TargetFacts, Refusal> {
        Self::target(target)?;
        let multiplier = self.keeper.held().map(|carry| carry.multiplier);
        let payout_line = match multiplier {
            Some(m) => format!("1:1 · natural 3:2 · covered part ×{m}"),
            None => "1:1 · natural 3:2".into(),
        };
        Ok(TargetFacts {
            id: MAIN.into(),
            name: "Main".into(),
            payout_line,
            stake: self.book.main(),
            chip: self.book.chip(),
            limit: book::MAXIMUM,
            live_maximum: None,
            fee: self.book.fee(),
            cost: self.book.main() + self.book.fee(),
            cover: self.book.limit(),
            covered: self.book.qualified(),
        })
    }

    /// The ledger accepted the committed book (LJ-02's seat calls this): it becomes the Main
    /// rebet repeats, and bets stay closed until the hand is credited.
    pub fn accepted(&mut self) {
        self.book.accept();
    }

    /// The hand is over (LJ-02's round calls this before the credit): bets reopen on an empty
    /// book, and the carry is read again (ADR 0002, G15).
    pub fn finished(&mut self) {
        let lowered = self.book.finish();
        self.lowered_outside_reply(lowered);
        self.sync_carry();
    }

    /// A lowering outside a reply joins those not yet reported, in order; the next reply's
    /// `chip_selected` carries them.
    fn lowered_outside_reply(&mut self, lowered: Option<Lowered>) {
        if !self.unreported_lowering {
            self.lowered.clear();
        }
        if let Some(lowered) = lowered {
            self.lowered.push(lowered);
            self.unreported_lowering = true;
        }
    }

    /// Where the table reads the account's carry: its seat's wallet, or the ledger it was
    /// built with before it is seated.
    pub(super) fn carry_ledger(&self) -> &dyn CarryLedger {
        self.seat.as_ref().map_or(self.ledger.as_ref(), |seat| {
            seat.wallet() as &dyn CarryLedger
        })
    }

    /// Reads the account's carry after the ledger's clock catches up, and writes the local
    /// copy from it (ADR 0002; the terminal's sync, `src/lightning_blackjack/app.rs:366-390`),
    /// between hands only (never while deciding, `app.rs:373-375`).
    pub(super) fn sync_carry(&mut self) {
        if self.book.phase() == book::Phase::Open {
            self.read_carry();
        }
    }

    /// [`Self::sync_carry`]'s read, whatever the book's phase: also at DEAL, immediately
    /// before the commit's quote request is built (ADR 0002).
    pub(super) fn read_carry(&mut self) {
        // A payout still owed shows as its awaiting charge; a DEAL refuses it `payable_owed`.
        let _ = self.settle_owed();
        let mut keeper = std::mem::take(&mut self.keeper);
        // A forfeit is counted when its notice is published ([`Self::tell`]), not here: a
        // refused edit publishes nothing (Codex 463d3036 B1).
        let _ = keeper.read(self.carry_ledger());
        self.keeper = keeper;
        let (multiplier, limit) = self
            .keeper
            .held()
            .map_or((1, 0), |carry| (carry.multiplier, carry.limit));
        self.book.observe_cover(limit);
        self.lightning.carried_multiplier = multiplier;
        self.lightning.eligible_limit = limit;
        self.write_book();
    }

    /// The betting state carrying the keeper's carry and notice has been published: an
    /// `expired` notice it told counts once, stamped with the hands played (statistics).
    pub(super) fn tell(&mut self) {
        if self.keeper.told() == Some(carry::CarryNotice::Expired) {
            let mut retained = self.lineage.borrow_mut();
            let at = retained.notices.hands_played;
            retained.notices.expired.push(at);
        }
    }

    /// The local `Lightning` holds the book's fee and covered part, as `App::place` leaves
    /// them (`app.rs:160-165`).
    pub(super) fn write_book(&mut self) {
        self.lightning.pending_fee = self.book.fee();
        self.lightning.allocated_lightning = self.book.qualified();
    }

    fn target(id: &str) -> Result<(), Refusal> {
        if id == MAIN {
            Ok(())
        } else {
            Err(BookRefusal::NotAtThisTable.into())
        }
    }

    /// The Main of a favourite or public book.
    fn main_of(book: &PublicBook) -> Result<i64, Refusal> {
        book.keys().try_for_each(|id| Self::target(id))?;
        Ok(book.get(MAIN).copied().unwrap_or(0))
    }

    fn public_book(&self) -> PublicBook {
        match self.book.main() {
            0 => PublicBook::new(),
            main => PublicBook::from([(MAIN.to_owned(), main)]),
        }
    }

    fn book_changed(&self, command: &str) -> EventBody {
        EventBody::BookChanged {
            command: command.into(),
            book: self.public_book(),
            locked: std::collections::BTreeSet::new(),
            total_bet: self.book.main(),
            balance: self
                .seat
                .as_ref()
                .filter(|_| self.round.is_some())
                .map_or_else(|| self.book.balance(), TableSeat::available),
            reveal_at: None,
        }
    }

    /// The reply to an accepted edit: its events (a lowered selection is reported beside the
    /// book) and the game state as the reply's detail, until the seam's `game_state` step
    /// carries it (S2). A lowering an account movement left unreported is merged in front of the edit's own,
    /// and the reply opens with the movement's unreported book (LJ-16).
    fn reply(&mut self, mut events: Vec<EventBody>, lowered: Option<Lowered>) -> Edit {
        if !std::mem::take(&mut self.unreported_lowering) {
            self.lowered.clear();
        }
        self.lowered.extend(lowered);
        self.write_book();
        if let Some(book) = self.unreported_book.take() {
            events.insert(0, book);
        }
        let reported = events
            .iter()
            .any(|event| matches!(event, EventBody::ChipSelected { .. }));
        if !self.lowered.is_empty() && !reported {
            events.push(EventBody::ChipSelected {
                chip: self.book.chip(),
            });
        }
        let state = if self.round.is_some() {
            self.in_hand_state(true)
        } else {
            self.game_state()
        };
        self.tell();
        // Standalone LJ-01 callers keep their edit shape; seated transports share the state.
        if self.seat.is_some() {
            events.push(EventBody::GameState {
                state: state.clone(),
                reveal_at: None,
            });
        }
        let mut detail = json!({ "state": state });
        if let Some(lowered) = state::LoweredChip::new(&self.lowered, self.book.chip()) {
            detail["chip"] = json!(lowered);
        }
        Edit { events, detail }
    }

    /// The quote request for `placements` on a scratch table: the Main as one leg, the held
    /// carry as the table state (`Variant::Lightning(boost).request`, grill log Q100). The
    /// boost names no offer: the hand's offer is drawn at DEAL and never quoted (ADR 0003).
    fn request(&self, placements: &[i64]) -> Result<QuoteRequest, Refusal> {
        Self::request_under(placements, self.keeper.held())
    }

    /// [`Self::request`] under `held`, the carry the request is priced with.
    fn request_under(
        placements: &[i64],
        held: Option<carry::HeldCarry>,
    ) -> Result<QuoteRequest, Refusal> {
        let (mut table, _) = book::configured(0);
        table.balance = i64::MAX / 4;
        for chip in placements {
            table
                .place(0, Bet::Main, *chip)
                .map_err(|_| Refusal::from(BookRefusal::Unnamed))?;
        }
        let main = table.seats[0].stakes[Bet::Main.index()];
        let limit = held.map_or(0, |carry| carry.limit);
        let boost = Boost {
            eligible: carry::covered(main, limit),
            stake: main,
            multiplier: held.map_or(1, |carry| carry.multiplier),
            limit,
            offer: [0; 6],
        };
        Ok(Variant::Lightning(boost).request(&table))
    }

    /// Refuses a book redeeming a kept charge the economy's model cannot price, before any
    /// quote is asked for it (F24); the charge itself is kept and shown as the ledger holds it.
    ///
    /// # Errors
    /// [`RoundRefusal::UnpricedCarry`].
    pub(super) fn priceable(&self) -> Result<(), RoundRefusal> {
        match self.keeper.held() {
            Some(held) if !self.carry_ledger().prices(held.multiplier) => {
                Err(RoundRefusal::UnpricedCarry)
            }
            _ => Ok(()),
        }
    }

    /// This table's own open book: the hand in play, or its last whose payout is owed.
    pub(super) fn own_book(&self) -> Option<craps_terminal::economy::units::BookId> {
        self.round.as_ref().map(|round| round.book).or(self.owed)
    }

    /// Settles every payout the seat's identity owes, if the ledger can now (the seat's
    /// payable rule, as early as the next request): the charge this table's hand earned is
    /// booked with it. Run whenever seated, whatever this table remembers, so an owed book is
    /// never mistaken for another session's hand.
    ///
    /// # Errors
    /// A payout is still owed.
    pub(super) fn settle_owed(&mut self) -> Result<(), Refusal> {
        self.owed_settles()?;
        if self.owed.take().is_some() {
            // The payout reached the wallet: the table spends what the wallet holds now
            // (Codex 518956ab B1), and the next reply publishes the settlement.
            self.unpublished = true;
            if let Some(available) = self.seat.as_ref().map(TableSeat::available) {
                let lowered = self.book.observe_spendable(available);
                self.lowered_outside_reply(lowered);
            }
        }
        Ok(())
    }

    /// [`Self::settle_owed`]'s ledger half, which needs no write access to the table: every
    /// payout the seat's identity owes settles now, or `payable_owed` in the table's words.
    ///
    /// # Errors
    /// A payout is still owed.
    fn owed_settles(&self) -> Result<(), Refusal> {
        self.seat
            .as_ref()
            .map_or(Ok(()), TableSeat::settle_owed)
            .map_err(|_| Refusal::from(RoundRefusal::PayableOwed))?;
        // The payout booked the charge its hand earned: the statistics count it from this
        // very request, whichever recovered it (a quote, a seen-quote DEAL, an edit, open or
        // the statistics read itself; LJ-28).
        if self.owed.is_some() {
            if let Some((multiplier, _)) = self.keeper.awaiting() {
                self.kept(self.owed_hand, multiplier);
            }
        }
        Ok(())
    }

    /// The public form of this table's recovered payout, once (LJ-23): its `settled` and
    /// `credited` under the hand's own intent, as the shared core's commit recovery publishes
    /// them (`server.rs` `recover_payables`; seam request R11 moves this into every dispatch).
    /// A credit clears the public book, so the book is shown again with the current balance.
    fn publish_recovered(&mut self) -> Vec<EventBody> {
        if !std::mem::take(&mut self.unpublished) {
            return Vec::new();
        }
        let Some(seat) = self.seat.as_ref() else {
            return Vec::new();
        };
        let mut events = Vec::new();
        for recovered in seat.take_recovered() {
            events.push(EventBody::Settled {
                intent: recovered.intent,
                book_id: Some(recovered.book),
                gross: recovered.gross,
                paid_now: recovered.payout.paid_now.0,
                queued: recovered.payout.queued.0,
                net: recovered.gross - recovered.stake,
                reveal_at: None,
            });
            events.push(EventBody::Credited {
                intent: recovered.intent,
                balance: recovered.available,
                reveal_at: None,
            });
        }
        if !events.is_empty() {
            // The receipt's balance is the wallet's when the payout settled; a movement or
            // the other session's hand may have changed it since. The current book and
            // balance follow, an empty book's too (Codex def2bade B2; the core's own copy is
            // seam request R14).
            if let Some(available) = self.seat.as_ref().map(TableSeat::available) {
                let lowered = self.book.observe_spendable(available);
                self.lowered_outside_reply(lowered);
            }
            events.push(self.book_changed("carry"));
        }
        events
    }

    /// The book and balance a DEAL whose shared-core recovery left a book unreported
    /// publishes first: this table's state before the commit plays, the staged Main on the
    /// book and the wallet's balance now less Main and fee. `None` when no recovery ran.
    fn recovery_correction(&mut self) -> Option<Step> {
        self.unreported_book.as_ref()?;
        if let Some(available) = self.seat.as_ref().map(TableSeat::available) {
            let lowered = self.book.observe_spendable(available);
            self.lowered_outside_reply(lowered);
        }
        match self.book_changed("carry") {
            EventBody::BookChanged {
                book,
                locked,
                total_bet,
                balance,
                ..
            } => Some(Step::Carried {
                book,
                locked,
                total_bet,
                balance,
                offset_ms: None,
            }),
            _ => None,
        }
    }

    /// Deals the committed hand on `cadence`, the rate it was committed at.
    fn play_at(&mut self, cadence: super::cadence::Cadence) -> Result<Vec<Step>, Refusal> {
        // The shared core's commit recovery ran at this DEAL (its `credited` left a book
        // unreported): its `book_changed` reserved the stake alone (seam request R13) at the
        // balance cached when the payout settled (R14). The correction is this table's
        // pre-commit state, the staged Main on the book and the wallet's balance now less Main
        // and fee, published ahead of the new hand's own events, so a hand that settles at
        // once (an opening natural) publishes its final book and balance only after its
        // acceptance (Codex 6514a211 B4, bcdadf9c B1). Every rate's DEAL comes here.
        let Some(correction) = self.recovery_correction() else {
            return self.play_hand(cadence);
        };
        let mut steps = match self.play_hand(cadence) {
            Ok(steps) => steps,
            // A hand that cannot be played still publishes the correction, with the betting
            // state and the refusal (Codex bcdadf9c B2).
            Err(fault) => self.refused_showing_fault(fault),
        };
        // Taken once it is emitted, in either form.
        self.unreported_book = None;
        steps.insert(0, correction);
        Ok(steps)
    }

    pub(super) fn placements(&self) -> Vec<i64> {
        self.book.spot().iter().map(|chip| chip.value).collect()
    }
}

impl GameModule for LeydenTable {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        let OpenContext {
            spendable,
            backend,
            unit,
            mut seat,
        } = context;
        if let Some(active) = seat.as_mut() {
            let kept = self.lineage.borrow_mut().kept.take();
            let owing = kept.as_ref().and_then(|kept| kept.owing);
            (self.table, self.lightning, self.keeper, self.unpublished) = kept.map_or_else(
                || {
                    let (table, lightning) = book::configured(active.chance().next_seed());
                    (table, lightning, Keeper::default(), false)
                },
                |kept| (kept.table, kept.lightning, kept.keeper, kept.unpublished),
            );
            if let Some(owing) = owing {
                self.owed = Some(owing.book);
                self.owed_hand = owing.hand;
                if let Some((multiplier, limit)) = owing.awaiting {
                    self.keeper.await_payable(multiplier, limit);
                }
            }
        }
        self.seat = seat;
        self.round = None;
        // An opening clears the snapshot's cards: nothing rests on the new table.
        self.resting = None;
        self.book = Book::new(spendable);
        self.sync_carry();
        self.lowered.clear();
        self.unreported_lowering = false;
        self.unreported_book = None;
        // The shared core read `spendable` before this table settled a payout its last hand
        // owed (`server.rs` open; seam request R11): a seat's wallet is read again after it.
        let spendable = self.seat.as_ref().map_or(spendable, TableSeat::available);
        let lowered = self.book.observe_spendable(spendable);
        self.lowered_outside_reply(lowered);
        self.write_book();
        TableInfo {
            game: GAME.into(),
            name: NAME.into(),
            backend,
            unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: book::MINIMUM,
                table_limit: book::MAXIMUM,
            },
            roster: RosterSummary {
                artifact: roster::FILE.into(),
                schema: roster::SCHEMA,
                targets: 1,
            },
            // The Normal cadence (LJ-07). `TableInfo` has no typed fee or model fields, so they
            // ride here beside the roster artifact.
            cadence: super::cadence::table(
                &json!(roster::artifact().targets[0].fee_rate),
                craps_terminal::lightning_blackjack::rules::MODEL_ID,
            ),
            actions: Action::table_actions(),
            runs: None,
        }
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn opening(&mut self) -> Vec<Step> {
        let state = self.game_state();
        self.tell();
        vec![Step::GameState {
            state,
            offset_ms: None,
        }]
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.play_at(super::cadence::NORMAL)
    }

    /// The hand plays at the rate it is committed at, through every decision stage (seam
    /// request R4 not adopted: a rate chosen mid-hand applies from the next hand, LJ-09).
    fn play_round(&mut self, _intent: u64, rate: Rate) -> Result<Vec<Step>, Refusal> {
        self.play_at(super::cadence::of(rate))
    }

    fn has_rate(&self, rate: Rate) -> bool {
        super::cadence::has(rate)
    }

    fn decide(&mut self, offer: &Offer) -> Result<Vec<Step>, DecideRefusal> {
        self.decide_hand(offer)
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        self.sync_carry();
        let (name, outcome) = match command {
            GameCommand::SelectChip { value } => {
                let lowered = self.book.select(*value)?;
                let chip = self.book.chip();
                let mut events = self.publish_recovered();
                events.push(EventBody::ChipSelected { chip });
                return Ok(self.reply(events, lowered));
            }
            GameCommand::Place { target, chips } => {
                Self::target(target)?;
                ("place", self.book.place(*chips))
            }
            GameCommand::Remove { target } => {
                Self::target(target)?;
                ("remove", self.book.remove())
            }
            GameCommand::Undo => ("undo", self.book.undo()),
            GameCommand::Clear => ("clear", self.book.clear()),
            GameCommand::Double => ("double", self.book.double()),
            GameCommand::Rebet => ("rebet", self.book.rebet()),
            GameCommand::PlaceFavourite { book } => {
                let main = Self::main_of(book)?;
                ("place_favourite", self.book.place_amount(main))
            }
            GameCommand::PlaceNeighbours { .. } => {
                return Err(BookRefusal::NotAtThisTable.into());
            }
        };
        let lowered = outcome?;
        let mut events: Vec<EventBody> = self
            .publish_recovered()
            .into_iter()
            .filter(|event| !matches!(event, EventBody::BookChanged { .. }))
            .collect();
        events.push(self.book_changed(name));
        Ok(self.reply(events, lowered))
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let facts = self.target_facts(target)?;
        self.priceable()?;
        let balance = self.book.balance();
        // What the Main can still take: its own limit, or what the balance pays with the fee,
        // in whole chips of the smallest denomination.
        let by_balance = (balance / 2) / book::MINIMUM * book::MINIMUM;
        let by_limit = book::MAXIMUM - facts.stake;
        let (room, room_rule) = if by_balance < by_limit {
            (by_balance, "insufficient_balance")
        } else {
            (by_limit, "target_limit")
        };
        let mut with_chip = self.placements();
        with_chip.push(facts.chip);
        let mut probe = self.book.clone();
        let added = probe
            .place(1)
            .map_err(Refusal::from)
            .and_then(|_| self.request(&with_chip));
        Ok(TargetQuote {
            id: facts.id,
            name: facts.name,
            payout: 1,
            payout_line: Some(facts.payout_line),
            stake: facts.stake,
            chip: facts.chip,
            limit: facts.limit,
            room: room.max(0),
            room_rule,
            alone: self.request(&[facts.chip])?,
            added,
        })
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        if self.book.main() == 0 {
            return Err(BookRefusal::EmptyBook.into());
        }
        // This table's last payout is settled first, at this very request (Codex 518956ab B3);
        // `payable_owed` only while the ledger still cannot settle it.
        if self.owed.is_some() {
            self.owed_settles()?;
        }
        // The Main is priced under the carry the player was last shown: a charge the
        // recovery booked since is shown first, and the DEAL refuses `carry_changed` until it
        // is (Codex 4272183c B1, 265adc78 B1).
        let held = self.keeper.published();
        // No book of the account can be admitted while another session's hand is open.
        if self.seat.is_some() && self.carry_ledger().open_round(self.own_book()).is_some() {
            return Err(RoundRefusal::RoundElsewhere.into());
        }
        // As [`Self::priceable`], of the carry the request is priced with.
        if held.is_some_and(|held| !self.carry_ledger().prices(held.multiplier)) {
            return Err(RoundRefusal::UnpricedCarry.into());
        }
        Self::request_under(&self.placements(), held)
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        // A payout still owed refuses the DEAL in the table's words before its book commits
        // (the shared core's own recovery refusal names the seat's ledger error).
        self.owed_settles()?;
        // The carry is read again at play, against the one the book was shown under (Q58).
        self.book.commit()?;
        Ok(self.public_book())
    }

    fn release(&mut self) {
        self.book.release();
    }

    fn outcome(&mut self, _outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(Refusal::new(
            "table_unavailable",
            "This table deals its own cards; its hands arrive with the seat",
            None,
        ))
    }

    /// A deposit, a withdrawal or a hand's credit changed what the identity can spend: the
    /// balance and the chip rail follow it; a selection that no longer fits is lowered (F16).
    fn credited(&mut self, available: i64) {
        let lowered = self.book.observe_spendable(available);
        self.lowered_outside_reply(lowered);
        self.sync_carry();
        self.unreported_book = Some(self.book_changed("credited"));
    }

    fn after_movement(&mut self) -> Vec<EventBody> {
        // A payout a quote recovered is public at the next reply of any kind (Codex def2bade
        // B1), its credit followed by the movement's current book and balance.
        let mut events: Vec<EventBody> = self
            .publish_recovered()
            .into_iter()
            .filter(|event| !matches!(event, EventBody::BookChanged { .. }))
            .collect();
        events.extend(self.unreported_book.take());
        if self.unreported_lowering {
            self.unreported_lowering = false;
            events.push(EventBody::ChipSelected {
                chip: self.book.chip(),
            });
        }
        events.extend(self.movement_steps());
        events
    }

    fn reserved(&self) -> Option<i64> {
        Some(if self.round.is_some() {
            0
        } else {
            self.book.main() + self.book.fee()
        })
    }

    fn statistics(&self, history: &[Value]) -> Result<Value, Refusal> {
        // A payout the ledger can settle now is settled before the figures are read, its
        // charge counted (LJ-28); one still owed is simply not kept yet.
        if self.owed.is_some() {
            let _ = self.owed_settles();
        }
        Ok(statistics::of(history, &self.lineage.borrow().notices))
    }

    fn previous_book(&self) -> PublicBook {
        match self.book.previous().iter().sum::<i64>() {
            0 => PublicBook::new(),
            main => PublicBook::from([(MAIN.to_owned(), main)]),
        }
    }

    fn describe_book(&self, book: &PublicBook) -> Result<BookFacts, Refusal> {
        let main = Self::main_of(book)?;
        Ok(BookFacts {
            chips: u32::try_from(book::fewest_chip_count(main)).unwrap_or(u32::MAX),
            // The one target the book covers, by its printed name (the drawer's middle fact).
            numbers: vec!["Main".into()],
        })
    }
}

// Neither the shoe, the pending offer, Lightning nor Boost may enter a pre-acceptance log.
impl fmt::Debug for LeydenTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LeydenTable")
            .field("main", &self.book.main())
            .field("in_round", &self.round.is_some())
            .finish_non_exhaustive()
    }
}

impl Drop for LeydenTable {
    fn drop(&mut self) {
        if self.seat.is_some() {
            let (empty_table, empty_lightning) = book::configured(0);
            let table = std::mem::replace(&mut self.table, empty_table);
            let lightning = std::mem::replace(&mut self.lightning, empty_lightning);
            let owing = self.owed.map(|book| Owing {
                book,
                awaiting: self.keeper.awaiting(),
                hand: self.owed_hand,
            });
            let keeper = std::mem::take(&mut self.keeper);
            self.lineage.borrow_mut().kept = Some(Kept {
                table,
                lightning,
                owing,
                keeper,
                unpublished: self.unpublished,
            });
        }
    }
}
