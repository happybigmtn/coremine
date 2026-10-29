//! A Gilt Ball favourite placed again (MB-11; spec "Favourites", story 57, grill Q155–Q156): a
//! saved book is a count of cards at one price, card numbers not kept. Placing it buys that many
//! fresh cards at that price as one edit of the book, all or nothing: admitted as any purchase
//! is (table rules, balance, house; `admission.rs`), so a refusal names the limit that binds and
//! changes nothing. On cards held at another price it is refused: a Gilt Ball book is one price,
//! and a favourite never reprices the cards a player holds.
//!
//! `GameCommand::PlaceFavourite` reaches [`BallDraw::place_favourite`] once CR-MB8 adds its arm
//! to `commands.rs`.
use super::{commands::bets_closed, module::BallDraw};
use crate::{
    game::{Edit, GameCommand, GameModule},
    protocol::{EventBody, PublicBook, Refusal},
};

impl BallDraw {
    /// Places the favourite `book` (cards at one price, by card ID) as one edit: that many fresh
    /// cards at its price.
    ///
    /// # Errors
    /// `bets_closed` while the cards draw; `empty_book`; `unknown_target` for a book that is not
    /// cards at one price; `favourite_price` on cards held at another price; and the purchase's
    /// own refusals (`card_limit`, `table_limit`, `insufficient_balance`, the house's), the
    /// book unchanged.
    pub fn place_favourite(&mut self, book: &PublicBook) -> Result<Edit, Refusal> {
        if self.committed {
            return Err(bets_closed());
        }
        let count = self.describe_book(book)?.chips;
        let Some(price) = book.values().next().copied() else {
            return Err(Refusal::new(
                "empty_book",
                "This favourite holds no card",
                None,
            ));
        };
        if !self.book.is_empty() && self.book.price() != price {
            return Err(Refusal::new(
                "favourite_price",
                format!(
                    "This favourite buys cards at {price}; the cards held are at {}. Clear them, \
                     or select {price} to reprice them, first",
                    self.book.price()
                ),
                None,
            ));
        }
        // The purchase is the grammar's own `place` at the favourite's price; on an empty book the
        // price is selected first, and restored when the purchase is refused.
        let selected = self.chip;
        self.chip = price;
        self.book.select(price);
        let placed = self.apply(&GameCommand::Place {
            target: super::commands::TARGET.into(),
            chips: count,
        });
        let mut edit = match placed {
            Ok(edit) => edit,
            Err(refusal) => {
                self.chip = selected;
                self.book.select(selected);
                return Err(refusal);
            }
        };
        for event in &mut edit.events {
            if let EventBody::BookChanged { command, .. } = event {
                "place_favourite".clone_into(command);
            }
        }
        if price != selected {
            edit.events
                .insert(0, EventBody::ChipSelected { chip: price });
        }
        Ok(edit)
    }
}
