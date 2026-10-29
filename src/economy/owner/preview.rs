//! Nonbinding, isolated projections of the real ordered admission commands.

use std::collections::BTreeMap;

use super::{Backing, Commitment, Economy, EconomyError};
use crate::economy::{
    clock::ScriptedClock,
    journal::{
        events::{EconomicEvent, Refused},
        Journal,
    },
    quote::{types::QuoteRequest, validate::ValidateBook},
    units::{AccountId, Cents, DrawKey, Tranche},
};

impl Economy {
    /// An isolated memory owner at one instant, with this owner's exact pending costs.
    /// Its commands cannot append to a durable journal or advance the original clock.
    fn preview_owner(&self) -> Result<Self, EconomyError> {
        self.ensure_ready()?;
        let now = self.clock.now();
        let current = self
            .timeline
            .hour_of(now)
            .ok_or(EconomyError::ClockBeforeGenesis { now })?;
        let next = self
            .state()
            .clock
            .last_hour
            .map_or(self.timeline.first_hour(), |closed| {
                Tranche(closed.hour.0 + 1)
            });
        let costs: BTreeMap<_, _> = (next.0..current.0)
            .map(|hour| (Tranche(hour), (self.costs)(Tranche(hour))))
            .collect();
        Ok(Self {
            backing: Backing::Memory(self.journal().clone()),
            clock: Box::new(ScriptedClock::at(now)),
            quotes: self.quotes.clone(),
            launch: self.launch,
            timeline: self.timeline,
            // The frozen clock can close only the sampled interval. An unexpected hour
            // fails the canonical negative-cost guard rather than assuming a free hour.
            costs: Box::new(move |hour| costs.get(&hour).copied().unwrap_or(Cents(-1))),
            history: self.history.clone(),
            session_start: self.history.len(),
            write_uncertain: false,
            runs: self.runs.for_preview(),
            qualification_seed: self.qualification_seed,
            dragon_free: super::dragon_free::DragonFreeStore::default(),
            baccarat_free: super::baccarat_free::BaccaratFreeStore::default(),
            boosted_free: super::boosted_free::BoostedFreeStore::default(),
            #[cfg(test)]
            reject_next_owner_event: false,
            #[cfg(test)]
            native_entropy: std::cell::Cell::new(None),
        })
    }

    /// Prices the owned roll on an isolated ledger after its real pending boundaries.
    /// Only the projection discards Craps transport metadata; live admissions remain gated.
    pub(crate) fn preflight_craps_sequence(
        &self,
        account: AccountId,
        requests: impl IntoIterator<Item = QuoteRequest>,
        rules: &impl ValidateBook,
        draw: &DrawKey,
    ) -> Result<Option<Refused>, EconomyError> {
        let mut projected = self.preview_owner()?;
        projected.catch_up()?;
        projected.backing = Backing::Memory(Journal::craps_projection(projected.state().clone()));
        projected.project_sequence(account, requests, rules, draw)
    }

    fn project_sequence(
        &mut self,
        account: AccountId,
        requests: impl IntoIterator<Item = QuoteRequest>,
        rules: &impl ValidateBook,
        draw: &DrawKey,
    ) -> Result<Option<Refused>, EconomyError> {
        for request in requests {
            match self.submit(account, request, rules, draw.clone())? {
                Commitment::Accepted(_) => {}
                Commitment::Refused(_) => {
                    let refused = self.log().last().and_then(|envelope| {
                        if let EconomicEvent::Refused(refused) = &envelope.event {
                            Some(refused.clone())
                        } else {
                            None
                        }
                    });
                    return refused
                        .map(Some)
                        .ok_or(EconomyError::ProjectionMissingVerdict);
                }
            }
        }
        Ok(None)
    }
}
