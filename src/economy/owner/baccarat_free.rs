//! Private per-seat Baccarat progress, independent of money and financial events.
use super::{
    private_store::{invalid, Identity, Store},
    Economy, EconomyError,
};
use crate::{
    baccarat::rules::continuation::PreparedContinuation,
    economy::{
        hash::Digest,
        journal::ledger::BookStatus,
        quote::types::GameId,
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
pub(super) struct Seats {
    records: BTreeMap<u8, Record>,
    selected: u8,
    selection_anchor: Option<BookId>,
}
pub(super) type BaccaratFreeStore = Store<Seats>;

impl Economy {
    pub(super) fn open_baccarat_free(&mut self, path: &Path) -> Result<(), EconomyError> {
        let identity = self.baccarat_free_identity(path)?;
        let store = Store::<Seats>::open(path, identity, ".baccarat-private")?;
        for (account, seats) in &store.records {
            self.check_baccarat_seats(*account, seats)?;
        }
        store.discard_unpublished()?;
        self.baccarat_free = store;
        Ok(())
    }

    fn check_baccarat_seats(&self, account: AccountId, seats: &Seats) -> Result<(), EconomyError> {
        self.ensure_native_unit()?;
        if !seats.records.contains_key(&seats.selected) {
            return Err(invalid());
        }
        if let Some(book) = seats.selection_anchor {
            self.baccarat_plan(account, book)?;
        }
        for (seat, record) in &seats.records {
            if *seat != record.transition.before().seat() {
                return Err(invalid());
            }
            self.check_baccarat_record(account, record)?;
        }
        Ok(())
    }

    fn latest_baccarat_book(&self, account: AccountId) -> Option<BookId> {
        self.state().books.iter().rev().find_map(|(book, record)| {
            (record.account == account && record.baccarat_continuation.is_some()).then_some(*book)
        })
    }

    fn baccarat_free_identity(&self, path: &Path) -> Result<Identity, EconomyError> {
        let genesis = self
            .history
            .first()
            .ok_or(EconomyError::IncompleteGenesis)?;
        let source = [
            include_bytes!("../../../Cargo.lock").as_slice(),
            include_bytes!("../../baccarat/rules.rs").as_slice(),
            include_bytes!("../../baccarat/rules/continuation.rs").as_slice(),
            include_bytes!("../../baccarat/economy.rs").as_slice(),
        ];
        Ok(Identity {
            version: 1,
            genesis: Digest::of_json(genesis)?,
            owner: path.into(),
            unit: AtomicPerChip::new(self.state().atomic_per_chip).map_err(|_| invalid())?,
            source: Digest::of_json(&source.map(Digest::of_bytes))?,
        })
    }

    fn baccarat_anchor(
        &self,
        account: AccountId,
        seat: u8,
    ) -> Result<Option<BookId>, EconomyError> {
        let mut latest = None;
        for (book, record) in &self.state().books {
            if record.account == account && record.table == GameId::Baccarat {
                match record.status {
                    BookStatus::Accepted | BookStatus::Settled { .. } => {
                        return Err(EconomyError::BookClosed {
                            book: *book,
                            stage: "unfinished",
                        })
                    }
                    BookStatus::Finalized { .. } => {
                        if record
                            .baccarat_continuation
                            .as_ref()
                            .is_some_and(|plan| plan.transition().before().seat() == seat)
                        {
                            latest = Some(*book);
                        }
                    }
                    BookStatus::Voided { .. } => {}
                }
            }
        }
        Ok(latest)
    }

    fn check_baccarat_record(
        &self,
        account: AccountId,
        record: &Record,
    ) -> Result<(), EconomyError> {
        self.known(account)?;
        record.transition.validate().map_err(|_| invalid())?;
        if let Some(book) = record.anchor {
            record
                .transition
                .follows(self.baccarat_plan(account, book)?.transition())
                .map_err(|_| invalid())?;
        }
        Ok(())
    }

    fn baccarat_expected_before(
        &self,
        account: AccountId,
        record: &Record,
    ) -> Result<(), EconomyError> {
        let seat = record.transition.before().seat();
        let previous = self
            .baccarat_free
            .records
            .get(&account)
            .and_then(|seats| seats.records.get(&seat));
        if let Some(previous) = previous.filter(|previous| previous.anchor == record.anchor) {
            if record.transition.before() != previous.transition.after() {
                return Err(invalid());
            }
        } else if let Some(book) = record.anchor {
            if record.transition.before() != self.baccarat_plan(account, book)?.transition().after()
            {
                return Err(invalid());
            }
        } else if record.transition.before().revision() != 0 {
            return Err(invalid());
        }
        Ok(())
    }

    pub(crate) fn acknowledge_baccarat_free(
        &mut self,
        account: AccountId,
        transition: PreparedContinuation,
    ) -> Result<(), EconomyError> {
        self.ensure_native_unit()?;
        let seat = transition.before().seat();
        let record = Record {
            anchor: self.baccarat_anchor(account, seat)?,
            transition,
        };
        self.check_baccarat_record(account, &record)?;
        self.baccarat_expected_before(account, &record)?;
        let mut seats = self
            .baccarat_free
            .records
            .get(&account)
            .cloned()
            .unwrap_or_default();
        seats.records.insert(seat, record);
        seats.selected = seat;
        seats.selection_anchor = self.latest_baccarat_book(account);
        if let Err(error) = self.baccarat_free.acknowledge(account, seats) {
            self.write_uncertain = true;
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn check_baccarat_free_before(
        &self,
        account: AccountId,
        transition: &PreparedContinuation,
    ) -> Result<(), EconomyError> {
        let seat = transition.before().seat();
        let record = Record {
            anchor: self.baccarat_anchor(account, seat)?,
            transition: transition.clone(),
        };
        self.baccarat_expected_before(account, &record)
    }

    pub(crate) fn latest_baccarat_free(
        &self,
        account: AccountId,
    ) -> Result<(Vec<PreparedContinuation>, Option<u8>), EconomyError> {
        self.ensure_ready()?;
        self.known(account)?;
        let mut results = Vec::new();
        let mut selected = None;
        if let Some(seats) = self.baccarat_free.records.get(&account) {
            if seats.selection_anchor == self.latest_baccarat_book(account) {
                selected = Some(seats.selected);
            }
            results = self.current_baccarat_seats(account, seats)?;
        }
        Ok((results, selected))
    }
    fn current_baccarat_seats(
        &self,
        account: AccountId,
        seats: &Seats,
    ) -> Result<Vec<PreparedContinuation>, EconomyError> {
        let mut results = Vec::new();
        for (seat, record) in &seats.records {
            if record.anchor == self.baccarat_anchor(account, *seat)? {
                self.check_baccarat_record(account, record)?;
                results.push(record.transition.clone());
            }
        }
        Ok(results)
    }
}
