//! Projects the original accepted Dragon Tiger deal after durable owner acknowledgement.

use super::{economy, App, Bet, Pending, Round, Wallet};
use crate::{
    dragon_tiger::rules::continuation::PreparedContinuation,
    economy::{
        adapter::{DragonReceipt, NativeRecovery, NativeRecoveryStage},
        quote::types::{QuoteRequest, Target},
        units::BookId,
    },
};
use std::{collections::BTreeMap, time::Duration};
use tachyonfx::EffectManager;

fn recovered_book(request: &QuoteRequest) -> Result<BTreeMap<Bet, i64>, String> {
    let mut book = BTreeMap::<Bet, i64>::new();
    for leg in &request.legs {
        let bet = Bet::ALL
            .into_iter()
            .find(|bet| economy::family(*bet) == leg.family && leg.target == Target::None)
            .ok_or("Recovery wager is unavailable · accepted right stays locked")?;
        let total = book.entry(bet).or_default();
        *total = total
            .checked_add(leg.stake.0)
            .ok_or("Recovery stake overflow")?;
    }
    Ok(book)
}

impl App {
    pub(super) fn handle_recovery_key(&mut self, key: crossterm::event::KeyEvent) -> bool {
        if !self.lifecycle.recovering {
            return false;
        }
        if matches!(
            key.code,
            crossterm::event::KeyCode::Enter | crossterm::event::KeyCode::Char(' ')
        ) {
            if self.pending.is_some() {
                self.finish();
            } else {
                self.start_deal(false);
            }
        }
        true
    }

    pub(super) fn handle_pending_key(&mut self, key: crossterm::event::KeyEvent) -> bool {
        if self.pending.is_none() {
            return false;
        }
        if matches!(
            key.code,
            crossterm::event::KeyCode::Enter | crossterm::event::KeyCode::Char(' ')
        ) {
            self.finish();
        }
        true
    }

    pub(super) fn begin_round(&mut self, round: Round) {
        self.pending = Some(Pending {
            round,
            elapsed: Duration::ZERO,
        });
        self.last_faces = 0;
        self.effects = EffectManager::default();
        self.chip_cues.clear();
        self.message = "Dragon then Tiger reveals · betting locked".into();
        self.sync_balance();
        if self.reduced_motion {
            self.finish();
        }
    }

    pub(super) fn install_accepted(&mut self, prepared: &PreparedContinuation) -> Option<Round> {
        match self.table.install_continuation(prepared) {
            Ok(round) => Some(round),
            Err(error) => {
                self.lifecycle.recovering = true;
                self.refuse(format!(
                    "Accepted shoe unavailable: {error} · reopen the journal"
                ));
                None
            }
        }
    }

    pub(super) fn read_receipt_balances(&mut self, wallet: &Wallet, book: BookId) -> bool {
        match wallet.dragon_receipt_balances(book) {
            Ok(balances) => {
                self.receipt_balances = Some(balances);
                true
            }
            Err(error) => {
                self.lifecycle.recovering = true;
                self.refuse(format!(
                    "Book {} receipt unavailable: {error} · reopen",
                    book.0
                ));
                false
            }
        }
    }

    pub(super) fn finish_receipt_projection(&mut self) {
        if let Some(balances) = self.receipt_balances.take() {
            if let Some(completed) = &mut self.table.completed {
                completed.balance_after = balances.after_credit.0;
            }
        }
    }

    pub(super) fn recover_dragon_book(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let recovery = match wallet.dragon_recovery() {
            Ok(recovery) => recovery,
            Err(error) => {
                self.lifecycle.recovering = true;
                self.refuse(format!(
                    "Recovery unavailable: {error} · reopen the durable journal"
                ));
                return;
            }
        };
        match recovery {
            NativeRecovery::None => self.lifecycle.recovering = false,
            NativeRecovery::OpaqueUnresolved { book } => {
                self.lifecycle.recovering = true;
                self.refuse(format!(
                    "Book {} has opaque chance · accepted right stays locked",
                    book.0
                ));
            }
            NativeRecovery::Recoverable {
                book,
                request,
                stage,
            } => {
                self.restore_dragon_book(&wallet, book, &request, stage);
            }
        }
    }

    fn restore_dragon_book(
        &mut self,
        wallet: &Wallet,
        book: BookId,
        request: &QuoteRequest,
        stage: NativeRecoveryStage,
    ) {
        self.lifecycle.recovering = true;
        let restored = match stage {
            NativeRecoveryStage::Finalized => wallet.finalized_dragon_receipt(book),
            NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                wallet.resume_dragon(book)
            }
        };
        let receipt = match restored {
            Ok(receipt) => receipt,
            Err(error) => {
                self.refuse(format!(
                    "Book {} recovery failed: {error} · Space retries",
                    book.0
                ));
                return;
            }
        };
        if &receipt.request != request {
            self.refuse("Recovered request changed · accepted right stays locked".into());
            return;
        }
        if self.project_dragon_receipt(wallet, &receipt).is_some()
            && stage == NativeRecoveryStage::Finalized
        {
            self.finish();
        }
    }

    fn project_dragon_receipt(&mut self, wallet: &Wallet, receipt: &DragonReceipt) -> Option<()> {
        let book = match recovered_book(&receipt.request) {
            Ok(book) => book,
            Err(error) => {
                self.refuse(error);
                return None;
            }
        };
        let previous_round = match receipt.transition.after().revision() {
            Ok(revision) => revision.checked_sub(1),
            Err(_) => None,
        };
        let Some(previous_round) = previous_round else {
            self.refuse("Recovered shoe revision is invalid · accepted right stays locked".into());
            return None;
        };
        if !self.read_receipt_balances(wallet, receipt.book) {
            return None;
        }
        if self.drawn_book == Some(receipt.book) && self.table.book.is_empty() {
            self.receipt_balances = None;
            self.payable = None;
            self.lifecycle.recovering = false;
            self.refusal = None;
            self.sync_balance();
            return Some(());
        }
        if let Err(error) = self.table.restore_continuation(receipt.transition.after()) {
            self.refuse(format!(
                "Recovered shoe is invalid: {error} · accepted right stays locked"
            ));
            return None;
        }
        self.table.book = book;
        self.table.rounds = previous_round;
        self.drawn_book = Some(receipt.book);
        self.hidden = receipt.payout.paid_now.0;
        self.payable = None;
        self.lifecycle.recovering = false;
        self.refusal = None;
        self.begin_round(receipt.transition.round());
        Some(())
    }

    pub(super) fn retry_dragon_payable(&mut self) -> bool {
        let (Some(wallet), Some(mut payable)) = (self.wallet.clone(), self.payable.take()) else {
            return false;
        };
        match wallet.resume_dragon(payable.book) {
            Ok(receipt) => {
                if self.read_receipt_balances(&wallet, receipt.book) {
                    self.finish_receipt_projection();
                    self.lifecycle.recovering = false;
                    self.refusal = None;
                    self.message = format!(
                        "Book {} settled · {} paid · {} queued",
                        receipt.book.0, receipt.payout.paid_now, receipt.payout.queued
                    );
                }
            }
            Err(error) => {
                payable.error = error;
                self.refuse(payable.text());
                self.payable = Some(payable);
                self.lifecycle.recovering = true;
            }
        }
        self.sync_balance();
        true
    }
    pub(super) fn play_free(&mut self, wallet: &Wallet) -> Option<Round> {
        let prepared = match self.table.prepare_continuation() {
            Ok(prepared) => prepared,
            Err(error) => {
                self.refuse(error.to_string());
                return None;
            }
        };
        if let Err(error) = wallet.acknowledge_dragon_free(prepared.clone()) {
            self.lifecycle.recovering = true;
            self.refuse(format!(
                "Free shoe not acknowledged: {error} · reopen before dealing"
            ));
            return None;
        }
        self.receipt_balances = None;
        self.install_accepted(&prepared)
    }

    pub(super) fn restore_free_progress(&mut self) {
        if self.lifecycle.recovering {
            return;
        }
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let prepared = match wallet.dragon_free_progress() {
            Ok(Some(prepared)) => prepared,
            Ok(None) => return,
            Err(error) => {
                self.lifecycle.recovering = true;
                self.refuse(format!("Free shoe recovery unavailable: {error} · reopen"));
                return;
            }
        };
        if let Err(error) = self.project_free_progress(&prepared) {
            self.lifecycle.recovering = true;
            self.refuse(error);
        }
    }

    fn project_free_progress(&mut self, prepared: &PreparedContinuation) -> Result<(), String> {
        let previous_round = prepared
            .after()
            .revision()
            .map_err(|error| error.to_string())?
            .checked_sub(1)
            .ok_or("Invalid free shoe revision")?;
        self.table
            .restore_continuation(prepared.after())
            .map_err(|error| error.to_string())?;
        self.table.rounds = previous_round;
        self.receipt_balances = None;
        self.begin_round(prepared.round());
        Ok(())
    }
}
