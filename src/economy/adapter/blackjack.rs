//! Public owned classic Blackjack deal, decision and durable reopen seams.
use crate::{
    blackjack::rules::{Decision, Table},
    economy::{
        adapter::{next_draw, Wallet},
        owner::{BookRequest, Commitment, EconomyError},
        units::BookId,
    },
};

/// Original live table (including private hole) for the owning game only, never a public renderer.
pub(crate) struct BlackjackRestore {
    pub book: BookId,
    pub table: Table,
    pub paid_now: Option<i64>,
    pub variant: crate::blackjack::economy::Variant,
    pub lightning: Option<crate::lightning_blackjack::rules::Lightning>,
}
impl Wallet {
    /// Acknowledges the exact real deal with its quote/debit before the game reveals it.
    /// # Errors
    /// Invalid/stale table, legacy pending right, admission/clock or uncertain durable write.
    pub fn commit_blackjack(&self, table: &Table) -> Result<Commitment, EconomyError> {
        self.commit_blackjack_variant(table, crate::blackjack::economy::Variant::Classic)
    }
    pub(crate) fn commit_blackjack_variant(
        &self,
        table: &Table,
        variant: crate::blackjack::economy::Variant,
    ) -> Result<Commitment, EconomyError> {
        let mut owner = self.economy_mut();
        let prepared = owner.prepare_blackjack(self.account, table, variant)?;
        let request = prepared.request().map_err(|_| {
            crate::economy::blackjack_continuation::invalid(BookId(0), "invalid Blackjack request")
        })?;
        let quote = owner.quotes().quote(&request)?;
        let draw_key = next_draw(&owner, request.game)?;
        owner.commit_blackjack(
            BookRequest {
                account: self.account,
                request,
                quote,
                draw_key,
                run: None,
            },
            prepared,
        )
    }
    /// Atomically acknowledges the actual reachable action and any priced contingent debit.
    /// # Errors
    /// Foreign/opaque/closed right, invalid action, insufficient balance or uncertain append.
    pub fn decide_blackjack(&self, book: BookId, action: Decision) -> Result<(), EconomyError> {
        self.economy_mut()
            .decide_blackjack(self.account, book, action)
    }
    pub(crate) fn has_blackjack_right(&self, book: BookId) -> bool {
        self.economy()
            .state()
            .books
            .get(&book)
            .is_some_and(|r| r.account == self.account && r.blackjack_continuation.is_some())
    }
    pub(crate) fn restore_blackjack(
        &self,
        game: crate::economy::quote::types::GameId,
    ) -> Result<Option<BlackjackRestore>, EconomyError> {
        self.economy_mut().restore_blackjack(self.account, game)
    }
}
