//! The UI-free Craps book model at a wallet seat (ADR 0006): the layout is the rule crate's
//! `DemoTable`, the ledger side is `craps::economy::Seat` built from the seat's wallet, and
//! every edit of the shared grammar ([`GameCommand`]) is one of the terminal's edits with its
//! refusal as a value:
//!
//! - `place` on a roster target places or presses it (`DemoTable::place`, which merges into
//!   a wager with no point); `place` on `<contract>.odds` takes or lays odds
//!   (`DemoTable::odds`, capped at 1x);
//! - `remove` takes down the whole removable wager (the terminal's `x`) or the odds;
//! - `clear` keeps the seat's locked contracts and odds (`DemoTable::clear_keeping`),
//!   `double` touches only wagers with no point, `rebet` repeats the last roll's;
//! - a locked target is refused `contract_locked` with the terminal's words.
//!
//! The balance is the seat's view: available CHIPS minus the layout's reservations
//! (`Seat::view`). The model never moves money; a roll does, through `Seat::roll`.
use super::contracts::{self, TargetRef};
use crate::{
    backend::{Admissibility, BackendRefusal, LiveLimit},
    game::{GameCommand, TargetAdmission, TargetQuote},
    protocol::Refusal,
};
use craps_terminal::{
    craps::{
        app::{number_bets, LOCKED_CONTRACT, LOCKED_ODDS},
        demo::{odds_ratio, Bet, DemoTable, Money, Wager, CHIPS},
        economy::{bet_request, odds_request, Joins, Seat, STAKE_QUANTUM},
    },
    economy::{
        adapter::{refusal_reason, Wallet},
        admission::{self, Wager as LedgerWager},
        quote::types::QuoteRequest,
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// A book as the protocol carries it: each target's stake in atomic units, odds included as
/// their own `<contract>.odds` targets.
pub type Book = BTreeMap<String, Money>;

/// One Craps table at a wallet seat.
#[derive(Debug)]
pub struct CrapsTable {
    pub(crate) table: DemoTable,
    pub(crate) seat: Seat,
    chip: Money,
    /// The seat's open books, for naming their settlements on a later roll.
    pub(crate) books: super::roll::HeldBooks,
    /// Drawn books the economy could not settle yet (the seat's payables), by ledger book ID,
    /// with the wagers they covered named as the felt does (craps CR-19).
    pub(crate) owed: super::roll::OwedBooks,
    pub(crate) last_net: Money,
    /// The last drawn roll, with its kind read against the point it was rolled on.
    pub(crate) last_roll: Option<super::state::LastRoll>,
}

/// The rule crate's words for odds with nothing to back them.
/// A My Numbers total is a shortcut for several spots; it is quoted spot by spot.
const BUNDLE_QUOTES_BY_SPOT: &str = "A My Numbers total prices through each spot it places";
const ODDS_NEED_A_CONTRACT: &str = "Odds need an established line or come contract";

/// The payout line the felt prints where the profit ratio is not a whole `n:1`.
fn ratio_line(bet: Bet) -> Option<String> {
    let (_, d) = bet.ratio(0);
    (d != 1 || matches!(bet, Bet::Field | Bet::Ce)).then(|| bet.ratio_label())
}

/// How a quote book of one target is requested from the economy.
enum Request {
    Bet(Option<u8>, Bet),
    Odds(Wager),
}

impl Request {
    fn at(&self, stake: Money) -> Option<QuoteRequest> {
        match self {
            Self::Bet(point, bet) => Some(bet_request(*point, *bet, stake)),
            Self::Odds(contract) => odds_request(contract, stake),
        }
    }
}

/// What a target quote needs of one target, before the seat's balance is applied.
struct Facts {
    name: String,
    ratio: (Money, Money),
    line: Option<String>,
    stake: Money,
    limit: Money,
    /// The rule that lets the target take nothing now.
    closed: Option<&'static str>,
    request: Request,
}

impl Facts {
    fn of_bet(bet: Bet, stake: Money, on: Option<u8>, closed: bool, point: Option<u8>) -> Self {
        Self {
            name: on.map_or_else(|| bet.label(), |n| format!("{} on {n}", bet.label())),
            ratio: bet.ratio(0),
            line: ratio_line(bet),
            stake,
            limit: bet.limit(),
            closed: closed.then_some("unavailable"),
            request: Request::Bet(point, bet),
        }
    }
}

fn refusal(rule: &str, reason: impl Into<String>, live_limit: Option<i64>) -> Refusal {
    Refusal::new(rule, reason, live_limit)
}

/// The rule crate's refusal text as a refusal value: the stable rule it names, and the
/// limit it ran into when it has one.
fn crate_refusal(text: String, bet: Option<Bet>, odds_cap: Option<Money>) -> Refusal {
    let rule = |rule: &str| refusal(rule, text.clone(), None);
    if text.starts_with("Wait ") {
        rule("unavailable")
    } else if text.starts_with("Minimum stake") {
        refusal("stake_step", text, Some(STAKE_QUANTUM))
    } else if text.starts_with("Not enough") {
        refusal("insufficient_balance", "Insufficient balance", None)
    } else if text.starts_with("Spot limit") {
        refusal("target_limit", text, bet.map(Bet::limit))
    } else if text.starts_with("Odds cannot exceed") {
        refusal("odds_cap", text, odds_cap)
    } else if text.starts_with("Odds require") {
        refusal("stake_step", text, Some(STAKE_QUANTUM))
    } else if text.starts_with("Odds need") {
        rule("odds_unavailable")
    } else if text.starts_with("No wager")
        || text.starts_with("No contract")
        || text.ends_with("has no odds")
    {
        rule("nothing_on_target")
    } else if text.starts_with("This established") {
        refusal("contract_locked", LOCKED_CONTRACT, None)
    } else if text.starts_with("No betting edit to undo") {
        rule("nothing_to_undo")
    } else if text.starts_with("No previous bets") {
        rule("nothing_to_repeat")
    } else if text.starts_with("No bets")
        || text.starts_with("No editable")
        || text.starts_with("No eligible")
        || text.starts_with("Place a bet")
    {
        rule("empty_book")
    } else {
        rule("table_rule")
    }
}

impl CrapsTable {
    /// An empty layout seated at `wallet`, on the smallest chip.
    #[must_use]
    pub fn new(wallet: Wallet) -> Self {
        let mut table = Self {
            table: DemoTable::default(),
            seat: Seat::new(wallet),
            chip: CHIPS[0],
            books: super::roll::HeldBooks::new(),
            owed: super::roll::OwedBooks::new(),
            last_net: 0,
            last_roll: None,
        };
        table.sync_balance();
        table
    }

    /// Rewrites the layout's balance from the seat, so the rule crate's balance checks see
    /// what the wallet can spend.
    pub(crate) fn sync_balance(&mut self) {
        let view = self.seat.view(&self.table);
        self.table.set_balance(view);
    }

    /// The rule crate's layout.
    #[must_use]
    pub fn table(&self) -> &DemoTable {
        &self.table
    }

    /// The seat at the wallet.
    #[must_use]
    pub fn seat(&self) -> &Seat {
        &self.seat
    }

    /// The selected chip.
    #[must_use]
    pub fn chip(&self) -> Money {
        self.chip
    }

    /// What is left to place: available CHIPS minus the layout's reservations.
    #[must_use]
    pub fn balance(&self) -> Money {
        self.seat.view(&self.table)
    }

    /// Everything on the layout, contracts and odds included.
    #[must_use]
    pub fn total_bet(&self) -> Money {
        self.table.total()
    }

    /// The layout as a book of target IDs.
    #[must_use]
    pub fn book(&self) -> Book {
        let ids = contracts::target_ids(&self.table);
        let mut book = Book::new();
        for w in self.table.wagers() {
            let Some(id) = ids.get(&w.id) else { continue };
            book.insert(id.clone(), w.stake);
            if w.odds > 0 {
                book.insert(contracts::odds_target(id), w.odds);
            }
        }
        book
    }

    /// Whether the next roll adds no exposure beyond obligations already admitted (CR-29):
    /// it submits no new book and either retries an owed payout (drawing nothing) or the
    /// layout holds only contracts the ledger already holds, which the roll plays out. A bet
    /// switched off for the roll is no obligation.
    #[must_use]
    pub fn adds_no_exposure(&self) -> bool {
        if !self.seat.next_books(&self.table).is_empty() {
            return false;
        }
        if self.seat.owes() {
            return true;
        }
        let book = self.book();
        let locked = self.locked();
        !book.is_empty() && book.keys().all(|target| locked.contains(target))
    }

    /// The targets an open ledger book holds: exactly `Seat::is_locked ∪ Seat::odds_locked`
    /// (light and dark contracts alike, craps grill Q17–Q18).
    #[must_use]
    pub fn locked(&self) -> BTreeSet<String> {
        let ids = contracts::target_ids(&self.table);
        let mut locked = BTreeSet::new();
        for (wager, id) in ids {
            if self.seat.is_locked(wager) {
                locked.insert(id.clone());
            }
            if self.seat.odds_locked(wager) {
                locked.insert(contracts::odds_target(&id));
            }
        }
        locked
    }

    /// Applies one edit of the shared grammar.
    ///
    /// # Errors
    /// The refusal value; the layout is unchanged.
    pub fn command(&mut self, command: &GameCommand) -> Result<(), Refusal> {
        let result = self.apply(command);
        self.sync_balance();
        result
    }

    fn apply(&mut self, command: &GameCommand) -> Result<(), Refusal> {
        match command {
            GameCommand::SelectChip { value } => {
                if !CHIPS.contains(value) {
                    return Err(refusal(
                        "chip_unavailable",
                        "That chip is not offered at this table",
                        None,
                    ));
                }
                self.chip = *value;
                Ok(())
            }
            GameCommand::Place { target, chips } => self.place(target, *chips),
            GameCommand::Remove { target } => self.remove(target),
            GameCommand::Undo => self.undo(),
            GameCommand::Clear => {
                let seat = &self.seat;
                self.table
                    .clear_keeping(|id| seat.is_locked(id), |id| seat.odds_locked(id))
                    .map_err(|e| crate_refusal(e, None, None))
            }
            GameCommand::Double => self
                .table
                .double()
                .map_err(|e| crate_refusal(e, None, None)),
            GameCommand::Rebet => self.table.rebet().map_err(|e| crate_refusal(e, None, None)),
            GameCommand::PlaceNeighbours { .. } | GameCommand::PlaceFavourite { .. } => Err(
                refusal("unsupported_command", "Not a command of this table", None),
            ),
        }
    }

    fn undo(&mut self) -> Result<(), Refusal> {
        // Undo history predates account movements. Ask the seat whether the restored
        // layout fits today's available funds before consuming the original entry.
        let mut candidate = self.table.clone();
        candidate.undo().map_err(|e| crate_refusal(e, None, None))?;
        if self.seat.view(&candidate) < 0 {
            return Err(refusal(
                "insufficient_balance",
                "Insufficient balance",
                None,
            ));
        }
        self.table = candidate;
        Ok(())
    }

    /// What `target` names on the current layout.
    ///
    /// # Errors
    /// `unknown_target`: the table has no such target.
    pub fn resolve(&self, target: &str) -> Result<TargetRef, Refusal> {
        Self::resolve_in(&self.table, target)
    }

    /// One target as the hover tooltip and `quote {target}` describe it, wrapping the rule
    /// crate's ratios, limits and placement rules and the seat's locks and balance: no price
    /// or maximum is restated here. A base target always answers (what it cannot take now is
    /// in `added` and a zero room); the odds behind a contract that has no point to take
    /// them on are refused with the rule crate's reason.
    ///
    /// # Errors
    /// `unknown_target`, or `odds_unavailable` for odds with no established contract.
    pub fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let resolved = match self.resolve(target) {
            Ok(resolved) => resolved,
            Err(unknown) => {
                return Err(if contracts::names_odds(target) {
                    refusal("odds_unavailable", ODDS_NEED_A_CONTRACT, None)
                } else {
                    unknown
                });
            }
        };
        let point = self.table.point;
        let chip = self.chip;
        let wager = |id: u64| {
            self.table
                .wagers()
                .iter()
                .find(|w| w.id == id)
                .ok_or_else(|| refusal("unknown_target", "No such wager", None))
        };
        // What the target is, its stake, its maximum, why it takes nothing now (if so), and
        // how a book of `stake` on it is requested.
        let facts = match resolved {
            TargetRef::Bundle(_) => return Err(refusal("unknown_target", BUNDLE_QUOTES_BY_SPOT, None)),
            TargetRef::Bet(bet) => Facts::of_bet(
                bet,
                self.table
                    .wagers()
                    .iter()
                    .find(|w| w.bet == bet && w.point.is_none())
                    .map_or(0, |w| w.stake),
                None,
                self.table.availability(bet).is_err(),
                point,
            ),
            TargetRef::Wager(id) => {
                let w = wager(id)?;
                let locked = w.point.is_some() || self.seat.is_locked(id);
                let mut facts = Facts::of_bet(
                    w.bet,
                    w.stake,
                    w.point,
                    locked || self.table.availability(w.bet).is_err(),
                    point,
                );
                if locked {
                    facts.closed = Some("contract_locked");
                }
                facts
            }
            TargetRef::Odds(id) => {
                let w = wager(id)?;
                let (n, d) = odds_ratio(w.point.unwrap_or_default(), w.bet.dark());
                Facts {
                    name: format!("{} odds on {}", w.bet.label(), w.point.unwrap_or_default()),
                    ratio: (n, d),
                    line: Some(format!("{n}:{d}")),
                    stake: w.odds,
                    limit: w.odds_limit(),
                    closed: self.seat.odds_locked(id).then_some("contract_locked"),
                    request: Request::Odds(w.clone()),
                }
            }
        };
        let room = if let Some(rule) = facts.closed {
            (0, rule)
        } else {
            let own = (facts.limit - facts.stake, "target_limit");
            let funds = (self.balance(), "insufficient_balance");
            if funds.0 < own.0 {
                funds
            } else {
                own
            }
        };
        let alone = facts
            .request
            .at(chip)
            .ok_or_else(|| refusal("odds_unavailable", ODDS_NEED_A_CONTRACT, None))?;
        // The book the chip joins on the next roll (the one-roll book with every other leg
        // working beside it, or the contract's or odds' own), from the seat's plan of the
        // layout with the chip placed; a chip that joins no book (an off bet) is this
        // target's own book at its new stake.
        let added = self.joined(target).and_then(|(layout, joins)| {
            self.seat
                .book_of(&layout, joins)
                .or_else(|| facts.request.at(facts.stake + chip))
                .ok_or_else(|| refusal("odds_unavailable", ODDS_NEED_A_CONTRACT, None))
        });
        Ok(TargetQuote {
            id: target.to_owned(),
            name: facts.name,
            payout: u16::try_from(facts.ratio.0 / facts.ratio.1.max(1)).unwrap_or(u16::MAX),
            payout_line: facts.line,
            stake: facts.stake,
            chip,
            limit: facts.limit,
            room: room.0.max(0),
            room_rule: room.1,
            alone,
            added,
        })
    }

    /// The layout with the selected chip placed on `target`, and what that chip joins on
    /// the next roll; the real placement's refusal otherwise.
    fn joined(&self, target: &str) -> Result<(DemoTable, Joins), Refusal> {
        let mut layout = self.table.clone();
        Self::place_on(&self.seat, &mut layout, target, self.chip)?;
        let joins = match Self::resolve_in(&self.table, target)? {
            TargetRef::Bet(bet) => layout
                .wagers()
                .iter()
                .find(|w| w.bet == bet && w.point.is_none())
                .map(|w| Joins::Wager(w.id))
                .ok_or_else(|| refusal("nothing_on_target", "No chips on that target", None))?,
            TargetRef::Wager(id) => Joins::Wager(id),
            TargetRef::Odds(id) => Joins::Odds(id),
            TargetRef::Bundle(_) => return Err(refusal("unknown_target", BUNDLE_QUOTES_BY_SPOT, None)),
        };
        Ok((layout, joins))
    }

    /// The tooltip's ledger reading of `target`, through the seat as the roll submits (CR-34):
    /// whether the next roll would admit what the selected chip adds, the layouts with and
    /// without it projected in the roll's order on the contracts' pending draw
    /// (`Seat::preflight_added`), and the target's live single-bet limit on that draw
    /// (`Seat::live_limit`). The admission is read only when the placement itself is accepted.
    #[must_use]
    pub fn target_admission(&self, target: &str) -> TargetAdmission {
        let failed =
            |error: &dyn std::fmt::Display| Refusal::new("backend_error", error.to_string(), None);
        let admissibility = self.joined(target).and_then(|(layout, joins)| {
            Ok(
                match self
                    .seat
                    .preflight_added(&self.table, &layout, joins)
                    .map_err(|e| failed(&e))?
                {
                    None => Admissibility::Ok,
                    Some(refused) => Admissibility::Refused(BackendRefusal {
                        reason: refusal_reason(refused.reason).into(),
                        rule: crate::seat::rule_name(refused.reason),
                        live_limit: refused.live_limit.map(|limit| limit.0),
                    }),
                },
            )
        });
        TargetAdmission {
            admissibility,
            live_limit: self.live_limit(target),
        }
    }

    /// The target's live single-bet limit on the seat's draw: its own one-leg book at the
    /// selected chip, as the cost row prices it.
    fn live_limit(&self, target: &str) -> Result<LiveLimit, Refusal> {
        let failed =
            |error: &dyn std::fmt::Display| Refusal::new("backend_error", error.to_string(), None);
        let wager_of = |id: u64| {
            self.table
                .wagers()
                .iter()
                .find(|w| w.id == id)
                .ok_or_else(|| refusal("unknown_target", "No such wager", None))
        };
        let alone = match Self::resolve_in(&self.table, target)? {
            TargetRef::Bet(bet) => bet_request(self.table.point, bet, self.chip),
            TargetRef::Wager(id) => bet_request(self.table.point, wager_of(id)?.bet, self.chip),
            TargetRef::Odds(id) => odds_request(wager_of(id)?, self.chip)
                .ok_or_else(|| refusal("odds_unavailable", ODDS_NEED_A_CONTRACT, None))?,
            TargetRef::Bundle(_) => return Err(refusal("unknown_target", BUNDLE_QUOTES_BY_SPOT, None)),
        };
        let [leg] = alone.legs.as_slice() else {
            return Err(failed(&"a live limit is of one target"));
        };
        let wager = LedgerWager {
            game: alone.game,
            family: leg.family.clone(),
            target: leg.target,
            table: alone.table.clone(),
        };
        let (stake, rule) = match self.seat.live_limit(&wager).map_err(|e| failed(&e))? {
            admission::LiveLimit::Available { stake, rule }
            | admission::LiveLimit::Unavailable { stake, rule, .. } => (stake, rule),
        };
        Ok(LiveLimit {
            stake: stake.0,
            rule: format!("{rule:?}"),
        })
    }

    fn resolve_in(table: &DemoTable, target: &str) -> Result<TargetRef, Refusal> {
        contracts::resolve(table, target).ok_or_else(|| {
            refusal(
                "unknown_target",
                format!("No target {target} on this table"),
                None,
            )
        })
    }

    fn place(&mut self, target: &str, chips: u32) -> Result<(), Refusal> {
        let amount = self.chip * Money::from(chips.max(1));
        Self::place_on(&self.seat, &mut self.table, target, amount)
    }

    fn place_on(
        seat: &Seat,
        table: &mut DemoTable,
        target: &str,
        amount: Money,
    ) -> Result<(), Refusal> {
        match Self::resolve_in(table, target)? {
            TargetRef::Bet(bet) => table
                .place(bet, amount)
                .map_err(|e| crate_refusal(e, Some(bet), None)),
            TargetRef::Bundle(total) => {
                // One chip's worth on every spot that wins on `total`, all or nothing and
                // one undo step (the terminal's My Numbers click).
                let batch: Vec<_> = number_bets(total, table.point, false)
                    .into_iter()
                    .map(|bet| (bet, amount))
                    .collect();
                table
                    .place_batch(&batch)
                    .map_err(|e| crate_refusal(e, None, None))
            }
            TargetRef::Wager(id) => {
                let Some(wager) = table.wagers().iter().find(|w| w.id == id) else {
                    return Err(refusal("unknown_target", "No such wager", None));
                };
                if wager.point.is_some() || seat.is_locked(id) {
                    return Err(refusal("contract_locked", LOCKED_CONTRACT, None));
                }
                let bet = wager.bet;
                table
                    .place(bet, amount)
                    .map_err(|e| crate_refusal(e, Some(bet), None))
            }
            TargetRef::Odds(id) => {
                if seat.odds_locked(id) {
                    return Err(refusal("contract_locked", LOCKED_ODDS, None));
                }
                let cap = table
                    .wagers()
                    .iter()
                    .find(|w| w.id == id)
                    .map(craps_terminal::craps::demo::Wager::odds_limit);
                let bet = table.wagers().iter().find(|w| w.id == id).map(|w| w.bet);
                table
                    .odds(id, amount)
                    .map_err(|e| crate_refusal(e, bet, cap))
            }
        }
    }

    fn remove(&mut self, target: &str) -> Result<(), Refusal> {
        match self.resolve(target)? {
            TargetRef::Bet(_) | TargetRef::Bundle(_) => Err(refusal(
                "nothing_on_target",
                "No chips on that target",
                None,
            )),
            TargetRef::Wager(id) => {
                if self.seat.is_locked(id) {
                    return Err(refusal("contract_locked", LOCKED_CONTRACT, None));
                }
                self.table
                    .remove(id)
                    .map_err(|e| crate_refusal(e, None, None))
            }
            TargetRef::Odds(id) => {
                if self.seat.odds_locked(id) {
                    return Err(refusal("contract_locked", LOCKED_ODDS, None));
                }
                self.table
                    .remove_odds(id)
                    .map_err(|e| crate_refusal(e, None, None))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CrapsTable;
    use crate::game::GameCommand;
    use craps_terminal::economy::{
        adapter::Wallet,
        clock::{ScriptedClock, UnixTime},
        journal::events::TransferSource,
        owner::Economy,
        units::Cents,
    };

    fn table() -> CrapsTable {
        let mut economy = Economy::genesis(ScriptedClock::at(UnixTime(0)))
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let player = economy.player();
        economy
            .deposit(player, Cents(100_000), TransferSource::External)
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        CrapsTable::new(Wallet::new(economy))
    }

    /// CR-29 review: a layout of only bets switched off for the roll submits no book, yet it
    /// holds no obligation either, so its roll is not admitted under a limit: it would draw
    /// dice with nothing already at stake.
    #[test]
    fn bets_switched_off_for_the_roll_are_no_obligation() {
        for (off_next, off_come_out) in [(true, false), (false, true)] {
            let mut table = table();
            for command in [
                GameCommand::SelectChip { value: 500 },
                GameCommand::Place {
                    target: "craps.win.6".into(),
                    chips: 1,
                },
            ] {
                table
                    .command(&command)
                    .unwrap_or_else(|r| unreachable!("{command:?}: {r:?}"));
            }
            table.table.off_next = off_next;
            table.table.off_come_out = off_come_out;
            assert!(
                table.seat.next_books(&table.table).is_empty(),
                "the switched-off bet is booked by no roll"
            );
            assert!(!table.seat.owes());
            assert!(
                !table.adds_no_exposure(),
                "off_next {off_next}, off_come_out {off_come_out}: no ledger-held contract"
            );
        }
    }
}
