//! Owner acknowledgement of free shoe progress; never a financial event.
mod store;
use crate::economy::owner::dragon_free::store::{invalid, Identity, Record, Store};
use crate::economy::owner::{Economy, EconomyError};
use crate::{
    dragon_tiger::rules::continuation::PreparedContinuation,
    economy::{
        hash::Digest,
        journal::ledger::BookStatus,
        quote::types::GameId,
        units::{AccountId, AtomicPerChip, BookId},
    },
};
use std::path::Path;

pub(super) use crate::economy::owner::dragon_free::store::Store as DragonFreeStore;

impl Economy {
    pub(super) fn open_dragon_free(&mut self, path: &Path) -> Result<(), EconomyError> {
        let identity = self.dragon_free_identity(path)?;
        let store = Store::open(path, identity, ".dragon-private")?;
        if !store.records.is_empty() {
            self.ensure_native_unit()?;
        }
        for (account, record) in &store.records {
            self.check_free_record(*account, record)?;
        }
        store.discard_unpublished()?;
        self.dragon_free = store;
        Ok(())
    }

    fn dragon_free_identity(&self, path: &Path) -> Result<Identity, EconomyError> {
        let genesis = self
            .history
            .first()
            .ok_or(EconomyError::IncompleteGenesis)?;
        let source = [
            include_bytes!("../../../Cargo.lock").as_slice(),
            include_bytes!("../../dragon_tiger/rules.rs").as_slice(),
            include_bytes!("../../dragon_tiger/rules/continuation.rs").as_slice(),
            include_bytes!("../../dragon_tiger/economy.rs").as_slice(),
        ];
        Ok(Identity {
            version: 1,
            genesis: Digest::of_json(genesis)?,
            owner: path.to_owned(),
            unit: AtomicPerChip::new(self.state().atomic_per_chip).map_err(|_| invalid())?,
            source: Digest::of_json(&source.map(Digest::of_bytes))?,
        })
    }

    fn dragon_anchor(&self, account: AccountId) -> Result<Option<BookId>, EconomyError> {
        let mut latest = None;
        for (book, record) in &self.state().books {
            if record.account == account && record.table == GameId::DragonTiger {
                match record.status {
                    BookStatus::Accepted | BookStatus::Settled { .. } => {
                        return Err(EconomyError::BookClosed {
                            book: *book,
                            stage: "unfinished",
                        });
                    }
                    BookStatus::Finalized { .. } => {
                        if record.dragon_continuation.is_some() {
                            latest = Some(*book);
                        }
                    }
                    BookStatus::Voided { .. } => {}
                }
            }
        }
        Ok(latest)
    }

    fn check_free_record(&self, account: AccountId, record: &Record) -> Result<(), EconomyError> {
        self.known(account)?;
        record.transition.validate().map_err(|_| invalid())?;
        if let Some(book) = record.anchor {
            let paid = self.dragon_plan(account, book)?;
            record
                .transition
                .follows(paid.transition())
                .map_err(|_| invalid())?;
        }
        Ok(())
    }

    pub(crate) fn acknowledge_dragon_free(
        &mut self,
        account: AccountId,
        transition: PreparedContinuation,
    ) -> Result<(), EconomyError> {
        self.ensure_native_unit()?;
        let anchor = self.dragon_anchor(account)?;
        let record = Record { anchor, transition };
        self.check_free_record(account, &record)?;
        self.check_free_prestate(account, &record)?;
        if let Err(error) = self.dragon_free.acknowledge(account, record) {
            self.write_uncertain = true;
            return Err(error);
        }
        Ok(())
    }

    fn check_free_prestate(&self, account: AccountId, record: &Record) -> Result<(), EconomyError> {
        if let Some(previous) = self.dragon_free.records.get(&account) {
            if previous.anchor == record.anchor {
                if record.transition.before() != previous.transition.after() {
                    return Err(invalid());
                }
                return Ok(());
            }
        }
        self.check_free_origin(account, record)
    }

    fn check_free_origin(&self, account: AccountId, record: &Record) -> Result<(), EconomyError> {
        if let Some(book) = record.anchor {
            if record.transition.before() != self.dragon_plan(account, book)?.transition().after() {
                return Err(invalid());
            }
        } else if record
            .transition
            .before()
            .revision()
            .map_err(|_| invalid())?
            != 0
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub(super) fn check_dragon_free_before(
        &self,
        account: AccountId,
        transition: &PreparedContinuation,
    ) -> Result<(), EconomyError> {
        let anchor = self.dragon_anchor(account)?;
        if let Some(record) = self.dragon_free.records.get(&account) {
            if record.anchor == anchor && transition.before() != record.transition.after() {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(crate) fn latest_dragon_free(
        &self,
        account: AccountId,
    ) -> Result<Option<PreparedContinuation>, EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        let anchor = self.dragon_anchor(account)?;
        let Some(record) = self.dragon_free.records.get(&account) else {
            return Ok(None);
        };
        if record.anchor != anchor {
            return Ok(None);
        }
        self.check_free_record(account, record)?;
        Ok(Some(record.transition.clone()))
    }
}
