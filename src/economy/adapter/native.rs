//! Native outcomes are exposed only after owner settlement succeeds.
//! A durable owner acknowledges the journal append before returning an outcome.
use super::{next_draw, Wallet};
use crate::economy::{
    journal::events::RefusalReason,
    journal::ledger::BookStatus,
    owner::{BookRequest, Commitment, EconomyError, Payout},
    quote::types::{GameId, QuoteRequest},
    run_draw::{NativeInputs, NativeRound},
    run_session::{RunError, RunRound},
    units::{BookId, Cents},
};

#[derive(Debug)]
pub struct NativeReceipt {
    pub book: BookId,
    /// One-based nonvoid book ordinal for this account and game, surviving restarts.
    pub round: u64,
    pub outcome: NativeRound,
    pub gross: Cents,
    pub payout: Payout,
}

/// Available CHIPS immediately before and after this book's original settlement.
/// Later deposits and queued payments do not rewrite the historical receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeBalances {
    pub before_credit: Cents,
    pub after_credit: Cents,
}

#[derive(Debug)]
pub enum NativePlay {
    Settled(NativeReceipt),
    Refused(RefusalReason),
}

/// Durable stage of a native book whose reveal can be reconstructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRecoveryStage {
    Accepted,
    Settled,
    Finalized,
}

/// This seat's oldest unresolved right, or its latest completed native reveal.
#[derive(Clone, Debug)]
pub enum NativeRecovery {
    None,
    Recoverable {
        book: BookId,
        request: QuoteRequest,
        stage: NativeRecoveryStage,
    },
    /// Historical acceptance has no durable outcome contract; never guess its chance.
    OpaqueUnresolved {
        book: BookId,
    },
}

impl Wallet {
    /// Reads a finalized native result without advancing economic time or writing events.
    /// # Errors
    /// A foreign, opaque or unfinished book, incompatible sampler, or uncertain write.
    pub fn finalized_native_receipt(&self, book: BookId) -> Result<NativeReceipt, EconomyError> {
        let (draw, payout) = self.economy().finalized_native(self.account, book)?;
        Ok(NativeReceipt {
            book,
            round: self.native_round_number(book)?,
            outcome: draw.round().clone(),
            gross: draw.gross(),
            payout,
        })
    }

    /// Reads the original settlement balances from the validated, scaled journal history.
    /// # Errors
    /// A foreign, opaque, unsettled book, invalid prefix, or uncertain durable write.
    pub fn native_receipt_balances(&self, book: BookId) -> Result<NativeBalances, EconomyError> {
        let (before_credit, after_credit) = self
            .economy()
            .native_settlement_balances(self.account, book)?;
        Ok(NativeBalances {
            before_credit,
            after_credit,
        })
    }

    /// Discovers this account's native recovery right without advancing time or chance.
    /// Unresolved books precede completed reveals, including opaque historical rights.
    /// # Errors
    /// An uncertain journal append requires strict reopen before reading authoritative state.
    pub fn native_recovery(&self, game: GameId) -> Result<NativeRecovery, EconomyError> {
        let economy = self.economy();
        economy.ensure_ready()?;
        let mut latest = NativeRecovery::None;
        for (book, record) in &economy.state().books {
            if record.account != self.account || record.table != game {
                continue;
            }
            let stage = match record.status {
                BookStatus::Accepted => NativeRecoveryStage::Accepted,
                BookStatus::Settled { .. } => NativeRecoveryStage::Settled,
                BookStatus::Finalized { .. } => NativeRecoveryStage::Finalized,
                BookStatus::Voided { .. } => continue,
            };
            let recovery = record.draw_plan.as_ref().map_or_else(
                || match stage {
                    NativeRecoveryStage::Finalized => NativeRecovery::None,
                    NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                        NativeRecovery::OpaqueUnresolved { book: *book }
                    }
                },
                |plan| NativeRecovery::Recoverable {
                    book: *book,
                    request: plan.request().clone(),
                    stage,
                },
            );
            if stage != NativeRecoveryStage::Finalized {
                return Ok(recovery);
            }
            latest = recovery;
        }
        Ok(latest)
    }

    /// Plays one owner-issued Run capability with durable native inputs and settlement.
    /// # Errors
    /// A foreign/stale capability, ordinary admission or durable owner failure.
    pub fn play_recoverable_run_round(
        &self,
        token: RunRound,
        inputs: NativeInputs,
    ) -> Result<NativePlay, RunError> {
        if token.account != self.account {
            return Err(RunError::WrongToken);
        }
        let committed = self.economy_mut().commit_native_run(token, inputs)?;
        match committed {
            Commitment::Accepted(book) => Ok(NativePlay::Settled(self.resume_draw(book)?)),
            Commitment::Refused(reason) => Ok(NativePlay::Refused(reason)),
        }
    }

    /// Admits an ordinary book before privately freezing local native demonstration chance.
    /// # Errors
    /// Quote, entropy or durable owner failures; no successful outcome is exposed on error.
    pub fn play_recoverable(
        &self,
        request: QuoteRequest,
        inputs: NativeInputs,
    ) -> Result<NativePlay, EconomyError> {
        let committed = {
            let mut owner = self.economy_mut();
            let draw_key = next_draw(&owner, request.game)?;
            let quote = owner.quotes().quote(&request)?;
            owner.commit_native(
                BookRequest {
                    account: self.account,
                    request,
                    quote,
                    draw_key,
                    run: None,
                },
                inputs,
            )?
        };
        match committed {
            Commitment::Accepted(book) => Ok(NativePlay::Settled(self.resume_draw(book)?)),
            Commitment::Refused(reason) => Ok(NativePlay::Refused(reason)),
        }
    }

    /// Plays a fresh American book using the owner's declared atomic denomination.
    /// # Errors
    /// Invalid books, unsupported denominations, entropy or durable owner failures.
    pub fn play_recoverable_american(
        &self,
        request: QuoteRequest,
    ) -> Result<NativePlay, EconomyError> {
        let committed = {
            let mut owner = self.economy_mut();
            let draw_key = next_draw(&owner, request.game)?;
            let quote = owner.quotes().quote(&request)?;
            owner.commit_native_american(BookRequest {
                account: self.account,
                request,
                quote,
                draw_key,
                run: None,
            })?
        };
        match committed {
            Commitment::Accepted(book) => Ok(NativePlay::Settled(self.resume_draw(book)?)),
            Commitment::Refused(reason) => Ok(NativePlay::Refused(reason)),
        }
    }

    /// Recovers this account's exact accepted native book, without a new seed or admission.
    /// # Errors
    /// A foreign/opaque book, incompatible sampler, uncertain write, or settlement failure.
    pub fn resume_draw(&self, book: BookId) -> Result<NativeReceipt, EconomyError> {
        let (draw, payout) = self.economy_mut().resume_native(self.account, book)?;
        Ok(NativeReceipt {
            book,
            round: self.native_round_number(book)?,
            outcome: draw.round().clone(),
            gross: draw.gross(),
            payout,
        })
    }

    pub(super) fn native_round_number(&self, book: BookId) -> Result<u64, EconomyError> {
        let economy = self.economy();
        economy.ensure_ready()?;
        let record = economy
            .state()
            .books
            .get(&book)
            .ok_or(EconomyError::UnknownBook(book))?;
        if record.account != self.account {
            return Err(EconomyError::ForeignNativeBook(book));
        }
        let count = economy
            .state()
            .books
            .range(..=book)
            .filter(|(_, candidate)| {
                candidate.account == self.account
                    && candidate.table == record.table
                    && !matches!(candidate.status, BookStatus::Voided { .. })
            })
            .count();
        u64::try_from(count)
            .map_err(|_| crate::economy::journal::ledger::DomainError::Overflow.into())
    }
}
