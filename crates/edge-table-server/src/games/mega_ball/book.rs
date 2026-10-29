//! Gilt Ball's book (grill Q17–Q20, Q41–Q46): the cards held at one price, each under its
//! session serial ID `card-<n>`, the purchases that bought them, the undo stack of book
//! edits in this betting window and the previous round's count and price. It knows no
//! rule, price or limit: the module asks admission before every edit that adds or reprices
//! (`admission.rs`), and the cards come from the table's generator.
use crate::protocol::PublicBook;
use craps_terminal::mega_ball::rules::Card;
use serde_json::{json, Value};

/// A held card: its session serial (`card-<n>`), the purchase that bought it, its layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub serial: u64,
    purchase: u64,
    pub card: Card,
}

impl Held {
    /// The card's target ID.
    #[must_use]
    pub fn id(&self) -> String {
        card_id(self.serial)
    }
}

/// The target ID of the card with session serial `serial`.
#[must_use]
pub fn card_id(serial: u64) -> String {
    format!("card-{serial}")
}

/// The serial a `card-<n>` target names.
#[must_use]
pub fn serial_of(target: &str) -> Option<u64> {
    target
        .strip_prefix("card-")
        .and_then(|n| n.parse().ok())
        .filter(|n| *n > 0)
}

/// What one edit can restore: the cards and their price.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Holding {
    cards: Vec<Held>,
    price: i64,
}

/// The last round a book was drawn in: what `rebet` buys again with fresh cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Previous {
    pub count: usize,
    pub price: i64,
}

/// One session's book.
#[derive(Clone, Debug)]
pub struct Book {
    held: Holding,
    undo: Vec<Holding>,
    next_serial: u64,
    next_purchase: u64,
    previous: Option<Previous>,
    last_round: PublicBook,
}

impl Book {
    #[must_use]
    pub fn new(price: i64) -> Self {
        Self {
            held: Holding {
                cards: Vec::new(),
                price,
            },
            undo: Vec::new(),
            next_serial: 1,
            next_purchase: 1,
            previous: None,
            last_round: PublicBook::new(),
        }
    }

    #[must_use]
    pub fn cards(&self) -> &[Held] {
        &self.held.cards
    }

    #[must_use]
    pub fn count(&self) -> usize {
        self.held.cards.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.cards.is_empty()
    }

    /// The price every held card carries (the last price held, when none is).
    #[must_use]
    pub fn price(&self) -> i64 {
        self.held.price
    }

    /// The last drawn round's public book.
    #[must_use]
    pub fn previous_book(&self) -> &PublicBook {
        &self.last_round
    }

    #[must_use]
    pub fn previous(&self) -> Option<Previous> {
        self.previous
    }

    /// Whether `numbers` is already a held card's layout (grill Q35).
    #[must_use]
    pub fn holds_layout(&self, card: &Card) -> bool {
        self.held.cards.iter().any(|held| held.card == *card)
    }

    /// The book's stake: count × price.
    #[must_use]
    pub fn total(&self) -> i64 {
        stake(self.count(), self.held.price)
    }

    /// Each purchase's count of cards still held, in purchase order.
    #[must_use]
    pub fn purchases(&self) -> Vec<usize> {
        let mut counts: Vec<(u64, usize)> = Vec::new();
        for held in &self.held.cards {
            match counts.last_mut() {
                Some((purchase, count)) if *purchase == held.purchase => *count += 1,
                _ => counts.push((held.purchase, 1)),
            }
        }
        counts.into_iter().map(|(_, count)| count).collect()
    }

    /// The public book: each held card at the card price.
    #[must_use]
    pub fn public(&self) -> PublicBook {
        self.held
            .cards
            .iter()
            .map(|held| (held.id(), self.held.price))
            .collect()
    }

    /// The public game state: `{cards: [{id, numbers}], price, purchases, previous?}`.
    #[must_use]
    pub fn state(&self) -> Value {
        let cards: Vec<Value> = self
            .held
            .cards
            .iter()
            .map(|held| json!({"id": held.id(), "numbers": held.card.numbers}))
            .collect();
        let mut state = json!({
            "cards": cards,
            "price": self.held.price,
            "purchases": self.purchases(),
        });
        if let Some(previous) = self.previous {
            state["previous"] = json!({"count": previous.count, "price": previous.price});
        }
        state
    }

    fn remember(&mut self) {
        self.undo.push(self.held.clone());
    }

    /// Buys `cards` (already generated and admitted) at `price` as one purchase.
    pub fn buy(&mut self, cards: Vec<Card>, price: i64) {
        self.remember();
        let purchase = self.next_purchase;
        self.next_purchase += 1;
        self.held.price = price;
        for card in cards {
            let serial = self.next_serial;
            self.next_serial += 1;
            self.held.cards.push(Held {
                serial,
                purchase,
                card,
            });
        }
    }

    /// Reprices every held card (already admitted) as one edit.
    pub fn reprice(&mut self, price: i64) {
        self.remember();
        self.held.price = price;
    }

    /// Sets the price of an empty book (a chip selection, not an edit).
    pub fn select(&mut self, price: i64) {
        if self.is_empty() {
            self.held.price = price;
        }
    }

    /// Removes the card with serial `serial` as one edit; false when it is not held.
    pub fn remove(&mut self, serial: u64) -> bool {
        let Some(at) = self.held.cards.iter().position(|h| h.serial == serial) else {
            return false;
        };
        self.remember();
        self.held.cards.remove(at);
        true
    }

    /// The newest card's serial.
    #[must_use]
    pub fn last_serial(&self) -> Option<u64> {
        self.held.cards.last().map(|held| held.serial)
    }

    /// Removes every card as one edit; false when none is held.
    pub fn clear(&mut self) -> bool {
        if self.is_empty() {
            return false;
        }
        self.remember();
        self.held.cards.clear();
        true
    }

    /// What `undo` would restore, as its count of cards and their price (MB-30: admitted
    /// before it is restored); `None` when there is no edit to take back.
    #[must_use]
    pub fn undo_holding(&self) -> Option<(usize, i64)> {
        self.undo
            .last()
            .map(|holding| (holding.cards.len(), holding.price))
    }

    /// Restores the book as it was before the last edit; false when there is none.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(held) => {
                self.held = held;
                true
            }
            None => false,
        }
    }

    /// The book was drawn: it becomes the previous round and the table is empty again, with
    /// a new betting window.
    pub fn drawn(&mut self) {
        self.last_round = self.public();
        self.previous = Some(Previous {
            count: self.count(),
            price: self.held.price,
        });
        self.held.cards.clear();
        self.undo.clear();
    }
}

/// The stake of `count` cards at `price`.
#[must_use]
pub fn stake(count: usize, price: i64) -> i64 {
    i64::try_from(count).map_or(i64::MAX, |n| n.saturating_mul(price))
}
