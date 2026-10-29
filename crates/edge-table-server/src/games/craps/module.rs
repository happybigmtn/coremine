//! Craps' module (seam S5, the game's walking skeleton), built from the slot's pieces: the
//! layout and its edits are [`CrapsTable`] (the rule crate's `DemoTable` at a
//! `craps::economy::Seat` built from the table seat's wallet), a roll is `Seat::roll` with
//! dice from table chance, and the roll's steps become the core's round steps: each book's
//! `accepted`, the dice outcome, each settled book, the credit, the game state and the
//! carried layout. No rule, price or draw is restated here.
use super::{
    book::CrapsTable,
    cadence,
    roll::{self, Rolled},
    roster, NAME,
};
use crate::{
    backend::{Admissibility, BackendRefusal, QuoteView, ShapeLimits},
    game::{
        not_at_this_table, Draws, Edit, GameCommand, GameModule, OpenContext, TargetAdmission,
        TargetQuote,
    },
    protocol::{EventBody, PublicBook, Rate, Refusal, RosterSummary, TableInfo, TableLimits},
    seat::{Step, TableSeat},
};
use craps_terminal::{
    craps::{
        demo::{Bet, CHIPS},
        economy::{self, STAKE_QUANTUM},
    },
    economy::{
        adapter::refusal_reason,
        admission,
        hash::Digest,
        quote::{
            types::{Eligibility, Pricing, QuoteRequest},
            validate::ValidateBook,
        },
        ratio::Ratio,
        run_draw::NativeRound,
    },
};
use rand::{rngs::StdRng, Rng as _, SeedableRng as _};
use serde_json::{json, Value};

/// One session's Craps table.
pub struct Craps {
    seat: Option<TableSeat>,
    table: Option<CrapsTable>,
    /// The table's dice: one generator per opening, seeded from table chance.
    dice: Option<StdRng>,
    committed: bool,
    rules: Box<dyn ValidateBook>,
}

impl Default for Craps {
    fn default() -> Self {
        Self::new()
    }
}

fn not_seated() -> Refusal {
    Refusal::new("table_unavailable", crate::game::NOT_ON_THIS_NETWORK, None)
}

fn bets_closed() -> Refusal {
    Refusal::new(
        "bets_closed",
        "The dice are rolling; wait for the result",
        None,
    )
}

/// The table limit the listing shows: Craps captures no maximum over a whole book, so it is
/// every target at its own maximum, with odds at their 1x cap behind each line contract.
fn table_limit() -> i64 {
    Bet::all()
        .into_iter()
        .map(|bet| {
            if bet.line() {
                2 * bet.limit()
            } else {
                bet.limit()
            }
        })
        .sum()
}

impl Craps {
    #[must_use]
    pub fn new() -> Self {
        Self {
            seat: None,
            table: None,
            dice: None,
            committed: false,
            rules: Box::new(economy::rules()),
        }
    }

    fn table(&self) -> Result<&CrapsTable, Refusal> {
        self.table.as_ref().ok_or_else(not_seated)
    }

    fn table_mut(&mut self) -> Result<&mut CrapsTable, Refusal> {
        self.table.as_mut().ok_or_else(not_seated)
    }

    /// The layout after an edit (or a roll that stopped): the book with its locked targets,
    /// then the game state.
    fn changed(table: &CrapsTable, command: &str) -> Vec<EventBody> {
        vec![
            EventBody::BookChanged {
                command: command.into(),
                book: table.book(),
                locked: table.locked(),
                total_bet: table.total_bet(),
                balance: table.balance(),
                reveal_at: None,
            },
            EventBody::GameState {
                state: serde_json::to_value(table.game_state()).unwrap_or_default(),
                reveal_at: None,
            },
        ]
    }

    /// One roll, through the payable rules of the table seat and of Craps' own seat.
    fn roll(&mut self) -> Result<Rolled, Refusal> {
        self.seat.as_ref().ok_or_else(not_seated)?.settle_owed()?;
        let dice = self.dice.as_mut().ok_or_else(not_seated)?;
        let table = self.table.as_mut().ok_or_else(not_seated)?;
        let mut throw = || [dice.random_range(1..=6), dice.random_range(1..=6)];
        match table.roll(&mut throw) {
            // Books an earlier roll drew are settled first, as the terminal's Space does;
            // that commit rolls nothing (craps CR-19).
            Rolled::Payables {
                owed: true,
                note,
                steps,
            } if steps.is_empty() => Err(Refusal::new("payable_owed", note, None)),
            rolled => Ok(rolled),
        }
    }

    /// A drawn roll's steps as the core's round steps, stamped from the cadence table for
    /// public intent `intent` (CR-06). A book refused while others were drawn is not a
    /// refusal of the round: its reason travels in the outcome.
    fn steps(&self, report: &roll::RollReport, intent: u64) -> Vec<Step> {
        let paced = report.paced(&intent.to_string());
        let refused: Vec<String> = report
            .steps
            .iter()
            .filter_map(|step| match step {
                roll::Step::Refused { reason } => Some(reason.clone()),
                _ => None,
            })
            .collect();
        paced
            .into_iter()
            .filter_map(|roll::Paced { offset_ms, step }| match step.clone() {
                roll::Step::Accepted {
                    book_id,
                    stake,
                    quote_id,
                    fees,
                    expected_cost,
                    credit,
                    max_profit,
                    ..
                } => Some(Step::Accepted {
                    book_id: book_id.to_string(),
                    quote_id,
                    stake,
                    fees,
                    expected_cost,
                    credit,
                    max_profit,
                    run: None,
                }),
                roll::Step::Refused { .. } => None,
                roll::Step::Outcome {
                    dice,
                    total,
                    kind,
                    point,
                    returns,
                } => {
                    let gross: PublicBook = returns
                        .iter()
                        .map(|r| (r.target.clone(), r.gross_return))
                        .collect();
                    let mut outcome = json!({
                        "dice": dice,
                        "total": total,
                        "kind": kind,
                        "point": point,
                        "returns": returns,
                    });
                    if !refused.is_empty() {
                        outcome["refused"] = json!(refused);
                    }
                    Some(Step::Outcome {
                        outcome,
                        returns: gross,
                        offset_ms,
                    })
                }
                roll::Step::Settled {
                    book_id,
                    gross,
                    paid_now,
                    queued,
                    ..
                } => Some(Step::Settled {
                    book_id: Some(book_id.to_string()),
                    gross,
                    paid_now,
                    queued,
                    offset_ms: Some(offset_ms),
                }),
                roll::Step::Credited { .. } => Some(Step::Credited {
                    available: self.available(),
                    offset_ms: Some(offset_ms),
                }),
                roll::Step::GameState { state } => Some(Step::GameState {
                    state: serde_json::to_value(state).unwrap_or_default(),
                    offset_ms: Some(offset_ms),
                }),
                roll::Step::Carried { .. } => self.carried(Some(offset_ms)),
            })
            .collect()
    }

    /// The identity's spendable balance.
    fn available(&self) -> i64 {
        self.table
            .as_ref()
            .map_or(0, |table| table.seat().wallet().available().0)
    }

    /// The carried layout, when anything rides into the next round, put back when bets
    /// open `offset_ms` after the Commit (at once with `None`).
    fn carried(&self, offset_ms: Option<u64>) -> Option<Step> {
        let table = self.table.as_ref()?;
        let book = table.book();
        (!book.is_empty()).then(|| Step::Carried {
            book,
            locked: table.locked(),
            total_bet: table.total_bet(),
            balance: table.balance(),
            offset_ms,
        })
    }

    /// A step of a retried settlement as the core's round step, published at once: its
    /// `settled` names its own book (an earlier roll accepted it).
    fn recovered(&self, step: &roll::Step) -> Option<Step> {
        match step.clone() {
            roll::Step::Settled {
                book_id,
                gross,
                paid_now,
                queued,
                ..
            } => Some(Step::Settled {
                book_id: Some(book_id.to_string()),
                gross,
                paid_now,
                queued,
                offset_ms: None,
            }),
            roll::Step::Credited { .. } => Some(Step::Credited {
                available: self.available(),
                offset_ms: None,
            }),
            roll::Step::GameState { state } => Some(Step::GameState {
                state: serde_json::to_value(state).unwrap_or_default(),
                offset_ms: None,
            }),
            roll::Step::Carried { .. } => self.carried(None),
            roll::Step::Accepted { .. }
            | roll::Step::Refused { .. }
            | roll::Step::Outcome { .. } => None,
        }
    }

    /// Aggregate terms quoted by the Rust seat and preflight its ordered sequence on
    /// the pending draw. The token commits to every book, in submission order.
    fn plan_quote(&self) -> Result<QuoteView, Refusal> {
        let table = self.table()?;
        let seat = table.seat();
        let failed =
            |error: &dyn std::fmt::Display| Refusal::new("backend_error", error.to_string(), None);
        let quotes = seat.preview_books(table.table()).map_err(|e| failed(&e))?;
        if quotes.is_empty() {
            return Err(Refusal::new(
                "empty_book",
                "Nothing new to quote: only contracts the ledger already holds ride",
                None,
            ));
        }
        let ids: Vec<_> = quotes.iter().map(|quote| quote.id).collect();
        let quote_id = Digest::of_json(&("craps.next_books.v1", ids))
            .map_err(|e| failed(&e))?
            .to_hex();
        let mut stake = 0_i64;
        let mut fees = 0_i64;
        let mut max_profit = 0_i64;
        let mut cost = Some(Ratio::ZERO);
        let mut credit = Ratio::ZERO;
        for quote in &quotes {
            let terms = &quote.terms;
            stake = stake
                .checked_add(terms.stake.0)
                .ok_or_else(|| failed(&"quote stake overflow"))?;
            fees = fees
                .checked_add(terms.fees.0)
                .ok_or_else(|| failed(&"quote fees overflow"))?;
            max_profit = max_profit
                .checked_add(terms.max_profit.0)
                .ok_or_else(|| failed(&"quote maximum profit overflow"))?;
            cost = match (cost, terms.pricing.cost()) {
                (Some(total), Some(next)) => Some(total.checked_add(next).map_err(|e| failed(&e))?),
                _ => None,
            };
            credit = credit.checked_add(terms.credit).map_err(|e| failed(&e))?;
        }
        let admissibility = match seat
            .preflight_books(table.table())
            .map_err(|e| failed(&e))?
        {
            None => Admissibility::Ok,
            Some(refused) => Admissibility::Refused(BackendRefusal {
                reason: refusal_reason(refused.reason).into(),
                rule: crate::seat::rule_name(refused.reason),
                live_limit: refused.live_limit.map(|limit| limit.0),
            }),
        };
        // The plan earns when any book does (its credit is the sum of the books' credits, and
        // `NoEdge` means zero units); it is non-earning only when every book is, and then the
        // first book names why (the economy's codes, as `backend::local` reports one book's).
        let eligibility = if quotes
            .iter()
            .any(|quote| quote.terms.eligibility == Eligibility::Earns)
        {
            Eligibility::Earns
        } else {
            quotes
                .iter()
                .map(|quote| quote.terms.eligibility)
                .next()
                .unwrap_or(Eligibility::Earns)
        };
        let unpriced = quotes.iter().find_map(|quote| match quote.terms.pricing {
            Pricing::Exact { .. } => None,
            Pricing::Unpriced { reason } => serde_json::to_value(reason)
                .ok()
                .and_then(|code| code.as_str().map(str::to_owned)),
        });
        Ok(QuoteView {
            quote_id,
            stake,
            fees,
            expected_cost: cost.map_or_else(|| "unpriced".into(), |cost| cost.to_string()),
            credit: credit.to_string(),
            max_profit,
            minimum_stake: admission::minimum_stake(super::GAME).0,
            admissibility,
            shape: ShapeLimits::default(),
            eligibility: serde_json::to_value(eligibility).unwrap_or_default(),
            unpriced,
        })
    }
}

impl GameModule for Craps {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.seat = context.seat;
        if let Some(seat) = self.seat.as_mut() {
            self.dice = Some(StdRng::seed_from_u64(seat.chance().next_seed()));
            self.table = Some(CrapsTable::new(seat.wallet().clone()));
        }
        TableInfo {
            game: super::GAME.ledger_name().into(),
            name: NAME.into(),
            backend: context.backend,
            unit: context.unit,
            chips: CHIPS.to_vec(),
            limits: TableLimits {
                stake_quantum: STAKE_QUANTUM,
                table_limit: table_limit(),
            },
            roster: RosterSummary {
                artifact: roster::ARTIFACT.into(),
                schema: roster::SCHEMA,
                targets: Bet::all().len(),
            },
            // The Normal profile of the capture, per device, and the stamps' windows (CR-06).
            cadence: cadence::table(),
            actions: Vec::new(),
            // A table-drawn table commits no Runs (the Run executor plays through the ledger).
            runs: None,
        }
    }

    /// The game state at the open table, before any edit: the browser dims the spots the
    /// rules refuse (Come with no point) and shows My Numbers from the first frame.
    fn opening(&mut self) -> Vec<Step> {
        self.table
            .as_ref()
            .map(|table| Step::GameState {
                state: serde_json::to_value(table.game_state()).unwrap_or_default(),
                offset_ms: None,
            })
            .into_iter()
            .collect()
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    /// The Result's offset for round `round` from Craps' cadence table (its draws stamp
    /// themselves through [`GameModule::play_round`]; this answers the core's question).
    fn reveal_after_ms(&self, round: &str, rate: Rate) -> u64 {
        let _ = rate;
        cadence::result_offset_ms(round)
    }

    fn obligation(&self) -> Option<String> {
        self.table.as_ref()?.obligation()
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        if self.committed {
            return Err(bets_closed());
        }
        let table = self.table_mut()?;
        table.command(command)?;
        let events = match command {
            GameCommand::SelectChip { value } => vec![EventBody::ChipSelected { chip: *value }],
            GameCommand::Place { .. } => Self::changed(table, "place"),
            GameCommand::Remove { .. } => Self::changed(table, "remove"),
            GameCommand::Undo => Self::changed(table, "undo"),
            GameCommand::Clear => Self::changed(table, "clear"),
            GameCommand::Rebet => Self::changed(table, "rebet"),
            GameCommand::Double => Self::changed(table, "double"),
            GameCommand::PlaceNeighbours { .. } | GameCommand::PlaceFavourite { .. } => {
                return Err(not_at_this_table())
            }
        };
        Ok(Edit::events(events))
    }

    fn target_quote(&self, target: &str) -> Result<TargetQuote, Refusal> {
        self.table()?.target_quote(target)
    }

    /// Craps owns its admission: the chip's book is preflighted in the roll's order on the
    /// pending contract draw, and the live limit is read on that draw (CR-34).
    fn target_admission(&self, target: &str) -> Option<TargetAdmission> {
        self.table
            .as_ref()
            .map(|table| table.target_admission(target))
    }

    /// The first book the next roll would submit (the one-roll book when there is one).
    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        let table = self.table()?;
        table
            .seat()
            .next_books(table.table())
            .into_iter()
            .next()
            .ok_or_else(|| {
                Refusal::new(
                    "empty_book",
                    "Nothing new to quote: only contracts the ledger already holds ride",
                    None,
                )
            })
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn quote_plan(&self) -> Option<Result<QuoteView, Refusal>> {
        Some(self.plan_quote())
    }

    fn admission_books(&self) -> u64 {
        self.table.as_ref().map_or(0, |table| {
            table.seat().next_books(table.table()).len() as u64
        })
    }

    /// The roll submits no new book (no fresh bet, no new odds, no one-roll or working bet
    /// re-booked) and either retries an owed payout, drawing nothing, or rolls only the
    /// contracts the ledger already holds, so they resolve.
    fn adds_no_exposure(&self) -> bool {
        !self.committed && self.table.as_ref().is_some_and(CrapsTable::adds_no_exposure)
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        if self.committed {
            return Err(bets_closed());
        }
        let table = self.table()?;
        // An owed payout is retried by a commit, with or without a layout (craps CR-19).
        if table.table().wagers().is_empty() && !table.seat().owes() {
            return Err(Refusal::new(
                "empty_book",
                "Place a bet before rolling",
                None,
            ));
        }
        let book = table.book();
        self.committed = true;
        Ok(book)
    }

    fn release(&mut self) {
        self.committed = false;
    }

    fn outcome(&mut self, outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        let _ = outcome;
        Err(not_at_this_table())
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.play_round(0, Rate::Normal)
    }

    /// The roll, stamped from the cadence table for public intent `intent`. Every rate is
    /// stamped at Normal until Craps' Turbo table (CR-11).
    fn play_round(&mut self, intent: u64, rate: Rate) -> Result<Vec<Step>, Refusal> {
        let _ = rate;
        let rolled = self.roll()?;
        self.committed = false;
        match rolled {
            Rolled::Drawn(report) => Ok(self.steps(&report, intent)),
            Rolled::Stopped { refusal, .. } => {
                // Nothing was drawn; riding bets whose re-admission was refused came down,
                // so the layout is put back before the refusal reopens bets.
                let table = self.table()?;
                Ok(vec![
                    Step::Carried {
                        book: table.book(),
                        locked: table.locked(),
                        total_bet: table.total_bet(),
                        balance: table.balance(),
                        offset_ms: None,
                    },
                    Step::GameState {
                        state: serde_json::to_value(table.game_state()).unwrap_or_default(),
                        offset_ms: None,
                    },
                    Step::Refused(BackendRefusal {
                        reason: refusal.reason,
                        rule: refusal.rule,
                        live_limit: refusal.live_limit,
                    }),
                ])
            }
            Rolled::Refused(refusal) => Err(refusal),
            Rolled::Payables { note, owed, steps } => {
                // What the retry paid is published first; a book still owed then refuses the
                // round, so the commit says why nothing was rolled.
                let mut steps: Vec<Step> = steps
                    .iter()
                    .filter_map(|step| self.recovered(step))
                    .collect();
                if owed {
                    steps.push(Step::Refused(BackendRefusal {
                        reason: note,
                        rule: "payable_owed".into(),
                        live_limit: None,
                    }));
                }
                Ok(steps)
            }
        }
    }

    fn credited(&mut self, available: i64) {
        let _ = available;
        if let Some(table) = self.table.as_mut() {
            table.sync_balance();
        }
    }
}
