//! Projects only acknowledged Baccarat chance and its original economic right.
use super::{economy, App, Hand, Wallet};
use crate::{
    baccarat::rules::continuation::PreparedContinuation,
    economy::adapter::{refusal_text, BaccaratReceipt, NativeRecovery, NativeRecoveryStage, Play},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Recovery {
    Ready,
    Required,
}

impl App {
    pub(super) fn recover_baccarat(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        self.recovery = Recovery::Required;
        if let Err(error) = self.restore_paid_baccarat(&wallet) {
            self.refuse(format!(
                "Baccarat recovery unavailable: {error} · Space retries"
            ));
            return;
        }
        let (free, selected) = match wallet.baccarat_free_progress() {
            Ok(free) => free,
            Err(error) => {
                self.refuse(format!("Private shoe unavailable: {error} · reopen"));
                return;
            }
        };
        for plan in free {
            if let Err(error) = self.project_free(&plan) {
                self.refuse(error);
                return;
            }
        }
        if let Some(selected) = selected {
            self.table_index = usize::from(selected);
        }
        self.recovery = Recovery::Ready;
        self.sync_balance();
    }

    fn restore_paid_baccarat(&mut self, wallet: &Wallet) -> Result<(), String> {
        let recovery = wallet
            .baccarat_recovery()
            .map_err(|error| error.to_string())?;
        match recovery {
            NativeRecovery::None => self.restore_completed_seats(wallet),
            NativeRecovery::OpaqueUnresolved { book } => Err(format!(
                "Book {} has opaque chance; accepted right stays locked",
                book.0
            )),
            NativeRecovery::Recoverable { book, stage, .. } => {
                self.restore_baccarat_book(wallet, book, stage)
            }
        }
    }

    fn restore_baccarat_book(
        &mut self,
        wallet: &Wallet,
        book: crate::economy::units::BookId,
        stage: NativeRecoveryStage,
    ) -> Result<(), String> {
        let receipt = match stage {
            NativeRecoveryStage::Finalized => wallet.finalized_baccarat_receipt(book),
            NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                wallet.resume_baccarat(book)
            }
        }
        .map_err(|error| error.to_string())?;
        self.project_receipt(wallet, &receipt)?;
        self.restore_completed_seats(wallet)
    }

    fn restore_completed_seats(&mut self, wallet: &Wallet) -> Result<(), String> {
        for receipt in wallet
            .baccarat_completed_seats()
            .map_err(|error| error.to_string())?
        {
            self.project_receipt(wallet, &receipt)?;
        }
        Ok(())
    }

    fn project_receipt(
        &mut self,
        wallet: &Wallet,
        receipt: &BaccaratReceipt,
    ) -> Result<(), String> {
        let seat = usize::from(receipt.transition.before().seat());
        self.table_index = seat;
        self.joined[seat] = true;
        self.payable = None;
        self.refusal = None;
        self.hidden = 0;
        if self.projected_books.get(&seat) == Some(&receipt.book) {
            return Ok(());
        }
        let book = crate::economy::baccarat_continuation::stakes(&receipt.request, receipt.book)
            .map_err(|error| error.to_string())?;
        let balances = wallet
            .baccarat_receipt_balances(receipt.book)
            .map_err(|error| error.to_string())?;
        self.table_mut().restore_presentation(&receipt.transition)?;
        self.table_mut().stakes = book;
        self.table_mut().balance = balances.before_credit.0;
        self.table_mut().settle(receipt.transition.hand().clone());
        if let Some(meta) = self.table_mut().completed.as_mut() {
            meta.balance_after = balances.after_credit.0;
        }
        self.projected_books.insert(seat, receipt.book);
        self.payable = None;
        self.hidden = 0;
        self.reveal = None;
        self.refusal = None;
        Ok(())
    }

    fn project_free(&mut self, plan: &PreparedContinuation) -> Result<(), String> {
        let seat = usize::from(plan.before().seat());
        self.tables[seat].restore_presentation(plan)?;
        self.tables[seat].stakes.clear();
        self.tables[seat].settle(plan.hand().clone());
        self.joined[seat] = true;
        Ok(())
    }

    pub(super) fn durable_free(&mut self, wallet: &Wallet) -> Option<Hand> {
        let plan = match self.table().prepare_continuation(self.table_index as u8) {
            Ok(plan) => plan,
            Err(error) => {
                self.refuse(error);
                return None;
            }
        };
        if let Err(error) = wallet.acknowledge_baccarat_free(plan.clone()) {
            self.recovery = Recovery::Required;
            self.refuse(format!("Private shoe write failed: {error} · reopen"));
            return None;
        }
        match self.table_mut().install_continuation(&plan) {
            Ok(hand) => Some(hand),
            Err(error) => {
                self.recovery = Recovery::Required;
                self.refuse(error);
                None
            }
        }
    }

    pub(super) fn durable_paid(&mut self, wallet: &Wallet) -> Option<Hand> {
        let mut candidate = self.table().clone();
        let submission = candidate
            .submit()
            .map_err(|error| self.refuse(error))
            .ok()?;
        let plan = candidate
            .prepare_continuation(self.table_index as u8)
            .map_err(|error| self.refuse(error))
            .ok()?;
        let request = economy::request(
            &candidate.stakes,
            plan.quote_shoe(),
            candidate.no_commission,
        );
        let played = wallet.play_recoverable_baccarat(request, plan, &economy::rules(&candidate));
        let (plan, book) = match played {
            Ok(Play::Settled {
                book,
                outcome,
                payout,
                ..
            }) => {
                self.hidden = payout.paid_now.0;
                (outcome, book)
            }
            Ok(Play::Unsettled { outcome, payable }) => {
                let book = payable.book;
                self.hidden = 0;
                self.payable = Some(payable);
                (outcome, book)
            }
            Ok(Play::Refused(reason)) => {
                self.refuse(refusal_text(reason));
                return None;
            }
            Err(error) => {
                self.recovery = Recovery::Required;
                self.refuse(format!("Economy error: {error}"));
                return None;
            }
        };
        let hand = candidate
            .install_continuation(&plan)
            .map_err(|error| {
                self.recovery = Recovery::Required;
                self.refuse(error);
            })
            .ok()?;
        self.tables[self.table_index] = candidate;
        self.submission = Some((self.table_index, submission));
        self.projected_books.insert(self.table_index, book);
        Some(hand)
    }

    pub(super) fn handle_recovery_or_reveal(&mut self, key: crossterm::event::KeyEvent) -> bool {
        use crossterm::event::KeyCode;
        if self.recovery == Recovery::Required || self.payable.is_some() {
            if key.code == KeyCode::Char(' ') || key.code == KeyCode::Enter {
                self.recover_baccarat();
            }
            return true;
        }
        if self.busy() {
            if key.code == KeyCode::Char(' ') || key.code == KeyCode::Enter {
                self.finish();
            }
            return true;
        }
        false
    }

    pub(super) fn retry_baccarat(&mut self) -> bool {
        if self.recovery == Recovery::Ready && self.payable.is_none() {
            return false;
        }
        self.recover_baccarat();
        true
    }
}
