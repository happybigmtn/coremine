//! Meridian Dragon Tiger's hand on the local ledger (spec "The slot and the module"; ADR
//! DT-0001, DT-0002): the identity's one Dragon shoe, recovered at open from the economy's own
//! receipts, and one hand played through the economy's recoverable Dragon path
//! (`Wallet::play_recoverable_dragon`), exactly as the terminal plays it
//! (`src/dragon_tiger/app.rs` `play`). The module never calls `prepare_round` or `deal_round`.
//!
//! Everything public is built from the rule crate's answers: the staged transition's two
//! cards, `settle_book`'s rows (through [`super::outcome::public`]) and the table's shoe, read
//! as S3's `ShoeView`. No continuation, shoe order or seed leaves this file.
use super::{
    book::{BookModel, Stakes},
    outcome,
    roads::hand_number_refusal,
};
use crate::{
    backend::BackendRefusal,
    cards::{CardFamily, ShoeView},
    protocol::{PublicBook, Refusal},
    seat::{rule_name, Step, TableSeat},
};
use craps_terminal::{
    dragon_tiger::{
        economy,
        rules::{continuation::ShoeContinuation, Bet, Round, Table, DECKS},
    },
    economy::{
        adapter::{
            refusal_reason, DragonReceipt, NativeRecovery, NativeRecoveryStage, Payable, Play,
        },
        admission::Verdict,
        journal::events::RefusalReason,
        quote::types::{QuoteRequest, Target},
        units::BookId,
    },
};
use std::collections::BTreeMap;

/// The shared card family, in the suit order the rule crate deals.
pub const FAMILY: CardFamily = CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS;

/// Cards in a fresh shoe.
const SHOE_CARDS: u32 = 416;

/// Placeholder offsets from the Commit, in milliseconds, in the hand's order (DT-07 replaces
/// them with the measured cadence): Dragon face up, Tiger face up, the result, the credit beat
/// (an ordinary closing `shoe`) and the camera home (a new shoe's closing `shoe`).
pub mod offsets {
    pub const DRAGON_LAND: u64 = 400;
    pub const TIGER_LAND: u64 = 1_275;
    pub const DRAGON: u64 = 865;
    pub const TIGER: u64 = 1_580;
    pub const RESULT: u64 = 2_170;
    pub const CREDIT: u64 = 4_170;
    pub const NEW_SHOE: u64 = 4_705;
}

/// What stops the next commit, if anything.
#[derive(Debug)]
pub enum Hold {
    /// Nothing: the shoe is the economy's.
    Clear,
    /// A dealt hand the economy accepted and could not settle: its gross is owed. The core
    /// holds the hand's round committed (seam S2-recovery), so bets stay closed, and the next
    /// commit is the round's [`catch_up`]: `resume_dragon` settles the hand under its own
    /// intent, or the commit is refused `payable_owed` and the hand stays owed.
    Owed(Payable),
    /// The last commit failed inside the economy (a stale staged deal, an uncertain append):
    /// the shoe is recovered from the receipts before the next commit. A hand the economy
    /// accepted before the error has no held round to settle it under, so it is never
    /// settled there: the commit is refused `recovery_required` until the table is reopened,
    /// and the opening finishes it (its public tail waits on DT-02 seam request R1).
    Recover,
    /// A book whose chance the economy cannot recover (`OpaqueUnresolved`) or a recovery that
    /// failed: commits are refused `recovery_required` with this text.
    Required(String),
}

/// The financial tail of a hand the economy accepted and could not settle at the time, which
/// `open` finished with `resume_dragon` (no round of this table holds it; the economy's own
/// recovery may already have settled it): the book, what it paid and the balance after it.
/// Its reveal was already public; the tail never repeats it (C9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resumed {
    /// The economy's book of the original acceptance.
    pub book: BookId,
    /// The book as it was staked, read back from the receipt's request.
    pub stakes: Stakes,
    /// The stake the book was charged, so a carrier can state the hand's net.
    pub charge: i64,
    pub gross: i64,
    pub paid_now: i64,
    pub queued: i64,
    /// Each target's gross return: the settlement rows of `settle_book` on the receipt's cards.
    pub returns: PublicBook,
    /// The identity's spendable balance after the payment.
    pub available: i64,
}

impl Resumed {
    fn of(receipt: &DragonReceipt, available: i64) -> Result<Self, String> {
        let stakes = recovered_book(&receipt.request)
            .ok_or("the receipt's legs are not Dragon Tiger bets")?;
        let charge = stakes
            .values()
            .try_fold(0_i64, |sum, stake| sum.checked_add(*stake))
            .ok_or("the receipt's stake overflows")?;
        let after = receipt.transition.after();
        let hand = hand_number(after.cards_dealt()).map_err(|refusal| refusal.reason)?;
        let public = outcome::public(
            after.generation(),
            hand,
            receipt.transition.round(),
            &stakes,
        )
        .map_err(|refusal| refusal.reason)?;
        Ok(Self {
            book: receipt.book,
            stakes,
            charge,
            gross: receipt.gross.0,
            paid_now: receipt.payout.paid_now.0,
            queued: receipt.payout.queued.0,
            returns: outcome::returns(&public),
            available,
        })
    }

    /// The tail as the opening's steps: `settled`, naming the recovered book (it is no round's
    /// own accepted book), then `credited`.
    #[must_use]
    pub fn steps(&self) -> Vec<Step> {
        tail(
            Some(self.book.0.to_string()),
            self.gross,
            self.paid_now,
            self.queued,
            self.available,
        )
    }
}

/// A settled hand's financial tail: `settled` (`book_id` names a book that is not the round's
/// own accepted book), then `credited` with the spendable balance after it.
fn tail(
    book_id: Option<String>,
    gross: i64,
    paid_now: i64,
    queued: i64,
    available: i64,
) -> Vec<Step> {
    vec![
        Step::Settled {
            book_id,
            gross,
            paid_now,
            queued,
            offset_ms: None,
        },
        Step::Credited {
            available,
            offset_ms: None,
        },
    ]
}

/// The table as `open` finds it.
pub struct Opened {
    pub table: Table,
    pub hold: Hold,
    /// The recovered hand's financial tail, when open finished one (`resume_dragon`).
    pub resumed: Option<Resumed>,
}

/// The public number (1..=208) of the hand that leaves `cards_dealt` cards dealt from its
/// shoe, checked before any money moves.
///
/// # Errors
/// `invalid_outcome` when the count names no hand of an eight-deck shoe.
pub fn hand_number(cards_dealt: usize) -> Result<u32, Refusal> {
    let hand = u32::try_from(cards_dealt / 2).unwrap_or(u32::MAX);
    match hand_number_refusal(hand) {
        Some(reason) => Err(Refusal::new("invalid_outcome", reason, None)),
        None => Ok(hand),
    }
}

/// The refusal of a commit while `payable` is owed: nothing moves until it is settled.
#[must_use]
pub fn owed(payable: &Payable) -> Refusal {
    Refusal::new(
        "payable_owed",
        format!(
            "Hand {} was dealt but not settled ({}); {} is owed and is settled before the next \
             hand",
            payable.book.0,
            payable.error,
            super::book::amount(payable.gross.0)
        ),
        None,
    )
}

fn economy_error(error: impl std::fmt::Display) -> Refusal {
    Refusal::new("economy_error", format!("Economy error: {error}"), None)
}

fn recovery_required(reason: impl Into<String>) -> Refusal {
    Refusal::new("recovery_required", reason, None)
}

/// The book of a receipt's request, legs mapped back to bets by the economy's families.
fn recovered_book(request: &QuoteRequest) -> Option<BTreeMap<Bet, i64>> {
    let mut book = BTreeMap::new();
    for leg in &request.legs {
        let bet = Bet::ALL
            .into_iter()
            .find(|bet| economy::family(*bet) == leg.family && leg.target == Target::None)?;
        let stake: &mut i64 = book.entry(bet).or_default();
        *stake = stake.checked_add(leg.stake.0)?;
    }
    Some(book)
}

/// A table continuing `after`, with `last` as the book REBET repeats.
fn continued(after: &ShoeContinuation, last: Option<BTreeMap<Bet, i64>>) -> Result<Table, String> {
    let mut table = Table::new(after.origin_seed());
    table
        .restore_continuation(after)
        .map_err(|error| error.to_string())?;
    table.last_book = last.unwrap_or_default();
    Ok(table)
}

/// The identity's Dragon shoe (ADR DT-0001): a new one from the next table-chance seed when
/// the economy holds no Dragon hand of this identity, else the latest receipt's continuation
/// (a hand accepted but unsettled is finished first, without a second reveal).
#[must_use]
pub fn open(seat: &mut TableSeat) -> Opened {
    match seat.wallet().dragon_recovery() {
        Ok(recovery) => restore(seat, &recovery),
        Err(error) => Opened {
            table: Table::new(0),
            hold: Hold::Required(unavailable(&error)),
            resumed: None,
        },
    }
}

/// Why a table whose recovery the ledger cannot read waits.
fn unavailable(error: &impl std::fmt::Display) -> String {
    format!("Recovery unavailable: {error} · the table waits for the ledger")
}

/// The table `recovery` leaves this identity (see [`open`]).
fn restore(seat: &mut TableSeat, recovery: &NativeRecovery) -> Opened {
    let wallet = seat.wallet().clone();
    match *recovery {
        NativeRecovery::None => Opened {
            table: Table::new(seat.chance().next_seed()),
            hold: Hold::Clear,
            resumed: None,
        },
        NativeRecovery::OpaqueUnresolved { book } => Opened {
            table: Table::new(0),
            hold: Hold::Required(opaque(book)),
            resumed: None,
        },
        NativeRecovery::Recoverable { book, stage, .. } => {
            let finalized = stage == NativeRecoveryStage::Finalized;
            let receipt = if finalized {
                wallet.finalized_dragon_receipt(book)
            } else {
                wallet.resume_dragon(book)
            };
            let restored = receipt.map_err(|e| e.to_string()).and_then(|receipt| {
                let table =
                    continued(receipt.transition.after(), recovered_book(&receipt.request))?;
                let resumed = if finalized {
                    None
                } else {
                    Some(Resumed::of(&receipt, seat.available())?)
                };
                Ok((table, resumed))
            });
            match restored {
                Ok((table, resumed)) => Opened {
                    table,
                    hold: Hold::Clear,
                    resumed,
                },
                Err(error) => Opened {
                    table: Table::new(0),
                    hold: Hold::Required(unrecovered(book, &error)),
                    resumed: None,
                },
            }
        }
    }
}

/// Why a book whose chance the economy cannot recover holds the table.
fn opaque(book: BookId) -> String {
    format!(
        "Book {} has no recoverable shoe · its stake stays locked",
        book.0
    )
}

/// Why a book whose receipt could not be restored holds the table.
fn unrecovered(book: BookId, error: &impl std::fmt::Display) -> String {
    format!(
        "Book {} could not be recovered: {error} · reopen the table",
        book.0
    )
}

/// The shoe's public view (ADR DT-0002): `unseen` is the composition the next hand is quoted
/// on (`next_coup_shoe`); after a shoe's last hand the view names the next shoe (its number,
/// 416 remaining, a fresh composition) with `cut_reached` set: the next hand starts it.
///
/// # Errors
/// The table's own shoe failed its continuation check.
pub fn view(table: &Table) -> Result<ShoeView, Refusal> {
    let before = table
        .prepare_continuation()
        .map_err(economy_error)?
        .before()
        .clone();
    let dealt = u32::try_from(before.cards_dealt()).unwrap_or(SHOE_CARDS);
    let generation = u32::try_from(before.generation()).unwrap_or(u32::MAX);
    let exhausted = dealt >= SHOE_CARDS;
    let (shoe, dealt) = if exhausted {
        (generation.saturating_add(1), 0)
    } else {
        (generation, dealt)
    };
    Ok(ShoeView {
        decks: DECKS,
        remaining: SHOE_CARDS - dealt,
        dealt,
        burned: 0,
        burn_card: None,
        cut_reached: exhausted,
        shoe,
        unseen: FAMILY.unseen(&table.next_coup_shoe()),
    })
}

/// The quote request of `model`'s book on the composition its next hand is dealt from.
#[must_use]
pub fn request(model: &BookModel) -> QuoteRequest {
    economy::request(model.stakes(), model.table().next_coup_shoe())
}

/// The steps of a commit the recovered shoe refuses (DT-21): its public view, then the
/// refusal `quote_changed`. The book stays, and its quote must be renewed on the shoe now
/// shown before a hand is dealt.
///
/// # Errors
/// The recovered table's shoe failed its continuation check.
pub fn requoted(table: &Table) -> Result<Vec<Step>, Refusal> {
    Ok(vec![
        Step::Shoe {
            view: view(table)?,
            offset_ms: None,
        },
        Step::Refused(BackendRefusal {
            reason: "The shoe was recovered; quote the book again before dealing".into(),
            rule: "quote_changed".into(),
            live_limit: None,
        }),
    ])
}

/// The economy's refusal of a book, in the table's words (C4).
#[must_use]
pub fn refused(reason: RefusalReason) -> Step {
    Step::Refused(BackendRefusal {
        reason: format!(
            "Refused before the deal: {} · chips stay on the table",
            refusal_reason(reason)
        ),
        rule: rule_name(reason),
        live_limit: None,
    })
}

/// The rest of the held hand (seam S2-recovery's `GameModule::catch_up`): settles the owed
/// hand with `resume_dragon` and returns its financial tail for the round that dealt it,
/// `settled` (that round's own book, whose charge the core holds) and `credited`. Never its
/// reveal again (C9): its cards, outcome and shoe were public when it was dealt. `None` when
/// no hand is owed.
///
/// # Errors
/// `payable_owed` while the economy still cannot settle the hand, which stays owed; nothing
/// is journaled then.
pub fn catch_up(
    seat: &TableSeat,
    model: &mut BookModel,
    hold: &mut Hold,
) -> Option<Result<Vec<Step>, Refusal>> {
    let Hold::Owed(payable) = hold else {
        return None;
    };
    Some(match seat.wallet().resume_dragon(payable.book) {
        Ok(receipt) => {
            // The economy has paid: the tail is stated from its receipt alone, so a paid hand
            // always closes its round.
            *hold = Hold::Clear;
            let available = seat.available();
            model.observe_spendable(available);
            Ok(tail(
                None,
                receipt.gross.0,
                receipt.payout.paid_now.0,
                receipt.payout.queued.0,
                available,
            ))
        }
        Err(error) => {
            payable.error = error;
            Err(owed(payable))
        }
    })
}

/// Clears what holds the next commit without paying anything: recovers the shoe after an
/// economy error. An owed hand is settled only by its own round's [`catch_up`]; a hand the
/// economy accepted before an error is left for [`open`].
///
/// # Errors
/// `payable_owed` while a hand is owed; `recovery_required` while the shoe cannot be
/// recovered or an accepted hand waits for the table to reopen.
pub fn clear(seat: &mut TableSeat, model: &mut BookModel, hold: &mut Hold) -> Result<(), Refusal> {
    match hold {
        Hold::Clear => Ok(()),
        Hold::Owed(payable) => Err(owed(payable)),
        Hold::Required(reason) => Err(recovery_required(reason.clone())),
        Hold::Recover => {
            let recovery = match seat.wallet().dragon_recovery() {
                Ok(recovery) => recovery,
                Err(error) => {
                    let reason = unavailable(&error);
                    *hold = Hold::Required(reason.clone());
                    return Err(recovery_required(reason));
                }
            };
            match recovery {
                // A failed first admission has no receipt to restore. Keep its original
                // staged shoe: drawing a new seed here would change a refused hand.
                NativeRecovery::None => {
                    *hold = Hold::Clear;
                    model.observe_spendable(seat.available());
                    return Ok(());
                }
                // The economy accepted a hand before the error. Settling it here would pay a
                // hand whose `settled` and `credited` this commit cannot publish (its intent
                // was refused, so no round holds it): reopening settles it instead.
                NativeRecovery::Recoverable { book, stage, .. }
                    if stage != NativeRecoveryStage::Finalized =>
                {
                    return Err(recovery_required(format!(
                        "Book {} was accepted by the ledger and is not settled · reopen the \
                         table to settle it",
                        book.0
                    )));
                }
                _ => {}
            }
            // Only a finalized or opaque recovery reaches here: restoring it pays nothing. The
            // recovered shoe continues the live table, so its book and undo history stay.
            let restored = match recovery {
                NativeRecovery::Recoverable { book, .. } => seat
                    .wallet()
                    .finalized_dragon_receipt(book)
                    .map_err(|error| error.to_string())
                    .and_then(|receipt| {
                        model.restore_continuation(
                            receipt.transition.after(),
                            recovered_book(&receipt.request).unwrap_or_default(),
                        )
                    })
                    .map_err(|error| unrecovered(book, &error)),
                NativeRecovery::OpaqueUnresolved { book } => Err(opaque(book)),
                NativeRecovery::None => Ok(()),
            };
            if let Err(reason) = restored {
                *hold = Hold::Required(reason.clone());
                return Err(recovery_required(reason));
            }
            model.observe_spendable(seat.available());
            *hold = Hold::Clear;
            Ok(())
        }
    }
}

/// Plays the committed book of `model`: one hand on the identity's shoe through
/// `play_recoverable_dragon`, its steps in the order of ADR DT-0002. An owed hand is never
/// settled here: its tail belongs to the round that dealt it ([`catch_up`]), so the hand is
/// refused `payable_owed` without paying.
/// A book another table left owed on the seat is settled first (the seat's cross-game payable
/// rule), and while it cannot be, nothing is dealt.
///
/// # Errors
/// A refusal before anything was accepted or paid: `payable_owed`, `recovery_required`,
/// `economy_error` (the book stays and the shoe is recovered before the next commit).
pub fn play(
    seat: &mut TableSeat,
    model: &mut BookModel,
    hold: &mut Hold,
) -> Result<Vec<Step>, Refusal> {
    // The seat's cross-game payable rule: a book another table left owed is settled first,
    // and while it cannot be, nothing is dealt (`payable_owed`).
    seat.settle_owed()?;
    clear(seat, model, hold)?;
    deal(seat, model, hold)
}

/// One hand on a clear table.
fn deal(
    seat: &mut TableSeat,
    model: &mut BookModel,
    hold: &mut Hold,
) -> Result<Vec<Step>, Refusal> {
    let prepared = model
        .table()
        .prepare_continuation()
        .map_err(economy_error)?;
    // The hand's public number is checked before the economy moves any money.
    let hand = hand_number(prepared.after().cards_dealt())?;
    let request = economy::request(model.stakes(), prepared.quote_shoe());
    let wallet = seat.wallet().clone();
    let quote = wallet
        .economy()
        .quotes()
        .quote(&request)
        .map_err(|error| Refusal::new("unpriced", error.to_string(), None))?;
    // Preview through the same economy admission function, preserving a refused book
    // without appending a financial refusal or consuming its staged shoe.
    if let Verdict::Refuse { reason, live_limit } = wallet
        .preflight(&quote, &economy::rules())
        .map_err(economy_error)?
    {
        let mut refusal = refused(reason);
        if let Step::Refused(detail) = &mut refusal {
            detail.live_limit = live_limit.map(|amount| amount.0);
        }
        return Ok(vec![refusal]);
    }
    let played = match wallet.play_recoverable_dragon(request, prepared.clone()) {
        Ok(played) => played,
        Err(error) => {
            *hold = Hold::Recover;
            return Err(Refusal::new(
                "economy_error",
                format!("Economy error: {error} · the shoe is recovered before the next hand"),
                None,
            ));
        }
    };
    let (book, settled) = match played {
        Play::Refused(reason) => return Ok(vec![refused(reason)]),
        Play::Settled {
            book,
            gross,
            payout,
            ..
        } => (
            book,
            Some(Step::Settled {
                book_id: None,
                gross: gross.0,
                paid_now: payout.paid_now.0,
                queued: payout.queued.0,
                offset_ms: None,
            }),
        ),
        Play::Unsettled { payable, .. } => {
            let book = payable.book;
            *hold = Hold::Owed(payable);
            (book, None)
        }
    };
    let round = match model.install(&prepared) {
        Ok(round) => round,
        Err(error) => {
            *hold = Hold::Recover;
            return Err(economy_error(error));
        }
    };
    let public = outcome::public(prepared.after().generation(), hand, round, model.stakes())?;
    let returns: PublicBook = outcome::returns(&public);
    model
        .settle(round)
        .map_err(|error| Refusal::new("invalid_outcome", error, None))?;
    let mut steps = vec![Step::accepted(&quote, book)];
    steps.extend(deal_steps(round)?);
    steps.push(Step::Outcome {
        outcome: public,
        returns,
        offset_ms: offsets::RESULT,
    });
    if let Some(settled) = settled {
        steps.push(settled);
        steps.push(Step::Credited {
            available: seat.available(),
            offset_ms: None,
        });
    }
    let view = view(model.table())?;
    let offset = if view.cut_reached {
        offsets::NEW_SHOE
    } else {
        offsets::CREDIT
    };
    steps.push(Step::Shoe {
        view,
        offset_ms: Some(offset),
    });
    Ok(steps)
}

/// The two card spots follow S3: a face-down arrival and its public turn.
fn deal_steps(round: Round) -> Result<Vec<Step>, Refusal> {
    Ok(vec![
        Step::Dealt {
            spot: "dragon".into(),
            index: 0,
            card: None,
            offset_ms: offsets::DRAGON_LAND,
        },
        Step::Turned {
            spot: "dragon".into(),
            index: 0,
            card: FAMILY
                .card(round.dragon.rank, round.dragon.suit)
                .ok_or_else(|| economy_error("Invalid Dragon card"))?,
            offset_ms: offsets::DRAGON,
        },
        Step::Dealt {
            spot: "tiger".into(),
            index: 0,
            card: None,
            offset_ms: offsets::TIGER_LAND,
        },
        Step::Turned {
            spot: "tiger".into(),
            index: 0,
            card: FAMILY
                .card(round.tiger.rank, round.tiger.suit)
                .ok_or_else(|| economy_error("Invalid Tiger card"))?,
            offset_ms: offsets::TIGER,
        },
    ])
}
