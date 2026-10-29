//! Reopen projection for the exact acknowledged classic hand; no replacement draw.
use crate::{
    blackjack::{
        app::{App, RoundBook},
        rules::Phase,
    },
    economy::{
        adapter::Wallet,
        owner::{Commitment, EconomyError},
    },
};
impl App {
    pub(super) fn restore_owned_hand(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        match wallet.restore_blackjack(self.variant.game()) {
            Ok(Some(restored)) => {
                self.table = restored.table;
                self.variant = restored.variant;
                self.restored_lightning = restored.lightning;
                self.book = restored.paid_now.is_none().then_some(RoundBook {
                    id: restored.book,
                    paid_now: None,
                });
                self.visible_counts = self
                    .table
                    .seats
                    .iter()
                    .map(|seat| seat.hands.iter().map(|hand| hand.cards.len()).collect())
                    .collect();
                self.dealer_visible = if self.table.phase == Phase::Settled {
                    self.table.dealer.len()
                } else {
                    1
                };
                self.focus_turn();
                self.message =
                    "Recovered original Blackjack hand and acknowledged decisions".into();
            }
            Ok(None) => {}
            Err(error) => {
                self.recovery_required = true;
                self.refuse(format!(
                    "Blackjack recovery required: {error}; preserve owner and reopen"
                ));
            }
        }
    }
    pub(super) fn commit_owned_book(&self, wallet: &Wallet) -> Result<Commitment, EconomyError> {
        if self.replay.is_none() && !self.table.replays_recorded_cards() {
            return wallet.commit_blackjack_variant(&self.table, self.variant);
        }
        wallet.commit(self.variant.request(&self.table), &self.variant.rules())
    }
}
