//! A Craps roll at a wallet seat, reported as plain steps (ADR 0006; craps grill Q44–Q50).
//!
//! `Seat::roll(table, dice)` does all of it: it plans the roll's books (one one-roll book,
//! one per new contract, one per new odds attachment, D70), submits them on one draw key,
//! takes refused books' bets down, draws the dice and settles or advances every book. This
//! module only reads what happened, from the layouts the seat returns and the economy
//! journal's tail, and names it in target IDs:
//!
//! 1. one [`Step::Accepted`] per admitted book, in submission order;
//! 2. [`Step::Refused`] when a book was refused (its bets came down, or stay as reservations);
//! 3. [`Step::Outcome`]: the dice, the total, the [`RollKind`] and each wager's return;
//! 4. one [`Step::Settled`] per settled book, with its own book ID;
//! 5. [`Step::Credited`], [`Step::GameState`] and [`Step::Carried`] (the layout that rides).
//!
//! [`RollReport::paced`] gives each step its offset from the Commit (CR-06): `accepted` and
//! `refused` at once; the outcome, every `settled`, `credited` and `game_state` share the
//! Result offset drawn from the public intent ID; `carried` is stamped when bets open, the
//! Result plus 3844 ms, or 4181 ms after a net win ([`super::cadence`]).
//!
//! `last_net` is reset when a roll starts and sums the roll's settlements. Book IDs are the
//! economy's; the server core renumbers them in the canonical journal as it does
//! `accepted.book_id`.
use super::{
    book::{Book, CrapsTable},
    cadence, contracts,
    state::GameState,
};
use crate::protocol::Refusal;
use craps_terminal::{
    craps::{
        demo::{Bet, DemoTable, Money},
        economy::{wager, Roll},
        view::ResultKind,
    },
    economy::{
        journal::events::EconomicEvent,
        quote::registry::{CRAPS_LAY_ODDS, CRAPS_TAKE_ODDS},
    },
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// What a roll did, by the point before it and its total (the rule crate's transition).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RollKind {
    /// 7 or 11 on the come-out.
    Natural,
    /// 2, 3 or 12 on the come-out.
    Craps,
    PointSet,
    PointMade,
    SevenOut,
    /// A point is on and the total is neither it nor 7.
    Neutral,
}

impl RollKind {
    #[must_use]
    pub fn of(point_before: Option<u8>, total: u8) -> Self {
        match point_before {
            None => match total {
                7 | 11 => Self::Natural,
                2 | 3 | 12 => Self::Craps,
                _ => Self::PointSet,
            },
            Some(point) if point == total => Self::PointMade,
            Some(_) if total == 7 => Self::SevenOut,
            Some(_) => Self::Neutral,
        }
    }
}

/// One wager's part in the roll (the rule crate's `SettlementView`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TargetReturn {
    /// The wager's target before the roll.
    pub target: String,
    /// `win`, `loss`, `push`, `travel`, `unresolved` or `off`.
    pub kind: &'static str,
    pub stake: Money,
    pub odds: Money,
    pub gross_return: Money,
    pub net: Money,
    /// For a travel: the contract target it became.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub travelled_to: Option<String>,
}

/// One public step of a roll, as plain data the server core turns into events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    Accepted {
        book_id: u64,
        /// The targets the book covers.
        targets: Vec<String>,
        stake: Money,
        /// The economy's quote the book was accepted on.
        quote_id: String,
        fees: Money,
        expected_cost: String,
        credit: String,
        /// The book's max profit, charged to the identity's Σ-max-profit hour.
        max_profit: Money,
    },
    Refused {
        reason: String,
    },
    Outcome {
        dice: [u8; 2],
        total: u8,
        kind: RollKind,
        /// The table's point after the roll.
        point: Option<u8>,
        returns: Vec<TargetReturn>,
    },
    Settled {
        book_id: u64,
        targets: Vec<String>,
        stake: Money,
        gross: Money,
        net: Money,
        paid_now: Money,
        queued: Money,
    },
    Credited {
        balance: Money,
    },
    GameState {
        state: GameState,
    },
    Carried {
        book: Book,
        locked: BTreeSet<String>,
        total_bet: Money,
        balance: Money,
    },
}

impl Step {
    /// The step's name.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Accepted { .. } => "accepted",
            Self::Refused { .. } => "refused",
            Self::Outcome { .. } => "outcome",
            Self::Settled { .. } => "settled",
            Self::Credited { .. } => "credited",
            Self::GameState { .. } => "game_state",
            Self::Carried { .. } => "carried",
        }
    }
}

/// A drawn roll's steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollReport {
    pub steps: Vec<Step>,
    pub last_net: Money,
}

/// A step with its offset in milliseconds from the roll's Commit (`committed.at`); the
/// server core stamps `reveal_at` from it, and the canonical journal drops the stamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paced<'a> {
    pub offset_ms: u64,
    pub step: &'a Step,
}

impl RollReport {
    /// The steps with their offsets from the Commit for the roll of public intent `intent`:
    /// the same on every server and every replay.
    #[must_use]
    pub fn paced(&self, intent: &str) -> Vec<Paced<'_>> {
        let result = cadence::result_offset_ms(intent);
        let bets_open = result + cadence::BETS_OPEN_MS.after(self.last_net);
        self.steps
            .iter()
            .map(|step| Paced {
                offset_ms: match step {
                    Step::Accepted { .. } | Step::Refused { .. } => 0,
                    Step::Outcome { .. }
                    | Step::Settled { .. }
                    | Step::Credited { .. }
                    | Step::GameState { .. } => result,
                    Step::Carried { .. } => bets_open,
                },
                step,
            })
            .collect()
    }
}

/// What asking for a roll did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rolled {
    /// The dice were drawn.
    Drawn(RollReport),
    /// Nothing was drawn: every book was refused with no contract pending. Riding bets
    /// whose re-admission was refused came down; `carried` is the layout now.
    Stopped { refusal: Refusal, carried: Step },
    /// Books an earlier roll drew but could not settle were retried; this request rolled
    /// nothing, as the terminal's Space. `steps` publish what the retry paid (craps CR-19):
    /// one [`Step::Settled`] per recovered book with its own book ID, then
    /// [`Step::Credited`], [`Step::GameState`] and [`Step::Carried`]; empty when nothing
    /// was paid. `owed` is whether a book is still owed (`note` says why).
    Payables {
        note: String,
        owed: bool,
        steps: Vec<Step>,
    },
    /// The roll was refused before the seat was asked.
    Refused(Refusal),
}

/// An open book the seat holds across rolls: the wagers it covers (with `true` for the
/// odds of that wager) and its principal.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct HeldBook {
    covers: Vec<(u64, bool)>,
    stake: Money,
}

/// The open books by ledger book ID.
pub(crate) type HeldBooks = BTreeMap<u64, HeldBook>;

/// A drawn book whose settlement failed: what it held, the target IDs it covered before the
/// roll (for its later `settled`) and the felt's names of those wagers (for the obligation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OwedBook {
    pub(crate) held: HeldBook,
    pub(crate) targets: Vec<String>,
    pub(crate) labels: Vec<String>,
}

/// The owed books by ledger book ID.
pub(crate) type OwedBooks = BTreeMap<u64, OwedBook>;

fn result_kind(kind: ResultKind) -> &'static str {
    match kind {
        ResultKind::Win => "win",
        ResultKind::Loss => "loss",
        ResultKind::Push => "push",
        ResultKind::Travel => "travel",
        ResultKind::Unresolved => "unresolved",
        ResultKind::Off => "off",
    }
}

/// The wagers on `layout` an admitted book's legs cover. A base leg is the layout's wager
/// of that roster bet with no point (the rule crate merges each bet into one such wager); an
/// odds leg is the first established contract on its point, light or dark by family, whose
/// odds were not yet accepted, in wager order (the seat plans books in wager order).
fn covers(
    layout: &DemoTable,
    legs: &[(String, craps_terminal::economy::quote::types::Target)],
    claimed: &mut BTreeSet<(u64, bool)>,
    odds_locked_before: &BTreeSet<u64>,
) -> Vec<(u64, bool)> {
    let mut out = Vec::new();
    for (family, target) in legs {
        let family = family.as_str();
        if family == CRAPS_TAKE_ODDS || family == CRAPS_LAY_ODDS {
            let dark = family == CRAPS_LAY_ODDS;
            let point = target.single_number();
            let found = layout.wagers().iter().find(|w| {
                contracts::established(w)
                    && w.bet.dark() == dark
                    && w.point.map(u16::from) == point
                    && w.odds > 0
                    && !odds_locked_before.contains(&w.id)
                    && !claimed.contains(&(w.id, true))
            });
            if let Some(w) = found {
                claimed.insert((w.id, true));
                out.push((w.id, true));
            }
            continue;
        }
        let bet = Bet::all()
            .into_iter()
            .find(|bet| wager(*bet) == (family, *target));
        let found = bet.and_then(|bet| {
            layout
                .wagers()
                .iter()
                .find(|w| w.bet == bet && w.point.is_none() && !claimed.contains(&(w.id, false)))
        });
        if let Some(w) = found {
            claimed.insert((w.id, false));
            out.push((w.id, false));
        }
    }
    out
}

fn names(ids: &BTreeMap<u64, String>, covers: &[(u64, bool)]) -> Vec<String> {
    covers
        .iter()
        .filter_map(|(id, odds)| {
            let name = ids.get(id)?;
            Some(if *odds {
                contracts::odds_target(name)
            } else {
                name.clone()
            })
        })
        .collect()
}

/// The outcome step: the dice on `layout`, and each wager's part as the rule crate's
/// settlement views on `next` record it.
fn outcome(
    layout: &DemoTable,
    dice: [u8; 2],
    next: &DemoTable,
    before: &BTreeMap<u64, String>,
    after: &BTreeMap<u64, String>,
) -> Step {
    let total = dice[0] + dice[1];
    Step::Outcome {
        dice,
        total,
        kind: RollKind::of(layout.point, total),
        point: next.point,
        returns: next
            .settlements
            .iter()
            .map(|s| TargetReturn {
                target: before.get(&s.id).cloned().unwrap_or_default(),
                kind: result_kind(s.kind),
                stake: s.stake,
                odds: s.odds,
                gross_return: s.gross_return,
                net: s.net,
                travelled_to: (s.kind == ResultKind::Travel)
                    .then(|| after.get(&s.id).cloned())
                    .flatten(),
            })
            .collect(),
    }
}

impl CrapsTable {
    /// The net of the last roll's settlements (zero before the first roll).
    #[must_use]
    pub fn last_net(&self) -> Money {
        self.last_net
    }

    /// The carried layout as a step.
    #[must_use]
    pub fn carried(&self) -> Step {
        Step::Carried {
            book: self.book(),
            locked: self.locked(),
            total_bet: self.total_bet(),
            balance: self.balance(),
        }
    }

    /// One accepted step per book the roll admitted, remembering what each covers.
    fn accepted(
        &mut self,
        events: &[EconomicEvent],
        layout: &DemoTable,
        before: &BTreeMap<u64, String>,
        odds_locked_before: &BTreeSet<u64>,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        let mut claimed = BTreeSet::new();
        for event in events {
            if let EconomicEvent::Accepted(accepted) = event {
                let legs: Vec<_> = accepted
                    .quote
                    .terms
                    .legs
                    .iter()
                    .map(|leg| (leg.family.clone(), leg.target))
                    .collect();
                let held = HeldBook {
                    covers: covers(layout, &legs, &mut claimed, odds_locked_before),
                    stake: accepted.quote.terms.stake.0,
                };
                let terms = &accepted.quote.terms;
                steps.push(Step::Accepted {
                    book_id: accepted.book.0,
                    targets: names(before, &held.covers),
                    stake: held.stake,
                    quote_id: accepted.quote.id.to_hex(),
                    fees: terms.fees.0,
                    expected_cost: crate::seat::expected_cost(terms),
                    credit: terms.credit.to_string(),
                    max_profit: terms.max_profit.0,
                });
                self.books.insert(accepted.book.0, held);
            }
        }
        steps
    }

    /// After a drawn roll, the books it drew but could not settle: every book the roll did
    /// not settle that holds no contract or odds still locked (the seat settles or advances
    /// every book of a drawn roll, so only a failed settlement leaves one so).
    fn record_owed(&mut self, layout: &DemoTable, before: &BTreeMap<u64, String>) {
        if !self.seat.owes() {
            return;
        }
        let owed: Vec<u64> = self
            .books
            .iter()
            .filter(|(_, held)| {
                held.covers.iter().all(|(id, odds)| {
                    if *odds {
                        !self.seat.odds_locked(*id)
                    } else {
                        !self.seat.is_locked(*id)
                    }
                })
            })
            .map(|(book, _)| *book)
            .collect();
        for book in owed {
            let Some(held) = self.books.remove(&book) else {
                continue;
            };
            let labels = held
                .covers
                .iter()
                .filter_map(|(id, odds)| {
                    let wager = layout.wagers().iter().find(|w| w.id == *id)?;
                    let label = wager.bet.label();
                    Some(if *odds {
                        format!("{label} odds")
                    } else {
                        label
                    })
                })
                .collect();
            let targets = names(before, &held.covers);
            self.owed.insert(
                book,
                OwedBook {
                    held,
                    targets,
                    labels,
                },
            );
        }
    }

    /// Retries the books an earlier roll drew but could not settle, and names every one the
    /// retry paid as a settlement of its own book, read from the economy journal's tail.
    fn settle_owed(&mut self) -> Rolled {
        self.last_net = 0;
        let start = self.seat.wallet().economy().log().len();
        let note = self.seat.settle_payables().unwrap_or_default();
        let settled: Vec<_> = self.seat.wallet().economy().log()[start..]
            .iter()
            .filter_map(|envelope| match &envelope.event {
                EconomicEvent::Settled(settled) => Some(settled.clone()),
                _ => None,
            })
            .collect();
        let mut steps = Vec::new();
        for settled in settled {
            let owed = self.owed.remove(&settled.book.0);
            let (targets, stake) =
                owed.map_or_else(Default::default, |owed| (owed.targets, owed.held.stake));
            let net = settled.gross.0 - stake;
            self.last_net += net;
            steps.push(Step::Settled {
                book_id: settled.book.0,
                targets,
                stake,
                gross: settled.gross.0,
                net,
                paid_now: settled.paid_now.0,
                queued: settled.queued.0,
            });
        }
        if !self.seat.owes() {
            self.owed.clear();
        }
        self.sync_balance();
        if !steps.is_empty() {
            steps.push(Step::Credited {
                balance: self.balance(),
            });
            steps.push(Step::GameState {
                state: self.game_state(),
            });
            steps.push(self.carried());
        }
        Rolled::Payables {
            note,
            owed: self.seat.owes(),
            steps,
        }
    }

    /// A roll that drew nothing, refused with the rule and live limit of the economy's first
    /// refusal journaled since `start`.
    fn stopped(&self, start: usize, note: String) -> Refusal {
        let refused = self.seat.wallet().economy().log()[start..]
            .iter()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::Refused(refused) => Some((refused.reason, refused.live_limit)),
                _ => None,
            });
        match refused {
            Some((reason, limit)) => Refusal::new(
                &crate::seat::rule_name(reason),
                note,
                limit.map(|cents| cents.0),
            ),
            None => Refusal::new("refused", note, None),
        }
    }

    /// Rolls with dice from `dice` (table chance on the server, scripted in tests), through
    /// `Seat::roll`.
    pub fn roll(&mut self, dice: impl FnOnce() -> [u8; 2]) -> Rolled {
        if self.seat.owes() {
            return self.settle_owed();
        }
        if self.table.wagers().is_empty() {
            return Rolled::Refused(Refusal::new(
                "empty_book",
                "Place a bet before rolling",
                None,
            ));
        }
        self.last_net = 0;
        let odds_locked_before: BTreeSet<u64> = self
            .table
            .wagers()
            .iter()
            .filter(|w| self.seat.odds_locked(w.id))
            .map(|w| w.id)
            .collect();
        let start = self.seat.wallet().economy().log().len();
        let drawn = match self.seat.roll(&self.table, dice) {
            Roll::Stopped { layout, note } => {
                self.table = layout;
                self.sync_balance();
                let refusal = self.stopped(start, note);
                return Rolled::Stopped {
                    refusal,
                    carried: self.carried(),
                };
            }
            Roll::Drawn(drawn) => drawn,
        };
        let before = contracts::target_ids(&drawn.layout);
        let after = contracts::target_ids(&drawn.next);
        let events: Vec<EconomicEvent> = self.seat.wallet().economy().log()[start..]
            .iter()
            .map(|envelope| envelope.event.clone())
            .collect();

        let mut steps = self.accepted(&events, &drawn.layout, &before, &odds_locked_before);
        if let Some(note) = &drawn.note {
            steps.push(Step::Refused {
                reason: note.clone(),
            });
        }
        steps.push(outcome(
            &drawn.layout,
            drawn.dice,
            &drawn.next,
            &before,
            &after,
        ));
        for event in &events {
            if let EconomicEvent::Settled(settled) = event {
                let held = self.books.remove(&settled.book.0).unwrap_or_default();
                let net = settled.gross.0 - held.stake;
                self.last_net += net;
                steps.push(Step::Settled {
                    book_id: settled.book.0,
                    targets: names(&before, &held.covers),
                    stake: held.stake,
                    gross: settled.gross.0,
                    net,
                    paid_now: settled.paid_now.0,
                    queued: settled.queued.0,
                });
            }
        }
        self.last_roll = Some(super::state::LastRoll {
            dice: drawn.dice,
            total: drawn.dice[0] + drawn.dice[1],
            kind: RollKind::of(drawn.layout.point, drawn.dice[0] + drawn.dice[1]),
        });
        self.table = drawn.next;
        self.record_owed(&drawn.layout, &before);
        self.sync_balance();
        steps.push(Step::Credited {
            balance: self.balance(),
        });
        steps.push(Step::GameState {
            state: self.game_state(),
        });
        steps.push(self.carried());
        Rolled::Drawn(RollReport {
            steps,
            last_net: self.last_net,
        })
    }
}
