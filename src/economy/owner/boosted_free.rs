//! Free private progress is variant-bound and never enters the financial journal.
use crate::{
    boosted_baccarat::rules::continuation::{PreparedContinuation, Variant},
    economy::{
        hash::Digest,
        journal::ledger::BookStatus,
        owner::{
            private_store::{invalid, Identity, Store},
            Economy, EconomyError,
        },
        units::{AccountId, AtomicPerChip, BookId},
    },
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    anchor: Option<BookId>,
    transition: PreparedContinuation,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Variants {
    records: BTreeMap<Variant, Record>,
}
pub(super) type BoostedFreeStore = Store<Variants>;

impl Economy {
    pub(super) fn open_boosted_free(&mut self, path: &Path) -> Result<(), EconomyError> {
        let identity = self.boosted_free_identity(path)?;
        let store = Store::<Variants>::open(path, identity, ".boosted-private")?;
        for (account, variants) in &store.records {
            self.check_boosted_variants(*account, variants)?;
        }
        store.discard_unpublished()?;
        self.boosted_free = store;
        Ok(())
    }
    fn check_boosted_variants(
        &self,
        account: AccountId,
        variants: &Variants,
    ) -> Result<(), EconomyError> {
        self.ensure_native_unit()?;
        for (variant, record) in &variants.records {
            if *variant != record.transition.before().variant() {
                return Err(invalid());
            }
            self.check_boosted_free_record(account, record)?;
        }
        Ok(())
    }
    fn boosted_free_identity(&self, path: &Path) -> Result<Identity, EconomyError> {
        let genesis = self
            .history
            .first()
            .ok_or(EconomyError::IncompleteGenesis)?;
        Ok(Identity {
            version: 1,
            genesis: Digest::of_json(genesis)?,
            owner: path.into(),
            unit: AtomicPerChip::new(self.state().atomic_per_chip).map_err(|_| invalid())?,
            source: Digest::of_json(&crate::economy::boosted_continuation::producer_hashes())?,
        })
    }
    fn boosted_anchor(
        &self,
        account: AccountId,
        variant: Variant,
    ) -> Result<Option<BookId>, EconomyError> {
        let mut latest = None;
        for (book, record) in &self.state().books {
            if record.account == account && record.table == variant.game() {
                match record.status {
                    BookStatus::Accepted | BookStatus::Settled { .. } => {
                        return Err(EconomyError::BookClosed {
                            book: *book,
                            stage: "unfinished",
                        });
                    }
                    BookStatus::Finalized { .. } => {
                        if record.boosted_continuation.is_some() {
                            latest = Some(*book);
                        }
                    }
                    BookStatus::Voided { .. } => {}
                }
            }
        }
        Ok(latest)
    }
    fn check_boosted_free_record(
        &self,
        account: AccountId,
        record: &Record,
    ) -> Result<(), EconomyError> {
        self.known(account)?;
        record.transition.validate().map_err(|_| invalid())?;
        if let Some(book) = record.anchor {
            record
                .transition
                .follows(self.boosted_plan(account, book)?.transition())
                .map_err(|_| invalid())?;
        }
        Ok(())
    }
    fn boosted_expected_before(
        &self,
        account: AccountId,
        record: &Record,
    ) -> Result<(), EconomyError> {
        let variant = record.transition.before().variant();
        let previous = self
            .boosted_free
            .records
            .get(&account)
            .and_then(|variants| variants.records.get(&variant));
        if let Some(previous) = previous.filter(|previous| previous.anchor == record.anchor) {
            if record.transition.before() != previous.transition.after() {
                return Err(invalid());
            }
            return Ok(());
        }
        self.boosted_expected_origin(account, record)
    }
    fn boosted_expected_origin(
        &self,
        account: AccountId,
        record: &Record,
    ) -> Result<(), EconomyError> {
        if let Some(book) = record.anchor {
            if record.transition.before() != self.boosted_plan(account, book)?.transition().after()
            {
                return Err(invalid());
            }
        } else if record.transition.before().revision() != 0 {
            return Err(invalid());
        }
        Ok(())
    }
    pub(crate) fn acknowledge_boosted_free(
        &mut self,
        account: AccountId,
        transition: PreparedContinuation,
    ) -> Result<(), EconomyError> {
        self.ensure_native_unit()?;
        let variant = transition.before().variant();
        let record = Record {
            anchor: self.boosted_anchor(account, variant)?,
            transition,
        };
        self.check_boosted_free_record(account, &record)?;
        self.boosted_expected_before(account, &record)?;
        let mut variants = self
            .boosted_free
            .records
            .get(&account)
            .cloned()
            .unwrap_or_default();
        variants.records.insert(variant, record);
        if let Err(error) = self.boosted_free.acknowledge(account, variants) {
            self.write_uncertain = true;
            return Err(error);
        }
        Ok(())
    }
    pub(super) fn check_boosted_free_before(
        &self,
        account: AccountId,
        transition: &PreparedContinuation,
    ) -> Result<(), EconomyError> {
        let record = Record {
            anchor: self.boosted_anchor(account, transition.before().variant())?,
            transition: transition.clone(),
        };
        self.boosted_expected_before(account, &record)
    }
    pub(crate) fn latest_boosted_free(
        &self,
        account: AccountId,
        variant: Variant,
    ) -> Result<Option<PreparedContinuation>, EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        let anchor = self.boosted_anchor(account, variant)?;
        let Some(record) = self
            .boosted_free
            .records
            .get(&account)
            .and_then(|variants| variants.records.get(&variant))
        else {
            return Ok(None);
        };
        if record.anchor != anchor {
            return Ok(None);
        }
        self.check_boosted_free_record(account, record)?;
        Ok(Some(record.transition.clone()))
    }
}
