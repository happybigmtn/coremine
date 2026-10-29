//! Restore acknowledged original chance, never redraw an accepted wager.
use crate::{
    boosted_baccarat::{
        app::App,
        economy,
        rules::{
            continuation::{PreparedContinuation, Variant},
            Round,
        },
    },
    economy::{
        adapter::{
            refusal_text, BoostedReceipt, NativeRecovery, NativeRecoveryStage, Play, Wallet,
        },
        quote::types::TableState,
        units::BookId,
    },
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Recovery {
    Ready,
    Required,
}
impl App {
    fn variant(&self) -> Result<Variant, String> {
        let game = self.table.rules.game;
        if game == Variant::Lightning.game() {
            return Ok(Variant::Lightning);
        }
        if game == Variant::Golden.game() {
            return Ok(Variant::Golden);
        }
        Err("Unsupported boosted variant".into())
    }
    pub(super) fn recover_boosted(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        self.recovery = Recovery::Required;
        match self.restore_boosted(&wallet) {
            Ok(()) => {
                self.recovery = Recovery::Ready;
                self.sync_balance();
            }
            Err(error) => self.refuse(format!("Boosted recovery unavailable: {error} · reopen")),
        }
    }
    fn restore_boosted(&mut self, wallet: &Wallet) -> Result<(), String> {
        let variant = self.variant()?;
        let recovery = wallet
            .boosted_recovery(variant)
            .map_err(|error| error.to_string())?;
        self.restore_paid_recovery(wallet, recovery)?;
        if let Some(free) = wallet
            .boosted_free_progress(variant)
            .map_err(|error| error.to_string())?
        {
            self.table.restore_presentation(&free)?;
            self.table.book.clear();
            self.table.settle(free.round().clone())?;
        }
        Ok(())
    }
    fn restore_paid_recovery(
        &mut self,
        wallet: &Wallet,
        recovery: NativeRecovery,
    ) -> Result<(), String> {
        match recovery {
            NativeRecovery::None => {}
            NativeRecovery::OpaqueUnresolved { book } => {
                return Err(format!(
                    "Book {} has opaque chance; accepted right stays locked",
                    book.0
                ));
            }
            NativeRecovery::Recoverable { book, stage, .. } => {
                self.restore_boosted_book(wallet, book, stage)?;
            }
        }
        Ok(())
    }
    fn restore_boosted_book(
        &mut self,
        wallet: &Wallet,
        book: BookId,
        stage: NativeRecoveryStage,
    ) -> Result<(), String> {
        let receipt = match stage {
            NativeRecoveryStage::Finalized => wallet.finalized_boosted_receipt(book),
            NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                wallet.resume_boosted(book)
            }
        }
        .map_err(|error| error.to_string())?;
        self.project_boosted(wallet, &receipt)
    }
    fn project_boosted(&mut self, wallet: &Wallet, receipt: &BoostedReceipt) -> Result<(), String> {
        self.payable = None;
        self.refusal = None;
        if self.projected_book == Some(receipt.book) {
            self.settled_notice(receipt);
            return Ok(());
        }
        let book = crate::economy::boosted_continuation::stakes(&receipt.request, receipt.book)
            .map_err(|error| error.to_string())?;
        let balances = wallet
            .boosted_receipt_balances(receipt.book)
            .map_err(|error| error.to_string())?;
        self.table.restore_presentation(&receipt.transition)?;
        self.table.book = book;
        self.table.balance = balances.before_credit.0;
        self.table.settle(receipt.transition.round().clone())?;
        if let Some(meta) = self.table.completed.as_mut() {
            meta.balance_after = balances.after_credit.0;
        }
        self.projected_book = Some(receipt.book);
        self.pending = None;
        self.settled_notice(receipt);
        Ok(())
    }
    fn settled_notice(&mut self, receipt: &BoostedReceipt) {
        if let Some(pending) = self.pending.as_mut() {
            // Recovery can pay before the original reveal has finished.
            pending.paid_now = receipt.payout.paid_now.0;
            self.message = format!("Book {} settled · reveal continues", receipt.book.0);
        } else {
            self.message = format!(
                "Book {} settled · paid {} · queued {} · b bet · r repeat",
                receipt.book.0, receipt.payout.paid_now, receipt.payout.queued
            );
        }
    }
    pub(super) fn durable_free(&mut self) -> Option<(Round, i64)> {
        let Some(wallet) = self.wallet.clone() else {
            return Some((self.table.next_round(), 0));
        };
        let plan = self
            .table
            .prepare_continuation()
            .map_err(|error| self.refuse(error))
            .ok()?;
        if let Err(error) = wallet.acknowledge_boosted_free(plan.clone()) {
            self.recovery = Recovery::Required;
            self.refuse(format!("Private boosted write failed: {error} · reopen"));
            return None;
        }
        self.install_prepared(&plan).map(|round| (round, 0))
    }
    fn install_prepared(&mut self, plan: &PreparedContinuation) -> Option<Round> {
        self.table
            .install_continuation(plan)
            .map_err(|error| {
                self.recovery = Recovery::Required;
                self.refuse(error);
            })
            .ok()
    }
    pub(super) fn durable_paid(&mut self, wallet: &Wallet) -> Option<(Round, i64)> {
        let plan = self
            .table
            .prepare_continuation()
            .map_err(|error| self.refuse(error))
            .ok()?;
        let mut request = economy::request(&self.table, &self.table.book)
            .map_err(|error| self.refuse(error.to_string()))
            .ok()?;
        request.table = TableState::Shoe {
            shoe: plan.quote_shoe(),
        };
        let played =
            wallet.play_recoverable_boosted(request, plan, &economy::rules(self.table.rules));
        self.install_played(played)
    }
    fn install_played(
        &mut self,
        played: Result<Play<PreparedContinuation>, crate::economy::owner::EconomyError>,
    ) -> Option<(Round, i64)> {
        let (plan, book, paid) = match played {
            Ok(Play::Settled {
                book,
                outcome,
                payout,
                ..
            }) => (outcome, book, payout.paid_now.0),
            Ok(Play::Unsettled { outcome, payable }) => {
                let book = payable.book;
                self.payable = Some(payable);
                (outcome, book, 0)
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
        let round = self.install_prepared(&plan)?;
        self.projected_book = Some(book);
        Some((round, paid))
    }
    pub(super) fn retry_boosted(&mut self) -> bool {
        if self.recovery == Recovery::Ready && self.payable.is_none() {
            return false;
        }
        self.recover_boosted();
        true
    }
    pub(super) fn handle_recovery(&mut self, key: crossterm::event::KeyEvent) -> bool {
        use crossterm::event::KeyCode;
        if self.recovery == Recovery::Ready && self.payable.is_none() {
            return false;
        }
        if key.code == KeyCode::Char(' ') || key.code == KeyCode::Enter {
            self.recover_boosted();
        }
        true
    }
}
