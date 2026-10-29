//! The table seat (ADR 0002) and table chance (ADR 0003): what a table-drawn game plays its
//! round through on the local ledger.
//!
//! A ledger-drawn game hands its book to the backend and reads the lifecycle back. A
//! table-drawn game needs its own chance (a shoe, dice, a card generator) and plays through
//! the same economy calls its terminal game makes, so the backend offers it a [`TableSeat`]:
//! the identity's `Wallet` and its [`TableChance`]. The seat's helpers call the economy and
//! turn its answers into round [`Step`]s in one place, so no game re-derives the `accepted`
//! fields, and they keep the payable rule: a drawn book the economy could not settle is
//! owed, and is settled before the identity's next commit, or that commit is refused
//! `payable_owed`. A native book the economy accepted (its stake debited, its draw frozen)
//! but failed to settle in the same call is held unsettled: the round publishes its
//! acceptance, and the seat settles that same draw ([`TableSeat::resume_native`]) before it
//! plays another native book, which it refuses `round_unsettled` until then.
//!
//! This file names no game; a game's module is the only place that knows which economy call
//! comes after which rule call.
use crate::{
    backend::{BackendRefusal, IdentityId},
    cards::{PublicCard, ShoeView},
    decide::Offer,
    protocol::{PublicBook, Refusal},
};
use craps_terminal::economy::{
    adapter::{
        refusal_reason, NativePlay, NativeRecovery, NativeRecoveryStage, Payable, Play, Wallet,
    },
    journal::events::{EconomicEvent, RefusalReason},
    owner::{Commitment, EconomyError, Payout},
    quote::{
        types::{Quote, QuoteRequest, QuoteTerms},
        validate::ValidateBook,
    },
    run_draw::{NativeInputs, NativeRound},
    units::{AccountId, BookId, CarryMultiplier, Cents},
};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    fmt,
    rc::{Rc, Weak},
};

/// The domain every table-chance seed is derived under.
const DOMAIN: &[u8] = b"edge-table-server-table-chance-v1";

/// The development seed table chance is derived from. It is never serialized, and its
/// `Debug` is redacted, because it fixes every future shoe, roll and card.
pub struct ChanceRoot([u8; 32]);

impl ChanceRoot {
    #[must_use]
    pub fn new(seed: [u8; 32]) -> Self {
        Self(seed)
    }
}

impl fmt::Debug for ChanceRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChanceRoot(<redacted>)")
    }
}

/// Seed `generation` of `identity` at `game`: the first eight bytes, big-endian, of
/// SHA-256(domain ‖ seed ‖ identity ‖ len(game) ‖ game ‖ generation), every integer
/// big-endian (the identity four bytes, the length and the generation eight). A pure
/// function, so a test can rebuild any table's private chance from the development seed.
#[must_use]
pub fn table_seed(seed: &[u8; 32], identity: IdentityId, game: &str, generation: u64) -> u64 {
    let mut hash = Sha256::new();
    hash.update(DOMAIN);
    hash.update(seed);
    hash.update(identity.0.to_be_bytes());
    hash.update((game.len() as u64).to_be_bytes());
    hash.update(game.as_bytes());
    hash.update(generation.to_be_bytes());
    let digest = hash.finalize();
    let mut first = [0_u8; 8];
    first.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(first)
}

/// One identity's chance at one game: each new engine (a table opened, a fresh shoe, a card
/// generator) takes the next generation, from a counter the session keeps per game, so no
/// sequence is dealt twice in a server's life.
pub struct TableChance {
    root: Rc<ChanceRoot>,
    identity: IdentityId,
    game: String,
    next: Rc<Cell<u64>>,
}

impl fmt::Debug for TableChance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TableChance")
            .field("identity", &self.identity)
            .field("game", &self.game)
            .field("next", &self.next.get())
            .finish_non_exhaustive()
    }
}

impl TableChance {
    /// The seed of the next generation, which it takes.
    pub fn next_seed(&mut self) -> u64 {
        let generation = self.next.get();
        self.next.set(generation + 1);
        table_seed(&self.root.0, self.identity, &self.game, generation)
    }
}

/// One step of a table-drawn round, which the core numbers into public events in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// The economy accepted the book on these terms (`accepted`).
    Accepted {
        book_id: String,
        quote_id: String,
        stake: i64,
        fees: i64,
        expected_cost: String,
        credit: String,
        /// The book's max profit, charged to the identity's Σ-max-profit hour.
        max_profit: i64,
        /// The Run round this book is (`<run>:<index>`), if it is one.
        run: Option<String>,
    },
    /// The economy refused the book: it stays on the table and bets reopen (`refused`).
    Refused(BackendRefusal),
    /// The game's own public state (`game_state`), revealed `offset_ms` after the Commit
    /// when it belongs to the reveal.
    GameState {
        state: Value,
        offset_ms: Option<u64>,
    },
    /// A card reached `spot` (`dealt`): face up with its card, or face down (`None`) until a
    /// `Turned` step shows it; revealed `offset_ms` after the Commit.
    Dealt {
        spot: String,
        index: u32,
        card: Option<PublicCard>,
        offset_ms: u64,
    },
    /// A face-down card was turned (`turned`), `offset_ms` after the Commit.
    Turned {
        spot: String,
        index: u32,
        card: PublicCard,
        offset_ms: u64,
    },
    /// The shoe's public view (`shoe`): after a shuffle or a round, revealed `offset_ms`
    /// after the Commit when it belongs to the reveal.
    Shoe {
        view: ShoeView,
        offset_ms: Option<u64>,
    },
    /// The drawn outcome's public form and each target's gross return
    /// (`outcome_determined`), revealed `offset_ms` after the Commit.
    Outcome {
        outcome: Value,
        returns: PublicBook,
        offset_ms: u64,
    },
    /// A book settled (`settled`): `book_id` names it when the round settles a book other
    /// than its one accepted book (several books, or a contract accepted on an earlier
    /// round); `None` is the round's own accepted book. Stamped `offset_ms` after the Commit
    /// when the game's cadence reveals it with the Result.
    Settled {
        book_id: Option<String>,
        gross: i64,
        paid_now: i64,
        queued: i64,
        offset_ms: Option<u64>,
    },
    /// The identity's spendable balance after the round (`credited`), stamped `offset_ms`
    /// after the Commit when the game's cadence reveals it with the Result.
    Credited {
        available: i64,
        offset_ms: Option<u64>,
    },
    /// The layout that rides into the next round, put back after `credited` as
    /// `book_changed {command: "carry"}` (ADR 0006): its book, the targets open ledger books
    /// hold, its total and what is left to place; stamped `offset_ms` after the Commit when
    /// the game's cadence says when bets open.
    Carried {
        book: PublicBook,
        locked: BTreeSet<String>,
        total_bet: i64,
        balance: i64,
        offset_ms: Option<u64>,
    },
    /// The round waits for a decision (`offered`): these offers, at the round's next public
    /// decision revision. A round whose steps end here stays in flight until a `decide`.
    Offered { offers: Vec<Offer> },
    /// A decision added `amount` of principal of `kind` (double, split, insurance) to the
    /// round's book (`stake_added`): read from the economy's acknowledged native
    /// transition (see [`crate::decide::added_stake`]), never a second debit.
    StakeAdded { amount: i64, kind: String },
}

impl Step {
    /// The `accepted` step of `book`, admitted on `quote`'s terms: the one place the
    /// public acceptance is read from the economy's quote and receipt.
    #[must_use]
    pub fn accepted(quote: &Quote, book: BookId) -> Self {
        let terms = &quote.terms;
        Self::Accepted {
            book_id: book.0.to_string(),
            quote_id: quote.id.to_hex(),
            stake: terms.stake.0,
            fees: terms.fees.0,
            expected_cost: expected_cost(terms),
            credit: terms.credit.to_string(),
            max_profit: terms.max_profit.0,
            run: None,
        }
    }

    /// The economy's refusal of a book, in `reason` (the game's own wording of it, such as
    /// the economy's `refusal_text_with`).
    #[must_use]
    pub fn refused(rule: RefusalReason, reason: String) -> Self {
        Self::Refused(BackendRefusal {
            reason,
            rule: rule_name(rule),
            live_limit: None,
        })
    }
}

/// C as an exact ratio string, or `unpriced` for a book the economy cannot price.
pub(crate) fn expected_cost(terms: &QuoteTerms) -> String {
    terms
        .pricing
        .cost()
        .map_or_else(|| "unpriced".into(), |cost| cost.to_string())
}

/// The protocol's rule name of a ledger refusal reason: its journal spelling.
pub(crate) fn rule_name(reason: RefusalReason) -> String {
    serde_json::to_value(reason)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("{reason:?}"))
}

/// The live limit the economy journaled with its refusal of `wallet`'s book for `reason`,
/// among the envelopes from `from` on (the call that refused it): present exactly when the
/// reason is numeric, so a refusal carries the same `live_limit` the quote and the journal do.
#[must_use]
pub fn journaled_live_limit(wallet: &Wallet, from: usize, reason: RefusalReason) -> Option<i64> {
    let economy = wallet.economy();
    let log = economy.log();
    log.get(from..)?
        .iter()
        .rev()
        .find_map(|envelope| match &envelope.event {
            EconomicEvent::Refused(refused)
                if refused.account == wallet.account() && refused.reason == reason =>
            {
                Some(refused.live_limit.map(|limit| limit.0))
            }
            _ => None,
        })
        .flatten()
}

/// The length of `wallet`'s journal now: where a call's own envelopes begin.
#[must_use]
pub fn journal_mark(wallet: &Wallet) -> usize {
    wallet.economy().log().len()
}

/// What playing a book did.
#[derive(Debug)]
pub enum Played<T> {
    /// The economy refused the book before the draw; nothing moved.
    Refused(RefusalReason),
    /// Accepted and drawn.
    Drawn(Drawn<T>),
}

/// What playing a native book did.
#[derive(Debug)]
pub enum NativePlayed {
    /// The economy refused the book before the draw; nothing moved.
    Refused(RefusalReason),
    /// Accepted, drawn and settled.
    Drawn(Drawn<NativeRound>),
    /// Accepted (its stake debited and its draw frozen), but the economy could not settle it
    /// yet: the round's `accepted` step. The book is held: it is not reopened, and the seat
    /// settles this same draw through [`TableSeat::resume_native`] before any other.
    Unsettled(Step),
}

/// An accepted, drawn book: its outcome for the game to read, and the steps either side of
/// the reveal.
#[derive(Debug)]
pub struct Drawn<T> {
    pub outcome: T,
    /// `None` for a held book, whose acceptance was published when it was accepted.
    accepted: Option<Step>,
    settled: Vec<Step>,
}

impl<T> Drawn<T> {
    /// The round's steps: `accepted`, then the game's `reveal` (its outcome and any game
    /// state), then `settled` and `credited` (or `credited` alone when the gross is owed).
    /// A held book settled later starts at its reveal: its acceptance is already public.
    #[must_use]
    pub fn steps(self, reveal: Vec<Step>) -> Vec<Step> {
        let mut steps: Vec<Step> = self.accepted.into_iter().collect();
        steps.extend(reveal);
        steps.extend(self.settled);
        steps
    }
}

/// A native book the economy accepted and has not settled: its stake is debited and its
/// draw frozen, so it is settled, never replayed or reopened.
#[derive(Clone, Copy, Debug)]
struct Unsettled {
    book: BookId,
}

/// An owed draw, with its public acceptance retained until recovery is published.
#[derive(Debug)]
pub(crate) struct PayableRecord {
    payable: Payable,
    /// Original public intent and charged principal (stake and fees).
    origin: Option<(u64, i64)>,
    /// A successful retry is retained until the core publishes it, even if a later retry fails.
    paid: Option<(Payout, i64)>,
}

impl From<Payable> for PayableRecord {
    fn from(payable: Payable) -> Self {
        Self {
            payable,
            origin: None,
            paid: None,
        }
    }
}

/// A paid payable ready to publish under its original acceptance: what
/// [`TableSeat::take_recovered`] yields, to the core or to a game that publishes its own
/// payables. Its intent cannot be missing (S43).
pub(crate) struct PaidPayable {
    pub book: String,
    /// The public intent it was accepted under.
    pub intent: u64,
    /// What the book was charged: stake, fees and added stakes.
    pub stake: i64,
    pub gross: i64,
    pub payout: Payout,
    pub available: i64,
}

/// A recovered book as the core publishes it: a paid payable, or a book the economy's
/// catch-up settled.
pub(crate) struct RecoveredPayable {
    pub book: String,
    /// The public intent it was accepted under; `None` only for a book the economy's
    /// catch-up settled ([`CaughtUp`]), which only the core takes
    /// ([`TableSeat::take_caught_up`]) and publishes under an intent of its own.
    pub intent: Option<u64>,
    /// What the book was charged: stake, fees and added stakes.
    pub stake: i64,
    pub gross: i64,
    pub payout: Payout,
    pub available: i64,
}

impl From<PaidPayable> for RecoveredPayable {
    fn from(paid: PaidPayable) -> Self {
        Self {
            book: paid.book,
            intent: Some(paid.intent),
            stake: paid.stake,
            gross: paid.gross,
            payout: paid.payout,
            available: paid.available,
        }
    }
}

/// A book the economy's catch-up settled (S14-B2): an accepted book with a frozen draw that
/// no call settled, settled by a later `Wallet::tick` (`Economy::catch_up` ->
/// `recover_native_draws`), such as the account read before a table opens. No round of the
/// session settled it, so nothing has published it; [`TableSeat::take_caught_up`] hands it
/// to the core once, which publishes it as a recovery (`settled` naming the book, then
/// `credited`) unless one of its own rounds owns the book.
///
/// The same shared list holds each live session's claim on the books it accepted (S43): a
/// book a session accepted is that session's to publish, so no other session on the account
/// takes its record, and the record stays until its owner publishes the book. A claim ends
/// with its session.
#[derive(Clone, Debug)]
pub(crate) struct CaughtUp {
    account: AccountId,
    book: BookId,
    entry: Entry,
}

#[derive(Clone, Debug)]
enum Entry {
    /// The economy's catch-up settled the book.
    Settled {
        /// Stake and fees at acceptance, plus any stake added since.
        charge: i64,
        gross: Cents,
        payout: Payout,
    },
    /// A session accepted the book and publishes it itself, while that session lives.
    Claimed(Weak<()>),
}

impl CaughtUp {
    fn is(&self, account: AccountId, book: &str) -> bool {
        self.account == account && self.book.0.to_string() == book
    }

    /// A live claim by a session other than `publisher`.
    fn claimed_elsewhere(&self, publisher: &Rc<()>) -> bool {
        matches!(&self.entry, Entry::Claimed(owner)
            if owner.strong_count() > 0 && !Weak::ptr_eq(owner, &Rc::downgrade(publisher)))
    }
}

/// Whose a caught-up book is, as the session taking it sees it (S43).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ownership {
    /// The session already published the book: its record is acknowledged and dropped.
    Published,
    /// The session accepted the book and has not published it yet; its own round or payable
    /// publishes it, so the record stays.
    Pending,
    /// Not the session's: it publishes the record as a recovery, unless another live session
    /// claims the book.
    Unowned,
}

/// Where a journal read for [`caught_up_since`] starts: the length of `wallet`'s complete
/// history now (`None` when the economy refuses authoritative reads).
#[must_use]
pub(crate) fn history_mark(wallet: &Wallet) -> Option<usize> {
    wallet.economy().history().ok().map(<[_]>::len)
}

/// The books whose `settled` the economy journaled from `from` on (a tick's own envelopes),
/// each with its account and its charge read from its `accepted` and `stake_added` envelopes.
/// Public journal reads only.
#[must_use]
pub(crate) fn caught_up_since(wallet: &Wallet, from: usize) -> Vec<CaughtUp> {
    let economy = wallet.economy();
    let Ok(history) = economy.history() else {
        return Vec::new();
    };
    let Some(tail) = history.get(from..) else {
        return Vec::new();
    };
    tail.iter()
        .filter_map(|envelope| match &envelope.event {
            EconomicEvent::Settled(settled) => Some(settled),
            _ => None,
        })
        .filter_map(|settled| {
            let accepted = history
                .iter()
                .rev()
                .find_map(|envelope| match &envelope.event {
                    EconomicEvent::Accepted(accepted) if accepted.book == settled.book => {
                        Some(accepted)
                    }
                    _ => None,
                })?;
            let added: i64 = history
                .iter()
                .filter_map(|envelope| match &envelope.event {
                    EconomicEvent::StakeAdded(added) if added.book == settled.book => {
                        Some(added.amount.0)
                    }
                    _ => None,
                })
                .sum();
            let terms = &accepted.quote.terms;
            Some(CaughtUp {
                account: accepted.account,
                book: settled.book,
                entry: Entry::Settled {
                    charge: terms.stake.0 + terms.fees.0 + added,
                    gross: settled.gross,
                    payout: Payout {
                        paid_now: settled.paid_now,
                        queued: settled.queued,
                    },
                },
            })
        })
        .collect()
}

/// The money moves of a table-drawn round, on the identity's own wallet.
pub struct TableSeat {
    wallet: Wallet,
    chance: TableChance,
    owed: Rc<RefCell<Vec<PayableRecord>>>,
    /// Books the economy's catch-up settled, and live sessions' claims, for every account on
    /// the ledger.
    caught_up: Rc<RefCell<Vec<CaughtUp>>>,
    unsettled: Cell<Option<Unsettled>>,
}

impl fmt::Debug for TableSeat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TableSeat")
            .field("account", &self.wallet.account())
            .field("chance", &self.chance)
            .field("owed", &self.owed.borrow().len())
            .field("caught_up", &self.caught_up.borrow().len())
            .field("unsettled", &self.unsettled.get().map(|held| held.book.0))
            .finish()
    }
}

/// A held book the economy accepted and has not settled: no other round starts until it is.
fn round_unsettled(book: BookId, why: &str) -> Refusal {
    Refusal::new(
        "round_unsettled",
        format!(
            "Book {} was accepted and its draw frozen, but the economy has not settled it yet \
             ({why}); it settles before the next round",
            book.0
        ),
        None,
    )
}

fn economy_refusal(error: &EconomyError) -> Refusal {
    Refusal::new("economy_error", format!("Economy error: {error}"), None)
}

impl TableSeat {
    /// The seat of `identity` on `wallet`, with chance from `root` and the identity's owed
    /// payables (shared by every table the identity opens). It draws no chance until the
    /// core binds it to a game ([`Self::at`]).
    pub(crate) fn new(
        wallet: Wallet,
        root: Rc<ChanceRoot>,
        identity: IdentityId,
        owed: Rc<RefCell<Vec<PayableRecord>>>,
        caught_up: Rc<RefCell<Vec<CaughtUp>>>,
    ) -> Self {
        Self {
            wallet,
            chance: TableChance {
                root,
                identity,
                game: String::new(),
                next: Rc::new(Cell::new(0)),
            },
            owed,
            caught_up,
            unsettled: Cell::new(None),
        }
    }

    /// The seat at `game`, taking generations from the session's counter for it.
    #[must_use]
    pub(crate) fn at(mut self, game: &str, generation: Rc<Cell<u64>>) -> Self {
        game.clone_into(&mut self.chance.game);
        self.chance.next = generation;
        self
    }

    /// The table's chance.
    pub fn chance(&mut self) -> &mut TableChance {
        &mut self.chance
    }

    /// The identity's wallet, for game-specific economy wiring (a game whose terminal calls
    /// an economy function of its own); its steps are built as these helpers build theirs.
    #[must_use]
    pub fn wallet(&self) -> &Wallet {
        &self.wallet
    }

    /// The identity's spendable balance now.
    #[must_use]
    pub fn available(&self) -> i64 {
        self.wallet.available().0
    }

    /// The economy's draw of `request` with `inputs` (`Wallet::play_recoverable`): one of
    /// the economy's own native rounds. When the economy accepted the book and then failed
    /// to settle it, the book is held ([`NativePlayed::Unsettled`]).
    ///
    /// # Errors
    /// `payable_owed`, `round_unsettled` while a held book is unsettled, or an economy
    /// failure before acceptance (nothing is exposed then).
    pub fn play_native(
        &self,
        request: QuoteRequest,
        inputs: NativeInputs,
    ) -> Result<NativePlayed, Refusal> {
        if let Some(held) = self.unsettled.get() {
            return Err(round_unsettled(held.book, "it is still held"));
        }
        self.settle_owed()?;
        let quote = self.quote(&request)?;
        let game = request.game;
        let sent = request.clone();
        match self.wallet.play_recoverable(request, inputs) {
            Ok(NativePlay::Refused(reason)) => Ok(NativePlayed::Refused(reason)),
            Ok(NativePlay::Settled(receipt)) => Ok(NativePlayed::Drawn(Drawn {
                accepted: Some(Step::accepted(&quote, receipt.book)),
                settled: self.paid(receipt.gross, &receipt.payout),
                outcome: receipt.outcome,
            })),
            // The error may follow acceptance: the economy's recovery right says whether
            // this book was accepted (its stake debited, its draw frozen) and must be held.
            Err(error) => match self.wallet.native_recovery(game) {
                Ok(NativeRecovery::Recoverable {
                    book,
                    request: accepted,
                    stage: NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled,
                }) if accepted == sent => {
                    self.unsettled.set(Some(Unsettled { book }));
                    Ok(NativePlayed::Unsettled(Step::accepted(&quote, book)))
                }
                _ => Err(economy_refusal(&error)),
            },
        }
    }

    /// Settles the held native book (`Wallet::resume_draw`): its frozen draw, without a new
    /// seed, admission or stake. `None` when no book is held.
    ///
    /// # Errors
    /// `round_unsettled` while the economy still cannot settle it.
    pub fn resume_native(&self) -> Result<Option<Drawn<NativeRound>>, Refusal> {
        let Some(held) = self.unsettled.get() else {
            return Ok(None);
        };
        let receipt = self
            .wallet
            .resume_draw(held.book)
            .map_err(|error| round_unsettled(held.book, &error.to_string()))?;
        self.unsettled.set(None);
        Ok(Some(Drawn {
            accepted: None,
            settled: self.paid(receipt.gross, &receipt.payout),
            outcome: receipt.outcome,
        }))
    }

    /// The game's own draw of `request` (`Wallet::play`): accepted under `rules`, drawn by
    /// `draw` (the outcome and its gross) and settled in this call. A settlement that fails
    /// leaves the gross owed.
    ///
    /// # Errors
    /// `payable_owed`, or an economy failure before acceptance.
    pub fn play<T>(
        &self,
        request: QuoteRequest,
        rules: &impl ValidateBook,
        draw: impl FnOnce() -> (T, Cents),
    ) -> Result<Played<T>, Refusal> {
        self.settle_owed()?;
        let quote = self.valid_quote(&request, rules)?;
        match self
            .wallet
            .play(request, rules, draw)
            .map_err(|error| economy_refusal(&error))?
        {
            Play::Refused(reason) => Ok(Played::Refused(reason)),
            Play::Settled {
                book,
                outcome,
                gross,
                payout,
            } => Ok(Played::Drawn(Drawn {
                accepted: Some(Step::accepted(&quote, book)),
                settled: self.paid(gross, &payout),
                outcome,
            })),
            Play::Unsettled { outcome, payable } => {
                let accepted = Step::accepted(&quote, payable.book);
                self.owed.borrow_mut().push(payable.into());
                Ok(Played::Drawn(Drawn {
                    accepted: Some(accepted),
                    settled: vec![Step::Credited {
                        available: self.available(),
                        offset_ms: None,
                    }],
                    outcome,
                }))
            }
        }
    }

    /// Commits `request` for a book drawn over several calls (`Wallet::commit`): the
    /// `accepted` step and the book, or the refusal.
    ///
    /// # Errors
    /// `payable_owed`, or an economy failure before acceptance.
    pub fn commit(
        &self,
        request: QuoteRequest,
        rules: &impl ValidateBook,
    ) -> Result<Result<(BookId, Step), RefusalReason>, Refusal> {
        self.settle_owed()?;
        let quote = self.valid_quote(&request, rules)?;
        match self
            .wallet
            .commit(request, rules)
            .map_err(|error| economy_refusal(&error))?
        {
            Commitment::Accepted(book) => Ok(Ok((book, Step::accepted(&quote, book)))),
            Commitment::Refused(reason) => Ok(Err(reason)),
        }
    }

    /// Commits `request` through the game's own owner call `commit` (a native deal the
    /// economy acknowledges with its debit, its contract bound to the live table): the book and
    /// its `accepted` step, or the `refused` step carrying the journal's numeric live limit.
    /// The payable rule applies first, as for every commit.
    ///
    /// # Errors
    /// `payable_owed`, an unpriced request, or an economy failure before acceptance (nothing
    /// was accepted then).
    pub fn commit_native(
        &self,
        request: &QuoteRequest,
        commit: impl FnOnce(&Wallet) -> Result<Commitment, EconomyError>,
    ) -> Result<Result<(BookId, Step), Step>, Refusal> {
        self.settle_owed()?;
        let quote = self.quote(request)?;
        let from = journal_mark(&self.wallet);
        match commit(&self.wallet).map_err(|error| economy_refusal(&error))? {
            Commitment::Accepted(book) => Ok(Ok((book, Step::accepted(&quote, book)))),
            Commitment::Refused(reason) => Ok(Err(Step::Refused(BackendRefusal {
                reason: refusal_text(reason),
                rule: rule_name(reason),
                live_limit: journaled_live_limit(&self.wallet, from, reason),
            }))),
        }
    }

    /// Settles an open book with its drawn gross and any carry it earned
    /// (`Wallet::settle_carrying`): `settled` and `credited`, or `credited` alone with the
    /// gross owed when the economy could not settle it.
    #[must_use]
    pub fn settle(&self, book: BookId, gross: Cents, carry: Option<CarryMultiplier>) -> Vec<Step> {
        match self.wallet.settle_carrying(book, gross, carry) {
            Ok(payout) => self.paid(gross, &payout),
            Err(error) => {
                self.owed.borrow_mut().push(
                    Payable {
                        book,
                        gross,
                        carry,
                        error,
                    }
                    .into(),
                );
                vec![Step::Credited {
                    available: self.available(),
                    offset_ms: None,
                }]
            }
        }
    }

    /// The payable rule: every owed book is settled before the next commit; while one
    /// cannot be, the commit is refused `payable_owed`. A game whose terminal commits through
    /// an economy call of its own calls this before it.
    ///
    /// # Errors
    /// `payable_owed`.
    pub fn settle_owed(&self) -> Result<(), Refusal> {
        let mut owed = self.owed.borrow_mut();
        for record in owed.iter_mut().filter(|record| record.paid.is_none()) {
            let payable = &record.payable;
            match self.wallet.settle_payable(payable) {
                Ok(payout) => record.paid = Some((payout, self.available())),
                Err(error) => {
                    return Err(Refusal::new(
                        "payable_owed",
                        format!(
                            "Book {} was drawn but not settled ({error}); {} is owed and is \
                             settled before the next round",
                            payable.book.0, payable.gross
                        ),
                        None,
                    ))
                }
            }
        }
        Ok(())
    }

    /// Attach the public acceptance before its payable can leave the shared seat.
    pub(crate) fn bind_payable(&self, book: &str, intent: u64, stake: i64) {
        for record in self.owed.borrow_mut().iter_mut() {
            if record.payable.book.0.to_string() == book {
                record.origin = Some((intent, stake));
            }
        }
    }

    /// Take paid records exactly once, keeping any whose acceptance is not public yet. A book
    /// the economy's catch-up settled is never among them: the core alone publishes those
    /// ([`Self::take_caught_up`]), so a game that publishes its own payables cannot consume
    /// one (S43).
    pub(crate) fn take_recovered(&self) -> Vec<PaidPayable> {
        let mut recovered = Vec::new();
        self.owed.borrow_mut().retain_mut(|record| {
            let Some((intent, stake)) = record.origin else {
                return true;
            };
            let Some((payout, available)) = record.paid.take() else {
                return true;
            };
            recovered.push(PaidPayable {
                book: record.payable.book.0.to_string(),
                intent,
                stake,
                gross: record.payable.gross.0,
                payout,
                available,
            });
            false
        });
        recovered
    }

    /// Marks `book`, which the session `publisher` accepted, as that session's to publish:
    /// while the session lives, no other session on the account takes its caught-up record.
    pub(crate) fn claim(&self, book: &str, publisher: &Rc<()>) {
        let Ok(id) = book.parse() else {
            return;
        };
        self.caught_up.borrow_mut().push(CaughtUp {
            account: self.wallet.account(),
            book: BookId(id),
            entry: Entry::Claimed(Rc::downgrade(publisher)),
        });
    }

    /// The session published `book`: its claim ends and any caught-up record of it is
    /// acknowledged, so nothing publishes it again.
    pub(crate) fn release(&self, book: &str) {
        let account = self.wallet.account();
        self.caught_up
            .borrow_mut()
            .retain(|entry| !entry.is(account, book));
    }

    /// Take this seat's account's books the economy's catch-up settled that the session
    /// `publisher` publishes now, exactly once, with the spendable balance now. `owner` says
    /// whose each book is: a record the session already published is dropped, one it will
    /// publish itself stays, and one another live session claims stays for that session. A
    /// record is never dropped unpublished.
    pub(crate) fn take_caught_up(
        &self,
        publisher: &Rc<()>,
        owner: impl Fn(&str) -> Ownership,
    ) -> Vec<RecoveredPayable> {
        let account = self.wallet.account();
        let mut entries = self.caught_up.borrow_mut();
        entries.retain(
            |entry| !matches!(&entry.entry, Entry::Claimed(owner) if owner.strong_count() == 0),
        );
        let mut done = BTreeSet::new();
        let mut taken = Vec::new();
        for entry in entries.iter() {
            let Entry::Settled {
                charge,
                gross,
                payout,
            } = &entry.entry
            else {
                continue;
            };
            if entry.account != account {
                continue;
            }
            let book = entry.book.0.to_string();
            match owner(&book) {
                Ownership::Pending => continue,
                Ownership::Published => {}
                Ownership::Unowned => {
                    if entries
                        .iter()
                        .any(|other| other.is(account, &book) && other.claimed_elsewhere(publisher))
                    {
                        continue;
                    }
                    taken.push(RecoveredPayable {
                        book: book.clone(),
                        intent: None,
                        stake: *charge,
                        gross: gross.0,
                        payout: *payout,
                        available: 0,
                    });
                }
            }
            done.insert(book);
        }
        entries
            .retain(|entry| entry.account != account || !done.contains(&entry.book.0.to_string()));
        drop(entries);
        let available = self.available();
        for recovered in &mut taken {
            recovered.available = available;
        }
        taken
    }

    fn quote(&self, request: &QuoteRequest) -> Result<Quote, Refusal> {
        self.wallet
            .economy()
            .quotes()
            .quote(request)
            .map_err(|error| Refusal::new("unpriced", error.to_string(), None))
    }

    fn valid_quote(
        &self,
        request: &QuoteRequest,
        rules: &impl ValidateBook,
    ) -> Result<Quote, Refusal> {
        self.wallet
            .preview(request, rules)
            .map_err(|error| Refusal::new("invalid_book", error.to_string(), None))
    }

    fn paid(&self, gross: Cents, payout: &Payout) -> Vec<Step> {
        vec![
            Step::Settled {
                book_id: None,
                gross: gross.0,
                paid_now: payout.paid_now.0,
                queued: payout.queued.0,
                offset_ms: None,
            },
            Step::Credited {
                available: self.available(),
                offset_ms: None,
            },
        ]
    }
}

/// The ledger's default wording of a refusal reason, for a game with no wording of its own.
#[must_use]
pub fn refusal_text(reason: RefusalReason) -> String {
    refusal_reason(reason).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    };
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};

    fn seat() -> TableSeat {
        LocalLedger::development(ScriptedClock::at(UnixTime(1_792_000_000)), [3; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"))
            .seat(DEVELOPMENT)
            .unwrap_or_else(|| unreachable!("development seat"))
    }

    /// The economy's catch-up settled book `book` of the seat's account.
    fn settled(seat: &TableSeat, book: u64) -> CaughtUp {
        CaughtUp {
            account: seat.wallet.account(),
            book: BookId(book),
            entry: Entry::Settled {
                charge: 105,
                gross: Cents(200),
                payout: Payout {
                    paid_now: Cents(200),
                    queued: Cents(0),
                },
            },
        }
    }

    /// A game that publishes its own payables drains `take_recovered`: it never receives a
    /// caught-up book, which stays for the core.
    #[test]
    fn a_game_draining_its_payables_never_takes_a_caught_up_book() {
        let seat = seat();
        seat.caught_up.borrow_mut().push(settled(&seat, 7));
        assert!(seat.take_recovered().is_empty());
        let core = Rc::new(());
        let taken = seat.take_caught_up(&core, |_| Ownership::Unowned);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].book, "7");
        assert_eq!(taken[0].intent, None);
        assert_eq!(taken[0].stake, 105);
        assert_eq!(taken[0].available, seat.available());
        assert!(
            seat.take_caught_up(&core, |_| Ownership::Unowned)
                .is_empty(),
            "taken once"
        );
    }

    /// A paid payable bound to its public acceptance leaves `take_recovered` once, with that
    /// intent and charge, and the core's form keeps the intent; one whose acceptance is not
    /// bound yet, or that is not paid yet, stays.
    #[test]
    fn a_paid_payable_leaves_once_under_the_intent_it_was_accepted_under() {
        let seat = seat();
        let payout = Payout {
            paid_now: Cents(190),
            queued: Cents(10),
        };
        for (book, paid) in [(7, true), (8, true), (9, false)] {
            seat.owed.borrow_mut().push(PayableRecord {
                payable: Payable {
                    book: BookId(book),
                    gross: Cents(200),
                    carry: None,
                    error: EconomyError::SettlementMismatch(BookId(book)),
                },
                origin: None,
                paid: paid.then_some((payout, 1_000)),
            });
        }
        seat.bind_payable("7", 3, 105);
        seat.bind_payable("9", 4, 105);
        let taken = seat.take_recovered();
        assert_eq!(taken.len(), 1);
        let paid = &taken[0];
        assert_eq!(
            (paid.book.as_str(), paid.intent, paid.stake, paid.gross),
            ("7", 3, 105, 200)
        );
        assert_eq!((paid.payout, paid.available), (payout, 1_000));
        assert!(seat.take_recovered().is_empty(), "taken once");
        assert_eq!(seat.owed.borrow().len(), 2, "the unbound and the unpaid stay");
        let recovered: Vec<RecoveredPayable> =
            taken.into_iter().map(RecoveredPayable::from).collect();
        assert_eq!(recovered[0].intent, Some(3));
        assert_eq!(recovered[0].book, "7");
    }

    /// A book a live session accepted stays until that session publishes it: no other
    /// session takes it, and its own pending session keeps it.
    #[test]
    fn a_record_stays_until_its_owner_publishes_it() {
        let seat = seat();
        let owner = Rc::new(());
        let other = Rc::new(());
        seat.claim("7", &owner);
        seat.caught_up.borrow_mut().push(settled(&seat, 7));
        assert!(seat
            .take_caught_up(&other, |_| Ownership::Unowned)
            .is_empty());
        assert!(seat
            .take_caught_up(&owner, |_| Ownership::Pending)
            .is_empty());
        assert_eq!(seat.caught_up.borrow().len(), 2, "claim and record stay");
        assert!(seat
            .take_caught_up(&owner, |_| Ownership::Published)
            .is_empty());
        assert!(seat.caught_up.borrow().is_empty(), "acknowledged");
    }

    /// A claim ends with its session, so the next session recovers the book; a session
    /// that publishes a book itself releases its claim and its record.
    #[test]
    fn a_claim_ends_with_its_session_or_its_publication() {
        let seat = seat();
        let owner = Rc::new(());
        seat.claim("7", &owner);
        seat.caught_up.borrow_mut().push(settled(&seat, 7));
        drop(owner);
        let next = Rc::new(());
        assert_eq!(seat.take_caught_up(&next, |_| Ownership::Unowned).len(), 1);
        assert!(seat.caught_up.borrow().is_empty());

        seat.claim("8", &next);
        seat.caught_up.borrow_mut().push(settled(&seat, 8));
        seat.release("8");
        assert!(seat.caught_up.borrow().is_empty());
    }
}
