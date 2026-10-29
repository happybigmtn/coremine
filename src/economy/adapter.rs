//! The adapter contract every game pack follows (D76; ticket 18).
//!
//! - The economy owns the balance: the casino holds one [`Wallet`] and every table shares it.
//!   A table's balance is a view, the player's available CHIPS minus that table's
//!   reservations; placing, undoing, clearing, doubling and rebetting move reservations only
//!   and write nothing.
//! - [`Wallet::play`] runs inside the call that draws the outcome: it validates the book with
//!   the game's `validate_book` hook, quotes it, commits it (`accepted` or `refused`), draws,
//!   and settles the gross the game's own rules compute (`settled`, then `finalized`). The
//!   reveal only projects what the journal already holds.
//! - A book whose settlement fails after acceptance is a [`Payable`] (ECONOMY §11
//!   "Payables"): its stake stays locked in the open book, and the table settles that same
//!   book with [`Wallet::settle_payable`] before it commits anything else.
//! - Capture replays and free hands hold no wallet, so they draw no chance and emit nothing.
#[path = "adapter/blackjack.rs"]
mod blackjack;
pub(crate) use blackjack::BlackjackRestore;
#[path = "adapter/dragon.rs"]
mod dragon;
#[path = "adapter/native.rs"]
mod native;
pub(crate) mod run_control;
pub use dragon::DragonReceipt;
#[path = "adapter/baccarat.rs"]
mod baccarat;
pub use baccarat::BaccaratReceipt;
#[path = "adapter/boosted.rs"]
mod boosted;
pub use boosted::BoostedReceipt;
pub use native::{NativeBalances, NativePlay, NativeReceipt, NativeRecovery, NativeRecoveryStage};

use crate::economy::{
    admission::{LiveLimit, Wager},
    journal::{
        events::{RefusalReason, StakeKind},
        exposure::OpenCarry,
    },
    owner::{Commitment, Economy, EconomyError, Payout},
    quote::{
        types::{GameId, Quote, QuoteRequest, Target},
        validate::{InvalidBook, ValidateBook},
        QuoteError,
    },
    run_pricing::RunPolicy,
    run_session::{RunError, RunRound, RunStop},
    units::{AccountId, BookId, CarryMultiplier, Cents, DrawKey, RunId},
};
use std::{
    cell::{Ref, RefCell, RefMut},
    collections::BTreeSet,
    rc::Rc,
};

/// The player's one CHIPS wallet: a shared handle on the casino's [`Economy`] (D80).
#[derive(Clone, Debug)]
pub struct Wallet {
    economy: Rc<RefCell<Economy>>,
    account: AccountId,
}

/// What committing a book did.
#[derive(Debug)]
pub enum Play<T> {
    /// Accepted, drawn, settled and finalized in one call.
    Settled {
        book: BookId,
        outcome: T,
        gross: Cents,
        payout: Payout,
    },
    /// Refused before the draw; nothing was drawn and no balance moved.
    Refused(RefusalReason),
    /// Accepted and drawn, but settling failed: the book stays open with its stake locked.
    Unsettled { outcome: T, payable: Payable },
}

/// A drawn book the economy has not settled yet; its gross is owed to the player.
#[derive(Debug)]
pub struct Payable {
    pub book: BookId,
    pub gross: Cents,
    /// The Lightning Blackjack carry the drawn round earned, booked when it settles.
    pub carry: Option<CarryMultiplier>,
    /// Why the last attempt to settle it failed.
    pub error: EconomyError,
}

impl Payable {
    /// The status-line text of a payable.
    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "Economy error: book {} drawn but not settled ({}) · {} owed · Space settles it",
            self.book.0, self.error, self.gross
        )
    }
}

/// Why a table could not preview a quote.
#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    #[error("this table holds no wallet (a capture replay or a standalone table)")]
    Detached,
    #[error(transparent)]
    Quote(#[from] QuoteError),
}

impl Wallet {
    #[must_use]
    pub fn new(economy: Economy) -> Self {
        let account = economy.player();
        Self {
            economy: Rc::new(RefCell::new(economy)),
            account,
        }
    }

    /// A seat for an existing account on this same economy and journal.
    ///
    /// # Errors
    ///
    /// The account has not been opened.
    pub fn for_account(&self, account: AccountId) -> Result<Self, EconomyError> {
        if !self.economy().state().accounts.contains_key(&account) {
            return Err(EconomyError::UnknownAccount(account));
        }
        Ok(Self {
            economy: Rc::clone(&self.economy),
            account,
        })
    }

    /// The immutable account whose balance and paid rights this seat uses.
    #[must_use]
    pub fn account(&self) -> AccountId {
        self.account
    }

    /// Read access to the economy and its journal.
    ///
    /// # Panics
    ///
    /// If the economy is already mutably borrowed, which no adapter call leaves behind.
    #[must_use]
    pub fn economy(&self) -> Ref<'_, Economy> {
        self.economy.borrow()
    }

    /// Command access to the economy (deposits, withdrawals, scripted tests).
    ///
    /// # Panics
    ///
    /// If the economy is already borrowed, which no adapter call leaves behind.
    #[must_use]
    pub fn economy_mut(&self) -> RefMut<'_, Economy> {
        self.economy.borrow_mut()
    }

    /// Spendable CHIPS: journal cash less this owner's active Run reservation.
    #[must_use]
    pub fn available(&self) -> Cents {
        let economy = self.economy();
        economy.spendable(self.account).unwrap_or(Cents::ZERO)
    }

    /// Validates and quotes `request` without committing it (for bet-menu quote rows).
    ///
    /// # Errors
    ///
    /// The game hook refuses the book, or the quote service cannot price it.
    pub fn preview(
        &self,
        request: &QuoteRequest,
        rules: &impl ValidateBook,
    ) -> Result<Quote, QuoteError> {
        self.economy().quotes().quote_valid(request, rules)
    }

    /// The live single-bettor limit of `wager` on the next draw (ECONOMY §3.4 "Published
    /// limits"), with the game's `validate_book` hook for A7.
    ///
    /// # Errors
    ///
    /// The wager cannot be priced, or the state overflows.
    pub fn live_limit(
        &self,
        wager: &Wager,
        rules: &dyn ValidateBook,
    ) -> Result<LiveLimit, EconomyError> {
        let economy = self.economy();
        economy.live_limit_for(
            self.account,
            wager,
            &next_draw(&economy, wager.game)?,
            Some(rules),
        )
    }

    /// Reads the live limit at the table's pending contract draw without changing state.
    /// # Errors
    /// The wager cannot be priced or the state arithmetic overflows.
    pub fn live_limit_at(
        &self,
        wager: &Wager,
        rules: &dyn ValidateBook,
        draw: &DrawKey,
    ) -> Result<LiveLimit, EconomyError> {
        let economy = self.economy();
        economy.live_limit_for(self.account, wager, draw, Some(rules))
    }

    /// Checks a preview against current admission without writing a refusal or a book.
    /// # Errors
    /// The quote or current admission state is invalid.
    pub fn preflight(
        &self,
        quote: &Quote,
        rules: &dyn ValidateBook,
    ) -> Result<crate::economy::admission::Verdict, EconomyError> {
        let draw = next_draw(&self.economy(), quote.terms.game)?;
        self.preflight_at(quote, rules, &draw)
    }

    /// Checks admission at the table's existing draw key without changing any state.
    /// # Errors
    /// The quote or current admission state is invalid.
    pub fn preflight_at(
        &self,
        quote: &Quote,
        rules: &dyn ValidateBook,
        draw: &DrawKey,
    ) -> Result<crate::economy::admission::Verdict, EconomyError> {
        let economy = self.economy();
        economy.ensure_ready()?;
        let book = crate::economy::owner::BookRequest {
            account: self.account,
            request: QuoteRequest::from_terms(&quote.terms)?,
            quote: quote.clone(),
            draw_key: draw.clone(),
            run: None,
        };
        let verdict = crate::economy::admission::decide(
            economy.state(),
            economy.quotes(),
            &book,
            Some(rules),
        )?;
        economy.reservation_verdict(&book, verdict, Cents::ZERO)
    }

    /// Commits `request` and, once accepted, draws with `draw` and settles the gross it
    /// returns, all in this call (ECONOMY §11 "Settle at the draw").
    ///
    /// A failure after acceptance is not an error: it returns [`Play::Unsettled`].
    ///
    /// # Errors
    ///
    /// A commit or clock failure; no outcome is drawn. A failed durable append may leave
    /// acceptance uncertain and requires strict log reopen before further commands.
    pub fn play<T>(
        &self,
        request: QuoteRequest,
        rules: &impl ValidateBook,
        draw: impl FnOnce() -> (T, Cents),
    ) -> Result<Play<T>, EconomyError> {
        Ok(self.finish_play(self.commit(request, rules)?, draw))
    }

    fn finish_play<T>(&self, commitment: Commitment, draw: impl FnOnce() -> (T, Cents)) -> Play<T> {
        match commitment {
            Commitment::Refused(reason) => Play::Refused(reason),
            Commitment::Accepted(book) => {
                let (outcome, gross) = draw();
                match self.economy_mut().settle(book, gross) {
                    Ok(payout) => Play::Settled {
                        book,
                        outcome,
                        gross,
                        payout,
                    },
                    Err(error) => Play::Unsettled {
                        outcome,
                        payable: Payable {
                            book,
                            gross,
                            carry: None,
                            error,
                        },
                    },
                }
            }
        }
    }

    /// Reserves an immutable Run on this seat using the actual owner clock and funds.
    /// # Errors
    /// Whole-Run preparation fails; no Run refusal or book is journaled.
    pub fn start_run(&self, request: &QuoteRequest, policy: &RunPolicy) -> Result<RunId, RunError> {
        self.economy_mut().start_run(self.account, request, policy)
    }

    /// Cancels future rounds, leaving every accepted book and owed payout intact.
    /// # Errors
    /// The existing Run projection is invalid.
    pub fn stop_run(&self) -> Result<Option<RunStop>, RunError> {
        self.economy_mut().stop_run(self.account)
    }

    /// The next unplayed round capability; never draws or commits a book.
    /// # Errors
    /// A prior round awaits settlement, or live terms are no longer the priced policy.
    pub fn next_run_round(&self) -> Result<Option<RunRound>, RunError> {
        self.economy_mut().next_run_round(self.account)
    }

    /// Uses the ordinary commit/draw/settle path for one owner-issued Run round.
    /// # Errors
    /// The capability is foreign, stale, or current admission fails before the draw.
    pub fn play_run_round<T>(
        &self,
        token: RunRound,
        rules: &impl ValidateBook,
        draw: impl FnOnce() -> (T, Cents),
    ) -> Result<Play<T>, RunError> {
        if token.account != self.account {
            return Err(RunError::WrongToken);
        }
        let committed = self.economy_mut().commit_run_round(token, rules)?;
        Ok(self.finish_play(committed, draw))
    }

    /// Validates, quotes and commits `request` on a draw key of its own (`accepted` or
    /// `refused`), for a book whose outcome is drawn over several calls (Blackjack: the deal,
    /// the decisions and the dealer's completion).
    ///
    /// # Errors
    ///
    /// An economy failure before acceptance; nothing was accepted.
    pub fn commit(
        &self,
        request: QuoteRequest,
        rules: &impl ValidateBook,
    ) -> Result<Commitment, EconomyError> {
        let mut economy = self.economy_mut();
        let player = self.account;
        let draw_key = next_draw(&economy, request.game)?;
        economy.submit(player, request, rules, draw_key)
    }

    /// Adds a contingent stake (split, double, insurance) to an open book (`stake_added`).
    ///
    /// # Errors
    ///
    /// The amount exceeds the book's priced contingent stake or the available CHIPS, or the
    /// economy cannot write the event; nothing was added.
    pub fn add_stake(
        &self,
        book: BookId,
        amount: Cents,
        kind: StakeKind,
    ) -> Result<(), EconomyError> {
        self.economy_mut().add_stake(book, amount, kind)
    }

    /// The contingent stake `book` can still take: its priced ceiling less what it holds.
    #[must_use]
    pub fn contingent_room(&self, book: BookId) -> Cents {
        self.economy()
            .state()
            .books
            .get(&book)
            .and_then(|record| record.max_contingent_stake.checked_sub(record.added_stake))
            .unwrap_or(Cents::ZERO)
    }

    /// Settles an open book with the gross its drawn outcome returns, then finalizes it.
    ///
    /// # Errors
    ///
    /// As [`Economy::settle`]; the book stays open and its gross is owed.
    pub fn settle(&self, book: BookId, gross: Cents) -> Result<Payout, EconomyError> {
        self.economy_mut().settle(book, gross)
    }

    /// [`Wallet::settle`] for a Lightning Blackjack round, booking the carry it earned
    /// ([`Economy::settle_carrying`]).
    ///
    /// # Errors
    ///
    /// As [`Economy::settle_carrying`]; the book stays open and its gross is owed.
    pub fn settle_carrying(
        &self,
        book: BookId,
        gross: Cents,
        earned: Option<CarryMultiplier>,
    ) -> Result<Payout, EconomyError> {
        self.economy_mut().settle_carrying(book, gross, earned)
    }

    /// Emits every hour end and daily close the clock has passed, so a table between rounds
    /// sees the closes that ran out a carry's life (ECONOMY §3.10 "Time").
    ///
    /// # Errors
    ///
    /// As [`Economy::tick`]: the clock is behind a closed boundary, or a boundary event is
    /// refused.
    pub fn tick(&self) -> Result<(), EconomyError> {
        self.economy_mut().tick()
    }

    /// The player's open Lightning Blackjack carry and the epochs of life it has left
    /// (ECONOMY §14): 7 in its fee round's epoch, 1 in its last.
    #[must_use]
    pub fn open_carry(&self) -> Option<(OpenCarry, u32)> {
        let economy = self.economy();
        let state = economy.state();
        let open = *state.exposure.carries.get(&self.account)?;
        let left = open
            .forfeit_at
            .0
            .checked_sub(state.clock.open_epoch.0)
            .map_or(0, |days| days + 1);
        Some((open, left))
    }

    /// Settles a payable's book with its drawn gross, then finalizes it.
    ///
    /// # Errors
    ///
    /// The economy still cannot settle it; the payable stays owed.
    pub fn settle_payable(&self, payable: &Payable) -> Result<Payout, EconomyError> {
        self.economy_mut()
            .resume_settlement(payable.book, payable.gross, payable.carry)
    }
}

/// The draw key of the next book at `game`: the game and the journal's next sequence.
fn next_draw(economy: &Economy, game: GameId) -> Result<DrawKey, EconomyError> {
    let next = economy.journal().head().map_or(1, |(seq, _)| seq.0 + 1);
    Ok(DrawKey::new(format!("{game}:draw:{next}"))?)
}

/// The `validate_book` hook of a table whose rules are a stake quantum (also the minimum),
/// a maximum per target and a table maximum over the whole book (A7).
pub struct TargetLimits<F> {
    pub game: GameId,
    pub quantum: Cents,
    pub table_limit: Cents,
    /// The maximum stake of a roster target; `None` for a target the table does not offer.
    pub limit_of: F,
}

impl<F> TargetLimits<F> {
    fn check_stake(&self, leg: usize, stake: Cents, maximum: Cents) -> Result<(), InvalidBook> {
        if stake < self.quantum {
            return Err(InvalidBook::BelowMinimum {
                leg,
                stake,
                minimum: self.quantum,
            });
        }
        if stake.0 % self.quantum.0 != 0 {
            return Err(InvalidBook::StakeQuantum {
                leg,
                stake,
                quantum: self.quantum,
            });
        }
        if stake > maximum {
            return Err(InvalidBook::AboveMaximum {
                leg,
                stake,
                maximum,
            });
        }
        Ok(())
    }
}

impl<F: Fn(&str, Target) -> Option<Cents>> ValidateBook for TargetLimits<F> {
    fn validate_book(&self, request: &QuoteRequest) -> Result<(), InvalidBook> {
        if request.game != self.game {
            return Err(InvalidBook::Rule(format!(
                "a {} book cannot be played at the {} table",
                request.game, self.game
            )));
        }
        let mut targets = BTreeSet::new();
        let mut total = Cents::ZERO;
        for (leg, wager) in request.legs.iter().enumerate() {
            let maximum = (self.limit_of)(&wager.family, wager.target).ok_or_else(|| {
                InvalidBook::Rule(format!(
                    "leg {leg}: {} {:?} is not on this table",
                    wager.family, wager.target
                ))
            })?;
            if !targets.insert((wager.family.as_str(), wager.target)) {
                return Err(InvalidBook::Rule(format!(
                    "leg {leg}: {} {:?} appears twice",
                    wager.family, wager.target
                )));
            }
            self.check_stake(leg, wager.stake, maximum)?;
            total = total.checked_add(wager.stake).unwrap_or(Cents(i64::MAX));
        }
        if total > self.table_limit {
            return Err(InvalidBook::AboveTableMaximum {
                stake: total,
                maximum: self.table_limit,
            });
        }
        Ok(())
    }
}

/// The status-line text of a refusal (the full copy of CLIENT §5.8 is ticket 25).
#[must_use]
pub fn refusal_text(reason: RefusalReason) -> String {
    refusal_text_with(reason, None)
}

/// The status-line text of a refusal, naming `detail` after the rule when the table knows
/// why the rule bound (a Mega Ball book whose shared cap can bind, ticket 24).
#[must_use]
pub fn refusal_text_with(reason: RefusalReason, detail: Option<&str>) -> String {
    let text = refusal_reason(reason);
    match detail {
        Some(detail) => format!("Refused before spin: {text}: {detail} · chips stay on the table"),
        None => format!("Refused before spin: {text} · chips stay on the table"),
    }
}

/// The short name of a refusal reason on the status line.
#[must_use]
pub fn refusal_reason(reason: RefusalReason) -> &'static str {
    match reason {
        RefusalReason::A1 => "A1 single-book profit",
        RefusalReason::A2 => "A2 table hour",
        RefusalReason::A3 => "A3 house hour",
        RefusalReason::A4 => "A4 open exposure",
        RefusalReason::A5 => "A5 variance",
        RefusalReason::A6 => "A6 Lundberg",
        RefusalReason::A7 => "A7 table maximum",
        RefusalReason::A8 => "A8 not offered for value",
        RefusalReason::StaleQuote => "quote is stale, requote",
        RefusalReason::QuoteOverflow => "quote overflow",
        RefusalReason::InvalidBook => "the book fails the table rules",
        RefusalReason::BelowMinimumStake => "below the minimum stake",
        RefusalReason::InsufficientBalance => "insufficient balance",
        RefusalReason::AdmissionHalted => "admission halted",
        RefusalReason::EntropyUnavailable => "entropy unavailable",
        RefusalReason::FundingShortage => "funding shortage",
        RefusalReason::CloseOverdue => "close overdue",
    }
}
