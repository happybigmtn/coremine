//! Craps' side of the adapter contract (ticket 21; ECONOMY §3.10 "Craps lifecycle" and
//! "Removable Craps bets", §11; decisions D28, D70, D103).
//!
//! - Each roll splits the layout into books of one horizon each (D70): one one-roll book (the
//!   propositions, the Field and every removable bet that is up and working), one book per
//!   new line contract and one per new odds attachment.
//! - A line contract and its odds are accepted once and stay locked until absorption. Every
//!   roll that leaves them open writes `contract_advanced`; the roll that resolves them
//!   settles and finalizes them.
//! - A removable bet (place, lay, hardway) is a fresh one-roll book on each roll it works
//!   (N = 1, D28). A roll that does not decide it settles its leg at gross = stake, so
//!   between rolls it is a reservation: taking it down writes nothing. Off rolls price
//!   nothing.
//! - While a contract is pending every book rides one draw key, so admission counts the
//!   pending contracts on each roll they ride (A3, A5, A6; D103).
use crate::{
    craps::{
        demo::{odds_ratio, Bet, DemoTable, Money, Wager, POINTS},
        view::{ResultKind, SettlementView},
    },
    economy::{
        adapter::{refusal_reason, Payable, PreviewError, TargetLimits, Wallet},
        journal::events::CrapsState,
        owner::{Commitment, EconomyError},
        quote::{
            registry::{CRAPS_LAY_ODDS, CRAPS_TAKE_ODDS},
            types::{GameId, Leg, Quote, QuoteRequest, TableState, Target},
        },
        units::{BookId, Cents, DrawKey},
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// The smallest stake and the chip step: 0.50 CHIP.
pub const STAKE_QUANTUM: Money = 50;

/// The wager-ledger family and instance of a roster target.
#[must_use]
pub fn wager(bet: Bet) -> (&'static str, Target) {
    let point = |n: u8| Target::number(n.into());
    match bet {
        Bet::Pass => ("Pass", Target::None),
        Bet::DontPass => ("DontPass", Target::None),
        Bet::Come => ("Come", Target::None),
        Bet::DontCome => ("DontCome", Target::None),
        Bet::Win(n) => ("Win", point(n)),
        Bet::Lose(n) => ("Lose", point(n)),
        Bet::Hard(n) => ("Hard", point(n)),
        Bet::Field => ("Field", Target::None),
        Bet::Seven => ("Seven", Target::None),
        Bet::Craps => ("Craps", Target::None),
        Bet::Two => ("Two", Target::None),
        Bet::Three => ("Three", Target::None),
        Bet::Twelve => ("Twelve", Target::None),
        Bet::Eleven => ("Eleven", Target::None),
        Bet::Ce => ("Ce", Target::None),
    }
}

/// The odds family and instance of an established contract: lay odds on the dark side,
/// take odds on the light side, the contract's own point as the instance.
fn odds_wager(contract: &Wager) -> Option<(&'static str, Target)> {
    let point = contract.point?;
    let family = if contract.bet.dark() {
        CRAPS_LAY_ODDS
    } else {
        CRAPS_TAKE_ODDS
    };
    Some((family, Target::number(point.into())))
}

/// The table's own settlement rules: the 0.50 step and minimum and each spot's maximum.
/// Odds are capped at their base stake by the table, so their book maximum is the largest
/// base limit. No table maximum over a whole book is captured.
#[must_use]
pub fn rules() -> TargetLimits<impl Fn(&str, Target) -> Option<Cents>> {
    TargetLimits {
        game: GameId::Craps,
        quantum: Cents(STAKE_QUANTUM),
        table_limit: Cents(Money::MAX),
        limit_of: |family: &str, target: Target| {
            if family == CRAPS_TAKE_ODDS || family == CRAPS_LAY_ODDS {
                let point = target.single_number()?;
                return POINTS
                    .iter()
                    .any(|p| u16::from(*p) == point)
                    .then_some(Cents(Bet::Pass.limit()));
            }
            Bet::all()
                .into_iter()
                .find(|bet| wager(*bet) == (family, target))
                .map(|bet| Cents(bet.limit()))
        },
    }
}

fn request(point: Option<u8>, legs: Vec<Leg>) -> QuoteRequest {
    QuoteRequest {
        game: GameId::Craps,
        legs,
        table: TableState::Craps { point },
    }
}

fn leg((family, target): (&str, Target), stake: Money) -> Leg {
    Leg::new(family, target, Cents(stake))
}

/// The request that prices `chip` on `bet` alone at the table's `point`: the tooltip's
/// "one chip here" book, built exactly as the roll's books are.
#[must_use]
pub fn bet_request(point: Option<u8>, bet: Bet, chip: Money) -> QuoteRequest {
    request(point, vec![leg(wager(bet), chip)])
}

/// The request that prices `chip` of odds behind `contract` at its point, or `None` while
/// the contract has no point to take odds on.
#[must_use]
pub fn odds_request(contract: &Wager, chip: Money) -> Option<QuoteRequest> {
    Some(request(
        contract.point,
        vec![leg(odds_wager(contract)?, chip)],
    ))
}

/// What a book of the roll covers on the layout.
#[derive(Clone, Debug)]
enum Part {
    /// The one-roll book: these wagers.
    OneRoll(Vec<u64>),
    /// A new line contract.
    Contract(u64),
    /// A new odds attachment on this contract.
    Odds(u64),
}

/// What a placement joins on the next roll: a wager (in the one-roll book, or as a new line
/// contract's book), or the odds behind the contract with this wager ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joins {
    Wager(u64),
    Odds(u64),
}

impl Part {
    /// Whether two plans' parts are the same book of the roll: the one-roll book, or one
    /// contract's or one odds attachment's book.
    fn same_book(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::OneRoll(_), Self::OneRoll(_)) => true,
            (Self::Contract(a), Self::Contract(b)) | (Self::Odds(a), Self::Odds(b)) => a == b,
            _ => false,
        }
    }

    fn carries(&self, joins: Joins) -> bool {
        match (self, joins) {
            (Self::OneRoll(ids), Joins::Wager(id)) => ids.contains(&id),
            (Self::Contract(own), Joins::Wager(id)) | (Self::Odds(own), Joins::Odds(id)) => {
                *own == id
            }
            _ => false,
        }
    }
}

/// An accepted book of the roll and what it covers.
type Book = (BookId, Part);
/// A refused book and why, for the status line.
type Refusal = (Part, String);

#[derive(Debug)]
struct Planned {
    part: Part,
    request: QuoteRequest,
}

/// An accepted contract on the layout: its book, its base stake and its odds book.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Held {
    pub(crate) book: BookId,
    pub(crate) stake: Money,
    pub(crate) odds: Option<(BookId, Money)>,
}

/// What one Space did at the economy.
#[derive(Debug)]
pub enum Roll {
    /// Every book was refused and no contract is pending, so nothing was drawn. The layout
    /// has lost only the removable bets whose re-admission was refused.
    Stopped { layout: DemoTable, note: String },
    /// The dice were drawn and every book of the roll is settled or advanced.
    Drawn(Box<Drawn>),
}

/// A drawn roll: the layout the dice fell on and the table after them.
#[derive(Debug)]
pub struct Drawn {
    /// The layout after refused books came down, before the dice.
    pub layout: DemoTable,
    pub dice: [u8; 2],
    /// The table after the roll, for the reveal to project.
    pub next: DemoTable,
    /// The balance view as it stood after acceptance, shown until the reveal.
    pub frozen: Money,
    /// Refusals and economy errors, for the status line.
    pub note: Option<String>,
}

/// A Craps table seated at the casino's wallet: its accepted contracts, the removable bets
/// that have worked a roll, and the draw key pending contracts ride.
#[derive(Debug)]
pub struct Seat {
    wallet: Wallet,
    pub(crate) held: BTreeMap<u64, Held>,
    pub(crate) riding: BTreeSet<u64>,
    pub(crate) draw: Option<DrawKey>,
    pub(crate) payables: Vec<Payable>,
}

impl Seat {
    /// Read access to this table's bound wallet.
    #[must_use]
    pub fn wallet(&self) -> &Wallet {
        &self.wallet
    }

    /// Tests the whole preview under the same draw as its outstanding contracts.
    /// # Errors
    /// Invalid quote or admission state.
    pub fn preflight(
        &self,
        quote: &Quote,
    ) -> Result<crate::economy::admission::Verdict, EconomyError> {
        if !self.held.is_empty() {
            if let Some(draw) = &self.draw {
                return self.wallet.preflight_at(quote, &rules(), draw);
            }
        }
        self.wallet.preflight(quote, &rules())
    }

    /// Reads a wager's live limit under this table's pending contract draw.
    /// # Errors
    /// Invalid wager or admission state.
    pub fn live_limit(
        &self,
        wager: &crate::economy::admission::Wager,
    ) -> Result<crate::economy::admission::LiveLimit, EconomyError> {
        if !self.held.is_empty() {
            if let Some(draw) = &self.draw {
                return self.wallet.live_limit_at(wager, &rules(), draw);
            }
        }
        self.wallet.live_limit(wager, &rules())
    }
    #[must_use]
    pub fn new(wallet: Wallet) -> Self {
        Self {
            wallet,
            held: BTreeMap::new(),
            riding: BTreeSet::new(),
            draw: None,
            payables: Vec::new(),
        }
    }

    /// The stake of the contracts and odds locked in open books on the layout.
    #[must_use]
    pub fn locked(&self) -> Money {
        self.held
            .values()
            .map(|held| held.stake + held.odds.map_or(0, |(_, odds)| odds))
            .sum()
    }

    /// The balance view: available CHIPS minus this table's reservations (everything on the
    /// layout that is not locked in an open book).
    #[must_use]
    pub fn view(&self, table: &DemoTable) -> Money {
        self.wallet.available().0 - (table.total() - self.locked())
    }

    /// Whether this wager is an accepted contract, locked until it resolves.
    #[must_use]
    pub fn is_locked(&self, id: u64) -> bool {
        self.held.contains_key(&id)
    }

    /// Whether this contract's odds are accepted, and so locked with it.
    #[must_use]
    pub fn odds_locked(&self, id: u64) -> bool {
        self.held.get(&id).is_some_and(|held| held.odds.is_some())
    }

    /// Quotes `bet` at `chip` on the current table state without committing it.
    ///
    /// # Errors
    ///
    /// The bet fails the table rules or cannot be priced.
    pub fn preview(&self, table: &DemoTable, bet: Bet, chip: Money) -> Result<Quote, PreviewError> {
        let request = request(table.point, vec![leg(wager(bet), chip)]);
        Ok(self.wallet.preview(&request, &rules())?)
    }

    /// Quotes only the highlighted odds increment at its contract's point.
    /// The cloned layout enforces the same balance and 1x rules as placement.
    ///
    /// # Errors
    /// The contract cannot take this increment or its odds cannot be priced.
    pub fn preview_odds(
        &self,
        table: &DemoTable,
        id: u64,
        chip: Money,
    ) -> Result<Quote, PreviewError> {
        use crate::economy::quote::{validate::InvalidBook, QuoteError};
        let invalid =
            |reason| PreviewError::Quote(QuoteError::InvalidBook(InvalidBook::Rule(reason)));
        let mut candidate = table.clone();
        candidate.odds(id, chip).map_err(invalid)?;
        let contract = candidate
            .wagers()
            .iter()
            .find(|contract| contract.id == id)
            .ok_or_else(|| invalid("No contract selected".into()))?;
        let odds = odds_wager(contract)
            .ok_or_else(|| invalid("Odds need an established line or come contract".into()))?;
        let request = request(contract.point, vec![leg(odds, chip)]);
        Ok(self.wallet.preview(&request, &rules())?)
    }

    /// Quotes every book the next roll would commit, without committing them.
    ///
    /// # Errors
    ///
    /// A book fails the table rules or cannot be priced.
    pub fn preview_books(&self, table: &DemoTable) -> Result<Vec<Quote>, PreviewError> {
        self.plan(table)
            .iter()
            .map(|book| Ok(self.wallet.preview(&book.request, &rules())?))
            .collect()
    }

    /// The first actual refusal from the roll's ordered D70 books, without committing.
    /// Earlier projected acceptances consume balance and exposure before later books.
    /// # Errors
    /// As the real submission, including pending boundary or invalid-quote failures.
    pub fn preflight_books(
        &self,
        table: &DemoTable,
    ) -> Result<Option<crate::economy::journal::events::Refused>, EconomyError> {
        let draw = self.pending_draw()?;
        self.wallet.economy().preflight_craps_sequence(
            self.wallet.account(),
            self.plan(table).into_iter().map(|planned| planned.request),
            &rules(),
            &draw,
        )
    }

    /// The book of the next roll on `table` that carries `joins`: the one-roll book holding
    /// that wager, its new contract's book, or the odds attachment's book. `None` when no
    /// book of the next roll carries it (an off bet, or a contract the ledger already holds).
    #[must_use]
    pub fn book_of(&self, table: &DemoTable, joins: Joins) -> Option<QuoteRequest> {
        self.plan(table)
            .into_iter()
            .find(|planned| planned.part.carries(joins))
            .map(|planned| planned.request)
    }

    /// Whether the next roll would admit what one placement adds, without committing: the
    /// refusal the roll on `after` (the layout with the placement) would give, that the roll
    /// on `before` (the layout without it) would not. The roll submits every book in order on
    /// the pending draw, a refused book taking nothing from the books after it; both plans
    /// are projected that way. The answer is the first refusal, in submission order, of the
    /// book that carries `joins` or of a book that only the placement gets refused (its
    /// exposure tipping a later book of the same roll). `None` when the roll would admit
    /// everything the placement adds.
    /// # Errors
    /// As the real submission, including pending boundary or invalid-quote failures.
    pub fn preflight_added(
        &self,
        before: &DemoTable,
        after: &DemoTable,
        joins: Joins,
    ) -> Result<Option<crate::economy::journal::events::Refused>, EconomyError> {
        let without = self.verdicts(before)?;
        for (part, verdict) in self.verdicts(after)? {
            let Some(refused) = verdict else { continue };
            let refused_anyway = without
                .iter()
                .any(|(other, verdict)| other.same_book(&part) && verdict.is_some());
            if part.carries(joins) || !refused_anyway {
                return Ok(Some(refused));
            }
        }
        Ok(None)
    }

    /// Each book of the next roll on `table` with the verdict its submission would get, in
    /// submission order on the pending draw, a refused book taking nothing from the later
    /// ones (as `commit` submits them).
    fn verdicts(
        &self,
        table: &DemoTable,
    ) -> Result<Vec<(Part, Option<crate::economy::journal::events::Refused>)>, EconomyError> {
        let draw = self.pending_draw()?;
        let economy = self.wallet.economy();
        let mut admitted: Vec<QuoteRequest> = Vec::new();
        let mut verdicts = Vec::new();
        for Planned { part, request } in self.plan(table) {
            let sequence = admitted.iter().cloned().chain([request.clone()]);
            let verdict = economy.preflight_craps_sequence(
                self.wallet.account(),
                sequence,
                &rules(),
                &draw,
            )?;
            if verdict.is_none() {
                admitted.push(request);
            }
            verdicts.push((part, verdict));
        }
        Ok(verdicts)
    }

    /// The quote requests of the books the next roll would submit, in submission order
    /// (D70), for a reader that quotes them (the Table Server's `quote`).
    #[must_use]
    pub fn next_books(&self, table: &DemoTable) -> Vec<QuoteRequest> {
        self.plan(table)
            .into_iter()
            .map(|planned| planned.request)
            .collect()
    }

    /// The books of the next roll (D70).
    fn plan(&self, table: &DemoTable) -> Vec<Planned> {
        let mut ids = Vec::new();
        let mut legs = Vec::new();
        let mut books = Vec::new();
        for w in table.wagers() {
            if w.bet.line() {
                books.extend(self.plan_contract(table, w));
            } else if !table.off(w.bet) {
                ids.push(w.id);
                legs.push(leg(wager(w.bet), w.stake));
            }
        }
        if !legs.is_empty() {
            let request = request(table.point, legs);
            books.insert(
                0,
                Planned {
                    part: Part::OneRoll(ids),
                    request,
                },
            );
        }
        books
    }

    /// A new contract's book, or a new odds attachment's book on an accepted contract.
    fn plan_contract(&self, table: &DemoTable, contract: &Wager) -> Option<Planned> {
        let Some(held) = self.held.get(&contract.id) else {
            return Some(Planned {
                part: Part::Contract(contract.id),
                request: request(table.point, vec![leg(wager(contract.bet), contract.stake)]),
            });
        };
        if held.odds.is_some() || contract.odds == 0 {
            return None;
        }
        Some(Planned {
            part: Part::Odds(contract.id),
            request: request(table.point, vec![leg(odds_wager(contract)?, contract.odds)]),
        })
    }

    /// The draw key of this roll: the pending contracts' key, or a fresh one.
    fn pending_draw(&self) -> Result<DrawKey, EconomyError> {
        if let (false, Some(key)) = (self.held.is_empty(), &self.draw) {
            return Ok(key.clone());
        }
        let next = self
            .wallet
            .economy()
            .journal()
            .head()
            .map_or(1, |(seq, _)| seq.0 + 1);
        Ok(DrawKey::new(format!("{}:draw:{next}", GameId::Craps))?)
    }

    /// Settles the books an earlier roll drew but could not settle; `None` when there were
    /// none, so the Space may roll.
    pub fn settle_payables(&mut self) -> Option<String> {
        if self.payables.is_empty() {
            return None;
        }
        let mut notes = Vec::new();
        let mut owed = Vec::new();
        for mut payable in std::mem::take(&mut self.payables) {
            match self.wallet.settle_payable(&payable) {
                Ok(payout) => notes.push(format!(
                    "Book {} settled · {} paid · {} queued",
                    payable.book.0, payout.paid_now, payout.queued
                )),
                Err(error) => {
                    payable.error = error;
                    notes.push(payable.text());
                    owed.push(payable);
                }
            }
        }
        self.payables = owed;
        Some(notes.join(" · "))
    }

    /// Whether a book is still owed after a failed settlement.
    #[must_use]
    pub fn owes(&self) -> bool {
        !self.payables.is_empty()
    }

    /// Computational explicit-dice adapter; native App rolls use owned durable intentions.
    /// # Errors
    /// Returned as a stopped roll when a typed native layout already owns this account.
    pub fn roll(&mut self, table: &DemoTable, dice: impl FnOnce() -> [u8; 2]) -> Roll {
        if self
            .wallet
            .economy()
            .state()
            .craps
            .contains_key(&self.wallet.account())
        {
            return Roll::Stopped {
                layout: table.clone(),
                note: "Use the owned native Craps roll".into(),
            };
        }
        let draw = match self.pending_draw() {
            Ok(draw) => draw,
            Err(error) => {
                return Roll::Stopped {
                    layout: table.clone(),
                    note: error.to_string(),
                }
            }
        };
        self.project_roll(table, dice, draw)
    }

    pub(crate) fn project_roll(
        &mut self,
        table: &DemoTable,
        dice: impl FnOnce() -> [u8; 2],
        draw: DrawKey,
    ) -> Roll {
        self.draw = Some(draw.clone());
        self.roll_at(table, dice, draw)
    }

    fn roll_at(
        &mut self,
        table: &DemoTable,
        dice: impl FnOnce() -> [u8; 2],
        draw: DrawKey,
    ) -> Roll {
        let plan = self.plan(table);
        let (accepted, refused) = self.commit(plan, &draw);
        let mut layout = table.clone();
        if accepted.is_empty() && self.held.is_empty() {
            if let Some(note) = self.take_down(&mut layout, &refused, true) {
                if layout.wagers().len() != table.wagers().len() {
                    // A stopped roll persists these removals without DemoTable::roll's
                    // normal history reset. Undo must not resurrect their retired IDs.
                    layout.clear_undo();
                }
                return Roll::Stopped { layout, note };
            }
        }
        let note = self.take_down(&mut layout, &refused, false);
        self.hold(&accepted, &layout);
        let frozen = self.view(&layout) + one_roll_stake(&accepted, &layout);
        let dice = dice();
        let mut next = layout.clone();
        if let Err(error) = next.roll(dice) {
            return Roll::Stopped {
                layout,
                note: error,
            };
        }
        let mut notes: Vec<String> = note.into_iter().collect();
        notes.extend(self.resolve(&accepted, &next));
        Roll::Drawn(Box::new(Drawn {
            layout,
            dice,
            next,
            frozen,
            note: (!notes.is_empty()).then(|| notes.join(" · ")),
        }))
    }

    /// Submits each planned book in turn; refusals and economy errors keep their text.
    fn commit(&mut self, plan: Vec<Planned>, draw: &DrawKey) -> (Vec<Book>, Vec<Refusal>) {
        let mut accepted = Vec::new();
        let mut refused = Vec::new();
        let mut economy = self.wallet.economy_mut();
        let player = self.wallet.account();
        for Planned { part, request } in plan {
            match economy.submit(player, request, &rules(), draw.clone()) {
                Ok(Commitment::Accepted(book)) => accepted.push((book, part)),
                Ok(Commitment::Refused(reason)) => {
                    refused.push((part, refusal_reason(reason).to_owned()));
                }
                Err(error) => refused.push((part, format!("economy error: {error}"))),
            }
        }
        (accepted, refused)
    }

    /// Takes the refused books' bets off `layout` and returns the status-line text. With
    /// `riding_only` (nothing was drawn) only removable bets that already worked a roll come
    /// down; a fresh bet stays as a reservation.
    fn take_down(
        &self,
        layout: &mut DemoTable,
        refused: &[Refusal],
        riding_only: bool,
    ) -> Option<String> {
        let mut notes = Vec::new();
        for (part, reason) in refused {
            let ids = match part {
                Part::OneRoll(ids) => ids.clone(),
                Part::Contract(id) | Part::Odds(id) => vec![*id],
            };
            let down: Vec<u64> = ids
                .into_iter()
                .filter(|id| !riding_only || self.riding.contains(id))
                .collect();
            let came_down = take_off(layout, part, &down);
            notes.push(if came_down.is_empty() {
                format!("Refused before roll: {reason} · chips stay on the table")
            } else {
                format!(
                    "Refused before roll: {reason} · {} came down, principal returned",
                    came_down.join(", ")
                )
            });
        }
        (!notes.is_empty()).then(|| notes.join(" · "))
    }

    /// Records the contracts and odds this roll accepted.
    fn hold(&mut self, accepted: &[Book], layout: &DemoTable) {
        for (book, part) in accepted {
            match part {
                Part::OneRoll(_) => {}
                Part::Contract(id) => {
                    if let Some(w) = find(layout, *id) {
                        let held = Held {
                            book: *book,
                            stake: w.stake,
                            odds: None,
                        };
                        self.held.insert(*id, held);
                    }
                }
                Part::Odds(id) => {
                    let odds = find(layout, *id).map_or(0, |w| w.odds);
                    if let Some(held) = self.held.get_mut(id) {
                        held.odds = Some((*book, odds));
                    }
                }
            }
        }
    }

    /// Settles the one-roll book, and settles or advances every contract and its odds.
    fn resolve(&mut self, accepted: &[Book], next: &DemoTable) -> Vec<String> {
        let receipts: BTreeMap<u64, &SettlementView> =
            next.settlements.iter().map(|s| (s.id, s)).collect();
        let mut notes = Vec::new();
        for (book, part) in accepted {
            if let Part::OneRoll(ids) = part {
                let gross = ids
                    .iter()
                    .filter_map(|id| receipts.get(id))
                    .map(|receipt| leg_gross(receipt))
                    .sum();
                self.settle(*book, gross);
                self.riding.extend(ids.iter().copied());
            }
        }
        for (id, held) in std::mem::take(&mut self.held) {
            match receipts.get(&id) {
                Some(receipt) => self.resolve_contract(id, held, receipt, &mut notes),
                None => {
                    self.held.insert(id, held);
                }
            }
        }
        let on_table: BTreeSet<u64> = next.wagers().iter().map(|w| w.id).collect();
        self.riding.retain(|id| on_table.contains(id));
        if self.held.is_empty() {
            self.draw = None;
        }
        notes
    }

    fn resolve_contract(
        &mut self,
        id: u64,
        held: Held,
        receipt: &SettlementView,
        notes: &mut Vec<String>,
    ) {
        let books = std::iter::once((held.book, held.stake, false))
            .chain(held.odds.map(|(book, odds)| (book, odds, true)));
        match receipt.kind {
            ResultKind::Win | ResultKind::Loss | ResultKind::Push => {
                for (book, stake, odds) in books {
                    self.settle(book, contract_gross(receipt, stake, odds));
                }
            }
            ResultKind::Travel | ResultKind::Unresolved | ResultKind::Off => {
                let state = CrapsState {
                    point: receipt.point,
                    working: true,
                };
                for (book, _, _) in books {
                    if let Err(error) = self.wallet.economy_mut().advance(book, state) {
                        notes.push(format!(
                            "Economy error: book {} not advanced ({error})",
                            book.0
                        ));
                    }
                }
                self.held.insert(id, held);
            }
        }
    }

    /// Settles and finalizes `book`; a failure keeps it as a payable.
    fn settle(&mut self, book: BookId, gross: Money) {
        let gross = Cents(gross);
        if let Err(error) = self.wallet.economy_mut().settle(book, gross) {
            self.payables.push(Payable {
                book,
                gross,
                carry: None,
                error,
            });
        }
    }

    /// The status-line text of the books still owed.
    #[must_use]
    pub fn payable_text(&self) -> Option<String> {
        (!self.payables.is_empty()).then(|| {
            self.payables
                .iter()
                .map(Payable::text)
                .collect::<Vec<_>>()
                .join(" · ")
        })
    }
}

fn find(table: &DemoTable, id: u64) -> Option<&Wager> {
    table.wagers().iter().find(|w| w.id == id)
}

/// Takes the wagers `ids` of a refused `part` off the layout and names them.
fn take_off(layout: &mut DemoTable, part: &Part, ids: &[u64]) -> Vec<String> {
    let mut names = Vec::new();
    for id in ids {
        let Some(label) = find(layout, *id).map(|w| w.bet.label()) else {
            continue;
        };
        let (removed, name) = match part {
            Part::Odds(_) => (layout.remove_odds(*id), format!("{label} odds")),
            Part::OneRoll(_) | Part::Contract(_) => (layout.remove(*id), label),
        };
        names.push(match removed {
            Ok(()) => name,
            Err(error) => format!("{name} ({error})"),
        });
    }
    names
}

/// The stake of the one-roll book this roll accepted (locked until its settlement).
fn one_roll_stake(accepted: &[Book], layout: &DemoTable) -> Money {
    accepted
        .iter()
        .filter_map(|(_, part)| match part {
            Part::OneRoll(ids) => Some(ids),
            Part::Contract(_) | Part::Odds(_) => None,
        })
        .flatten()
        .filter_map(|id| find(layout, *id))
        .map(|w| w.stake)
        .sum()
}

/// A one-roll leg's gross: the win's return, nothing on a loss, and the stake back when the
/// roll does not decide a removable bet.
fn leg_gross(receipt: &SettlementView) -> Money {
    match receipt.kind {
        ResultKind::Win => receipt.gross_return,
        ResultKind::Loss => 0,
        ResultKind::Push | ResultKind::Travel | ResultKind::Unresolved | ResultKind::Off => {
            receipt.stake
        }
    }
}

/// The gross of a resolved contract's base (even money) or odds (true odds on its point),
/// each profit floored to the cent.
fn contract_gross(receipt: &SettlementView, stake: Money, odds: bool) -> Money {
    match receipt.kind {
        ResultKind::Win => {
            let (numerator, denominator) = match (odds, receipt.point) {
                (true, Some(point)) => odds_ratio(point, receipt.bet.dark()),
                (true, None) | (false, _) => (1, 1),
            };
            stake + stake * numerator / denominator
        }
        ResultKind::Push => stake,
        ResultKind::Loss | ResultKind::Travel | ResultKind::Unresolved | ResultKind::Off => 0,
    }
}
