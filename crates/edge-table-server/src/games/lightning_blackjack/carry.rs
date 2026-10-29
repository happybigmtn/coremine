//! The kept charge, read from the ledger (ADR 0002): the account's open carry is the only
//! authority, read through [`Wallet::open_carry`] on `open`, before every edit and immediately
//! before a commit's quote request. The module never forfeits, settles or books a carry; it
//! reflects what the ledger holds, and says truthfully why a charge it showed has gone (second
//! critic G2): `expired` only when the economy forfeited it at a daily close, `spent_elsewhere`
//! when another session's accepted Main redeemed it, nothing when it reappears (a void).
use craps_terminal::economy::{
    adapter::Wallet,
    journal::{events::EconomicEvent, exposure::OpenCarry, ledger::BookStatus},
    quote::types::GameId,
    units::{BookId, CarryMultiplier},
};
use serde::Serialize;

/// Where the module reads the account's open carry: the seat's wallet (LJ-02), or a test's
/// ledger. Beyond the carry itself, the wallet answers what the module needs to name a
/// change truthfully; a ledger without a journal answers that nothing happened.
pub trait CarryLedger {
    /// The carry and the epochs of life it has left (7 in its fee round's epoch, 1 in its
    /// last), as [`Wallet::open_carry`] returns them.
    fn open_carry(&self) -> Option<(OpenCarry, u32)>;

    /// Emits the hour ends and daily closes the ledger's clock has passed, so a read between
    /// hands sees the close that ran out a carry's life (the terminal's catch-up before a key,
    /// `src/lightning_blackjack/app.rs:392-400`; seam request R2: the seat does not do it).
    fn catch_up(&self) {}

    /// Where the ledger's journal ends now: the next [`Self::departure`] reads from here.
    fn mark(&self) -> usize {
        0
    }

    /// Why `carry`, open when the journal ended at `since`, is not open now.
    fn departure(&self, since: usize, carry: &OpenCarry) -> Option<Departure> {
        let _ = (since, carry);
        None
    }

    /// Whether the economy's carry model prices a Main that redeems a charge of
    /// `multiplier`: the quote refuses any other as "an offered carry"
    /// (`src/economy/quote/games.rs:641-646`, critic F24). A ledger without a model prices it.
    fn prices(&self, multiplier: u8) -> bool {
        let _ = multiplier;
        true
    }

    /// An accepted book of this game on the account that has not settled, other than `own`
    /// (this table's): a hand another session is playing, since the economy plays one at a
    /// time per account (`ConcurrentLightningRound`, `src/economy/journal/books.rs:131-149`;
    /// G13).
    fn open_round(&self, own: Option<BookId>) -> Option<BookId> {
        let _ = own;
        None
    }
}

/// Why a carry the table showed is no longer open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Departure {
    /// The economy forfeited it at the close of its last epoch (`CarryForfeited`).
    Forfeited,
    /// Another session's accepted Main redeemed it.
    Redeemed,
}

impl CarryLedger for Wallet {
    fn open_carry(&self) -> Option<(OpenCarry, u32)> {
        Wallet::open_carry(self)
    }

    fn catch_up(&self) {
        // A clock behind a closed boundary cannot catch up; the table then shows what the
        // ledger holds, unchanged, as the terminal does (`app.rs:392-400`).
        let _ = self.tick();
    }

    fn mark(&self) -> usize {
        self.economy().log().len()
    }

    fn departure(&self, since: usize, carry: &OpenCarry) -> Option<Departure> {
        let economy = self.economy();
        economy
            .log()
            .get(since..)?
            .iter()
            .find_map(|envelope| match &envelope.event {
                EconomicEvent::CarryForfeited(forfeit)
                    if forfeit.book == carry.book && forfeit.account == carry.account =>
                {
                    Some(Departure::Forfeited)
                }
                EconomicEvent::Accepted(accepted)
                    if accepted.account == carry.account
                        && accepted.table == GameId::LightningBlackjack
                        && accepted.quote.terms.redeemed_carry() == Some(carry.carry) =>
                {
                    Some(Departure::Redeemed)
                }
                _ => None,
            })
    }

    fn prices(&self, multiplier: u8) -> bool {
        self.economy()
            .quotes()
            .registry()
            .lightning_carry()
            .offers(CarryMultiplier(multiplier))
    }

    fn open_round(&self, own: Option<BookId>) -> Option<BookId> {
        let economy = self.economy();
        let account = self.account();
        economy
            .state()
            .books
            .iter()
            .find(|(book, record)| {
                Some(**book) != own
                    && record.account == account
                    && record.table == GameId::LightningBlackjack
                    && record.status == BookStatus::Accepted
            })
            .map(|(book, _)| *book)
    }
}

/// A ledger with no carry: the table before it is seated.
pub struct NoCarry;

impl CarryLedger for NoCarry {
    fn open_carry(&self) -> Option<(OpenCarry, u32)> {
        None
    }
}

/// A held carry as `game_state.carry` publishes it (ADR 0001): its multiplier, its limit L
/// (the cover), the daily closes it has left, and the exposure the economy reserves for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct HeldCarry {
    pub multiplier: u8,
    pub limit: i64,
    pub closes_left: u32,
    pub reserve: i64,
}

impl HeldCarry {
    /// `open` as the table publishes it. `reserve` is the economy's own exposure figure
    /// (`OpenCarry::exposure`, 2·m·L), never recomputed here.
    fn of((open, closes_left): (OpenCarry, u32)) -> Option<Self> {
        open.carry.is_held().then_some(Self {
            multiplier: open.carry.multiplier.0,
            limit: open.carry.limit.0,
            closes_left,
            reserve: open.exposure.0,
        })
    }

    /// What a quote of a Main under this carry depends on: its multiplier and its limit.
    #[must_use]
    pub fn price(self) -> (u8, i64) {
        (self.multiplier, self.limit)
    }
}

/// The account's held carry now, or `None`.
#[must_use]
pub fn read(ledger: &dyn CarryLedger) -> Option<HeldCarry> {
    ledger.open_carry().and_then(HeldCarry::of)
}

/// What the player is told about the kept charge, beside the betting state (ADR 0002).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CarryNotice {
    /// The charge shown was forfeited at a daily close ("Kept charge expired at the daily
    /// close"); told once.
    Expired,
    /// The charge shown was redeemed by another session's accepted Main ("Your other
    /// session's hand is using your kept charge"); told once.
    SpentElsewhere,
    /// This table's winning hand earned `multiplier` up to `limit`, but its payout became a
    /// payable, so the ledger has not booked the charge ("Kept ×6 is booked when this hand's
    /// payout settles"); shown until the ledger holds a charge (G14).
    CarryOnPayable { multiplier: u8, limit: i64 },
}

/// What the table last showed of the account's carry, where the journal ended at that read,
/// what it has still to tell the player about a charge that left, and a charge its own hand
/// earned that awaits its payable.
#[derive(Clone, Debug, Default)]
pub struct Keeper {
    shown: Option<(OpenCarry, u32)>,
    mark: usize,
    untold: Option<CarryNotice>,
    awaiting: Option<(u8, i64)>,
    /// The carry the last published betting state showed: what a quote prices and a DEAL is
    /// checked against, whatever a recovery read since (Codex 4272183c B1).
    published: Option<HeldCarry>,
}

impl Keeper {
    /// Reads the ledger between hands, after its clock catches up: the carry it holds now,
    /// and, if the carry shown before has gone, why (kept until it is told). A charge that
    /// appears (earned, booked from a payable, or back after a void) is shown with no notice.
    /// Returns why the carry shown before has gone, if it has (the statistics count a
    /// forfeit once, here).
    pub fn read(&mut self, ledger: &dyn CarryLedger) -> Option<Departure> {
        ledger.catch_up();
        let now = ledger.open_carry();
        let departure = self.shown.and_then(|(was, _)| {
            let gone = now.is_none_or(|(open, _)| open.book != was.book);
            gone.then(|| ledger.departure(self.mark, &was)).flatten()
        });
        if let Some(departure) = departure {
            self.untold = Some(match departure {
                Departure::Forfeited => CarryNotice::Expired,
                Departure::Redeemed => CarryNotice::SpentElsewhere,
            });
        }
        if now.is_some() {
            self.awaiting = None;
        }
        self.shown = now;
        self.mark = ledger.mark();
        departure
    }

    /// The carry the table shows.
    #[must_use]
    pub fn held(&self) -> Option<HeldCarry> {
        self.shown.and_then(HeldCarry::of)
    }

    /// The notice the betting state carries: why a charge left, until it is told, else a
    /// charge awaiting its payable.
    #[must_use]
    pub fn notice(&self) -> Option<CarryNotice> {
        self.untold.or(self
            .awaiting
            .map(|(multiplier, limit)| CarryNotice::CarryOnPayable { multiplier, limit }))
    }

    /// The betting state carrying [`Self::notice`] and [`Self::held`] has been published.
    /// Returns the departure notice it told, if any (the statistics count an expiry here,
    /// once, when it is public: Codex 463d3036 B1).
    pub fn told(&mut self) -> Option<CarryNotice> {
        self.published = self.held();
        self.untold.take()
    }

    /// The carry the last published betting state showed.
    #[must_use]
    pub fn published(&self) -> Option<HeldCarry> {
        self.published
    }

    /// This table's hand earned `multiplier` up to `limit`, and its payout is owed: shown
    /// awaiting until the ledger holds a charge.
    pub fn await_payable(&mut self, multiplier: u8, limit: i64) {
        self.awaiting = Some((multiplier, limit));
    }

    /// The charge this table's hand earned that awaits its payable.
    #[must_use]
    pub fn awaiting(&self) -> Option<(u8, i64)> {
        self.awaiting
    }

    /// This table's accepted Main redeemed the carry shown: the hand holds it now, so it has
    /// not gone elsewhere, and the journal so far holds this table's own acceptance.
    pub fn spent_here(&mut self, ledger: &dyn CarryLedger) {
        self.shown = None;
        self.untold = None;
        self.mark = ledger.mark();
    }
}

/// The covered part of a Main under a cover of `limit`: min(Main, L), the terminal's carry
/// sync (`src/lightning_blackjack/app.rs:384-385`). The book's per-chip allocation
/// (`app.rs:162-165`) must sum to it; a test holds the two together (grill log Q48).
#[must_use]
pub fn covered(main: i64, limit: i64) -> i64 {
    main.min(limit).max(0)
}
