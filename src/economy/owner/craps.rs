//! Own each roll intention before its first debit and resume its exact remaining money events.
use crate::economy::owner::{Backing, Economy, EconomyError, LaunchTerms};
use crate::{
    craps::continuation::{self, Finish, Intent, Snapshot},
    economy::{
        clock::{ScriptedClock, Timeline, UnixTime},
        journal::{
            events::EconomicEvent,
            ledger::{DomainError, LedgerState},
            Journal,
        },
        quote::{
            policy::{Policy, PolicyVersion},
            QuoteService,
        },
        units::{AccountId, Cents, DrawKey},
    },
};
impl Economy {
    pub(crate) fn craps_projection(
        state: LedgerState,
        now: UnixTime,
    ) -> Result<Self, EconomyError> {
        let policy = Self::craps_active_policy(&state)?;
        let genesis = state.clock.genesis.ok_or(EconomyError::NoGenesis)?;
        let quotes = QuoteService::embedded(policy)?;
        let launch = LaunchTerms::of(quotes.policy())?;
        Ok(Self {
            backing: Backing::Memory(Journal::craps_projection(state)),
            clock: Box::new(ScriptedClock::at(now)),
            quotes,
            launch,
            timeline: Timeline { genesis },
            costs: crate::economy::owner::treasury::modelled_stream(launch.hourly_cost),
            history: Vec::new(),
            session_start: 0,
            write_uncertain: false,
            runs: Default::default(),
            qualification_seed: None,
            dragon_free: Default::default(),
            baccarat_free: Default::default(),
            boosted_free: Default::default(),
            #[cfg(test)]
            reject_next_owner_event: false,
            #[cfg(test)]
            native_entropy: std::cell::Cell::new(None),
        })
    }
    /// The supported policy the ledger's active hash names: a published successor's exact
    /// parameters, else the known version (with its register) at the genesis denomination.
    fn craps_active_policy(state: &LedgerState) -> Result<Policy, EconomyError> {
        let active = state.active_policy();
        if let Some(published) = state.versions.0.values().find(|v| v.policy_hash == active) {
            return Ok(published.policy.clone());
        }
        let genesis = &state.genesis;
        for version in PolicyVersion::ALL {
            let mut policy = version.policy_at(genesis.profile, genesis.atomic_per_chip);
            policy.kappa = genesis.kappa;
            if policy.hash()? == active {
                return Ok(policy);
            }
        }
        Err(DomainError::Policy("Craps projection policy unavailable").into())
    }
    pub(crate) fn roll_craps(
        &mut self,
        account: AccountId,
        before: Snapshot,
    ) -> Result<(Snapshot, continuation::Disclosure), EconomyError> {
        self.ensure_native_unit()?;
        self.catch_up()?;
        let revision = self.next_craps_revision(account)?;
        let draw = self.craps_draw(&before)?;
        let (before, run_hold) = self.craps_in_ledger_cash(account, before)?;
        let intent = Intent {
            source: continuation::source()?,
            account,
            revision,
            at: self.clock.now(),
            draw,
            before,
            run_hold,
        };
        self.emit(EconomicEvent::CrapsStarted(Box::new(intent)))?;
        self.recover_craps()?;
        self.completed_craps(account)
    }
    /// The App's balance view excludes this wallet's live Run hold; the journal's snapshot is
    /// in ledger cash. Restores the hold to the view and returns it for admission to honour.
    fn craps_in_ledger_cash(
        &self,
        account: AccountId,
        mut before: Snapshot,
    ) -> Result<(Snapshot, Cents), EconomyError> {
        let hold = self.runs.reserved_for(self.state(), account)?;
        let ledger = before
            .table
            .balance()
            .checked_add(hold.0)
            .ok_or(DomainError::Overflow)?;
        before.table.set_balance(ledger);
        Ok((before, hold))
    }
    /// Inside a roll's projection, excludes the Run hold its intention recorded.
    pub(crate) fn hold_for_craps(&mut self, account: AccountId, hold: Cents) {
        if hold > Cents::ZERO {
            self.runs.recorded_holds.insert(account, hold);
        }
    }
    fn next_craps_revision(&self, account: AccountId) -> Result<u64, EconomyError> {
        Ok(self
            .state()
            .craps
            .get(&account)
            .map_or(Some(1), |r| r.revision.checked_add(1))
            .ok_or(DomainError::Overflow)?)
    }
    fn craps_draw(&self, before: &Snapshot) -> Result<DrawKey, EconomyError> {
        if let Some(draw) = &before.draw {
            return Ok(draw.clone());
        }
        let next = self
            .journal()
            .head()
            .map_or(Some(1), |(seq, _)| seq.0.checked_add(1))
            .ok_or(DomainError::Overflow)?;
        Ok(DrawKey::new(format!("craps:draw:{next}"))?)
    }
    fn completed_craps(
        &self,
        account: AccountId,
    ) -> Result<(Snapshot, continuation::Disclosure), EconomyError> {
        let snapshot = self
            .craps_snapshot(account)?
            .ok_or_else(|| continuation::invalid("missing Craps snapshot"))?;
        let record = self
            .state()
            .craps
            .get(&account)
            .ok_or_else(|| continuation::invalid("missing Craps record"))?;
        Ok((snapshot, record.disclosure.clone()))
    }
    pub(crate) fn restore_craps(
        &mut self,
        account: AccountId,
    ) -> Result<Option<Snapshot>, EconomyError> {
        self.ensure_native_unit()?;
        if self
            .state()
            .craps
            .get(&account)
            .is_some_and(|record| record.pending.is_some())
        {
            self.recover_craps()?;
        }
        self.craps_snapshot(account)
    }
    fn craps_snapshot(&self, account: AccountId) -> Result<Option<Snapshot>, EconomyError> {
        if let Some(record) = self.state().craps.get(&account) {
            if record.source != continuation::source()? {
                return Err(continuation::invalid("Craps producer differs").into());
            }
            let mut snapshot = record.after.clone();
            snapshot
                .table
                .set_balance(self.craps_balance(account, &snapshot)?);
            return Ok(Some(snapshot));
        }
        if self
            .state()
            .books
            .values()
            .any(|r| r.account == account && r.table == crate::economy::quote::types::GameId::Craps)
        {
            return Err(
                continuation::invalid("opaque historical Craps chance cannot be guessed").into(),
            );
        }
        Ok(None)
    }
    fn craps_balance(&self, account: AccountId, snapshot: &Snapshot) -> Result<i64, EconomyError> {
        let available = self
            .state()
            .accounts
            .get(&account)
            .ok_or(EconomyError::UnknownAccount(account))?
            .available
            .0;
        let reserved = snapshot
            .table
            .total()
            .checked_sub(snapshot.locked()?)
            .ok_or(DomainError::Overflow)?;
        Ok(available
            .checked_sub(reserved)
            .ok_or(DomainError::Overflow)?)
    }
    pub(super) fn recover_craps(&mut self) -> Result<(), EconomyError> {
        self.ensure_ready()?;
        loop {
            let active = self.state().craps.iter().find_map(|(account, r)| {
                r.pending
                    .as_ref()
                    .map(|p| (*account, r.revision, p.events.get(p.cursor).cloned()))
            });
            let Some((account, revision, event)) = active else {
                return Ok(());
            };
            let event = event.unwrap_or(EconomicEvent::CrapsFinished(Finish { account, revision }));
            self.emit(event)?;
        }
    }
}
