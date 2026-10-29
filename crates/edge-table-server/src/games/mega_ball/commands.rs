//! Gilt Ball's command grammar (grill Q23–Q52): the shared commands as edits of the book.
//! Every edit that adds cards or reprices them is admitted first (`admission.rs`); every
//! edit is one step of `undo`, and an undo that restores cards is admitted too; a refusal
//! changes nothing.
use super::{
    admission::{self, House},
    book::{serial_of, stake},
    module::BallDraw,
};
use crate::{
    game::{not_at_this_table, BundleQuote, Edit, GameCommand, TargetQuote},
    protocol::{EventBody, Refusal},
};
use craps_terminal::mega_ball::rules::{Card, MAX_CARDS, MAX_ROUND_STAKE, STAKES};

/// The one target a purchase books.
pub const TARGET: &str = "cards";

fn refusal(rule: &str, reason: impl Into<String>) -> Refusal {
    Refusal::new(rule, reason, None)
}

#[must_use]
pub fn bets_closed() -> Refusal {
    refusal("bets_closed", "The cards are drawing; wait for the result")
}

fn unavailable() -> Refusal {
    refusal("table_unavailable", crate::game::NOT_ON_THIS_NETWORK)
}

/// The count a quote target names: `cards` is one card, `cards:<n>` is `n` (the shared
/// `quote` tool carries a target only; see MB-03's comments).
fn quoted_count(target: &str) -> Option<usize> {
    if target == TARGET {
        return Some(1);
    }
    target.strip_prefix("cards:").and_then(|n| n.parse().ok())
}

impl BallDraw {
    /// The three admission steps for a book of `cards` cards at `price`.
    pub(super) fn admit(&self, cards: usize, price: i64) -> Result<(), Refusal> {
        admission::table_rules(cards, price, &self.unit_symbol)?;
        admission::balance(cards, price, self.spendable)?;
        match &self.house {
            House::Fixture(answer) => answer(cards, price),
            House::Seat => admission::seat_house(
                self.seat.as_ref().ok_or_else(unavailable)?,
                cards,
                price,
                &self.unit_symbol,
            ),
        }
    }

    /// The events of an edit that changed the book: the book, then the cards.
    fn changed(&mut self, command: &str) -> Edit {
        self.sync_rules();
        let total = self.book.total();
        Edit::events(vec![
            EventBody::BookChanged {
                command: command.into(),
                book: self.book.public(),
                locked: std::collections::BTreeSet::new(),
                total_bet: total,
                balance: self.spendable - total,
                reveal_at: None,
            },
            EventBody::GameState {
                state: self.book.state(),
                reveal_at: None,
            },
        ])
    }

    /// The selected price follows the book's after an edit that set it (undo of a reprice,
    /// rebet at the previous price), announced first.
    fn follow_price(&mut self, mut edit: Edit) -> Edit {
        let price = self.book.price();
        if !self.book.is_empty() && price != self.chip {
            self.chip = price;
            edit.events
                .insert(0, EventBody::ChipSelected { chip: price });
        }
        edit
    }

    fn open_for_edits(&self) -> Result<(), Refusal> {
        if self.committed {
            return Err(bets_closed());
        }
        Ok(())
    }

    /// `n` fresh cards from the table's generator, none repeating a held card or each other
    /// (grill Q35: a collision is drawn again, so a purchase is never refused for one).
    fn fresh(&mut self, n: usize) -> Result<Vec<Card>, Refusal> {
        let generator = self.generator.as_mut().ok_or_else(unavailable)?;
        let mut cards: Vec<Card> = Vec::with_capacity(n);
        while cards.len() < n {
            let card = generator.card();
            if !self.book.holds_layout(&card) && !cards.contains(&card) {
                cards.push(card);
            }
        }
        Ok(cards)
    }

    fn buy(&mut self, target: &str, count: u32) -> Result<Edit, Refusal> {
        if target != TARGET {
            return Err(refusal(
                "unknown_target",
                format!("{target} is not on this table; buy cards"),
            ));
        }
        self.open_for_edits()?;
        let count = usize::try_from(count).unwrap_or(usize::MAX);
        if count == 0 {
            return Err(refusal("stake_step", "Buy at least one card"));
        }
        self.purchase(count, self.chip, "place")
    }

    fn purchase(&mut self, count: usize, price: i64, command: &str) -> Result<Edit, Refusal> {
        let total = self.book.count().saturating_add(count);
        self.admit(total, price)?;
        let cards = self.fresh(count)?;
        self.book.buy(cards, price);
        Ok(self.changed(command))
    }

    fn select_chip(&mut self, value: i64) -> Result<Edit, Refusal> {
        if !STAKES.contains(&value) {
            return Err(refusal(
                "chip_unavailable",
                format!("{value} is not a card price at this table"),
            ));
        }
        self.open_for_edits()?;
        let selected = EventBody::ChipSelected { chip: value };
        if self.book.is_empty() || value == self.book.price() {
            self.chip = value;
            self.book.select(value);
            return Ok(Edit::events(vec![selected]));
        }
        // A reprice of every held card, one edit (grill Q37), admitted as a purchase is.
        self.admit(self.book.count(), value)?;
        self.chip = value;
        self.book.reprice(value);
        let mut edit = self.changed("select_chip");
        edit.events.insert(0, selected);
        Ok(edit)
    }

    fn remove(&mut self, target: &str) -> Result<Edit, Refusal> {
        let serial = if target == TARGET {
            self.book.last_serial()
        } else {
            let serial = serial_of(target).ok_or_else(|| {
                refusal("unknown_target", format!("{target} is not on this table"))
            })?;
            Some(serial)
        };
        self.open_for_edits()?;
        match serial {
            Some(serial) if self.book.remove(serial) => Ok(self.changed("remove")),
            _ => Err(refusal(
                "nothing_on_target",
                format!("{target} is not a card you hold"),
            )),
        }
    }

    fn undo(&mut self) -> Result<Edit, Refusal> {
        self.open_for_edits()?;
        // MB-30, MB-38: a restore that holds cards is admitted as a purchase is, against the
        // house as it is now whatever its size (its room can shrink while cards are held),
        // before anything is popped, so a refusal keeps the book and its undo history.
        if let Some((count, price)) = self.book.undo_holding() {
            if count > 0 {
                self.admit(count, price)?;
            }
        }
        if !self.book.undo() {
            return Err(refusal("nothing_to_undo", "No book edit to take back"));
        }
        let edit = self.changed("undo");
        Ok(self.follow_price(edit))
    }

    fn clear(&mut self) -> Result<Edit, Refusal> {
        self.open_for_edits()?;
        if !self.book.clear() {
            return Err(refusal("nothing_on_target", "No card is bought"));
        }
        Ok(self.changed("clear"))
    }

    /// The previous round's count at its price, with fresh cards (grill Q45–Q46).
    fn rebet(&mut self) -> Result<Edit, Refusal> {
        self.open_for_edits()?;
        if !self.book.is_empty() {
            return Err(refusal(
                "book_not_empty",
                "Cards are held; clear them to repeat the last round",
            ));
        }
        let previous = self
            .book
            .previous()
            .ok_or_else(|| refusal("nothing_to_rebet", "No round to repeat yet"))?;
        let edit = self.purchase(previous.count, previous.price, "rebet")?;
        Ok(self.follow_price(edit))
    }

    pub(super) fn apply(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::SelectChip { value } => self.select_chip(*value),
            GameCommand::Place { target, chips } => self.buy(target, *chips),
            GameCommand::Remove { target } => self.remove(target),
            GameCommand::Undo => self.undo(),
            GameCommand::Clear => self.clear(),
            GameCommand::Rebet => self.rebet(),
            // CR-MB8 (MB-44): a favourite is a count of fresh cards at one price (MB-11).
            GameCommand::PlaceFavourite { book } => self.place_favourite(book),
            GameCommand::PlaceNeighbours { .. } | GameCommand::Double => Err(not_at_this_table()),
        }
    }

    /// The hover tooltip of a bundle of `n` cards (`cards` or `cards:<n>`, grill Q38): its
    /// cost at the selected price, the room under the table's limits and the balance with
    /// the rule that binds, and `added`: the would-be book, or the refusal the purchase would
    /// meet, from the same three steps as the purchase.
    pub(super) fn quote_cards(&self, target: &str) -> Result<TargetQuote, Refusal> {
        let count = quoted_count(target)
            .filter(|n| *n > 0)
            .ok_or_else(|| refusal("unknown_target", format!("{target} is not on this table")))?;
        let held = self.book.count();
        let price = self.chip;
        let (room, room_rule) = admission::room(held, price, self.spendable);
        let after = held.saturating_add(count);
        let added = if self.committed {
            Err(bets_closed())
        } else {
            self.admit(after, price)
                .and_then(|()| admission::request(after, price))
        };
        Ok(TargetQuote {
            id: target.into(),
            name: format!("{count} cards at {price}"),
            // A card pays 0 to 999,999:1, which `payout` cannot hold; the pay table is in
            // the roster artifact (grill Q38, Q40).
            payout: 0,
            payout_line: None,
            stake: stake(held, self.book.price()),
            chip: price,
            limit: MAX_ROUND_STAKE,
            room,
            room_rule,
            // The cost row's book is one card: the core's live limit is of one target.
            alone: admission::request(1, price)?,
            added,
        })
    }

    /// The bundle of `n` cards a quote target names (MB-30, codex-d6f8b6fc finding 4), at the
    /// selected price beside the cards held: its own stake, the book after it, the room left
    /// under the card limit, the round stake limit and the balance, and the requests the core
    /// prices (the bundle alone) and admits (the would-be book), both only when the table's
    /// rules admit the would-be book: within the card limit (MB-28: no larger request is
    /// built) and the round stake (MB-38: the ledger rejects a book over it). The house's
    /// room is searched over such books only.
    pub(super) fn quote_bundle(&self, target: &str) -> Option<BundleQuote> {
        let count = quoted_count(target).filter(|n| *n > 0)?;
        let price = self.chip;
        let held = self.book.count();
        let after = held.saturating_add(count);
        let total_after = stake(after, price);
        let left = |room: i64| room.max(0);
        let built = |cards: usize| admission::table_request(cards, price);
        Some(BundleQuote {
            count: u64::try_from(count).unwrap_or(u64::MAX),
            price,
            stake: stake(count, price),
            count_after: u64::try_from(after).unwrap_or(u64::MAX),
            total_after,
            room: vec![
                (
                    admission::CARD_LIMIT,
                    stake(MAX_CARDS.saturating_sub(after), price),
                ),
                (
                    admission::ROUND_STAKE,
                    left(MAX_ROUND_STAKE.saturating_sub(total_after)),
                ),
                (
                    admission::BALANCE,
                    left(self.spendable.saturating_sub(total_after)),
                ),
            ],
            // Priced only when the table admits the purchase: no ledger work for a bundle the
            // table refuses anyway (MB-28's prompt refusal), whose refusal is `added`'s.
            alone: built(after).and_then(|_| built(count)),
            after: built(after),
            max_count: u64::try_from(MAX_CARDS).unwrap_or(u64::MAX),
            request: |count, price| admission::table_request(usize::try_from(count).ok()?, price),
        })
    }
}
