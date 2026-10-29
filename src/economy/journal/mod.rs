//! Typed, append-only, idempotent economic event journal (ECONOMY §11; issue 01).
//!
//! Every envelope carries a global monotonic sequence, a unique event ID, the ID of the event
//! applied immediately before it (its causal predecessor) and the SHA-256 of its payload.
//! [`Journal::apply`] is idempotent:
//!
//! - an envelope whose payload hash does not match its payload is quarantined;
//! - a repeat of an applied event (same ID, sequence and hash) is a no-op duplicate;
//! - the same ID with a different payload, or a new ID on a taken sequence, is quarantined;
//! - an ID already applied at another sequence is never applied again: it is quarantined as
//!   [`QuarantineReason::DuplicateEventId`] on arrival, or when it reaches the head if it was
//!   buffered first (D66);
//! - a sequence beyond the next one is buffered until its predecessors arrive (a gap); of two
//!   buffered envelopes with one ID, the later sequence is quarantined, since it can never
//!   apply once the earlier one has;
//! - a predecessor that is not the journal head is quarantined (a fork);
//! - an event that breaks a ledger rule is quarantined and changes nothing.
//!
//! Quarantined envelopes never advance the sequence, so a log with a hole stays explicitly
//! stuck (`buffered()` is non-empty) instead of silently diverging. The applied-event index
//! is durable through [`store::DurableJournal`], and a [`Checkpoint`] restores the exact
//! journal, so replay from genesis or from any checkpoint gives identical state.
mod blackjack;
mod books;
pub mod boost;
pub mod buffer;
mod carries;
mod craps;
pub mod custody;
pub mod edge;
pub mod events;
pub mod exposure;
pub mod halt;
pub mod ledger;
pub mod model;
mod native_draw;
pub mod policy;
pub mod queue;
pub mod recap;
pub mod split;
pub mod store;
pub mod treasury;
pub mod winddown;

use crate::economy::{
    hash::Digest,
    journal::{
        edge::EdgeView,
        events::{Envelope, EventWriter},
        ledger::{DomainError, Genesis, LedgerState},
    },
    units::{AccountId, EventId, Seq},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Why an envelope was set aside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuarantineReason {
    /// The declared payload hash is not the hash of the payload.
    PayloadHashMismatch { computed: Digest },
    /// An applied event ID arrived again with a different payload.
    ConflictingPayload { applied: Digest },
    /// The event ID is already applied, or buffered, at the earlier sequence `first_seq`.
    DuplicateEventId { first_seq: Seq },
    /// A different event already holds this sequence (applied or buffered).
    SequenceTaken { holder: EventId },
    /// The predecessor is not the event applied immediately before this sequence.
    PredecessorMismatch { expected: Option<EventId> },
    /// The event breaks a ledger rule.
    Rejected { error: String },
}

/// What applying one envelope did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// Applied, followed by `drained` buffered envelopes that became contiguous.
    Applied {
        drained: Vec<Envelope>,
    },
    /// Already applied (or already buffered) with the same payload; nothing changed.
    Duplicate,
    /// Waiting for missing predecessors.
    Buffered,
    Quarantined(QuarantineReason),
}

/// A quarantined envelope and the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quarantined {
    pub envelope: Envelope,
    pub reason: QuarantineReason,
}

/// Index entry for an applied event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedEntry {
    pub seq: Seq,
    pub payload_hash: Digest,
}

/// The journal: projected state, applied-event index, gap buffer and quarantine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    state: LedgerState,
    applied: BTreeMap<EventId, AppliedEntry>,
    by_seq: BTreeMap<Seq, EventId>,
    buffered: BTreeMap<Seq, Envelope>,
    quarantine: Vec<Quarantined>,
}

/// A restorable snapshot with the digest of its contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub digest: Digest,
    pub journal: Journal,
}

/// A checkpoint has invalid integrity or canonical state.
#[derive(Debug, thiserror::Error)]
pub enum CheckpointError {
    #[error("checkpoint digest {declared} does not match its contents {computed}")]
    Corrupt { declared: Digest, computed: Digest },
    #[error("checkpoint could not be encoded: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("checkpoint state is inconsistent: {0}")]
    InvalidState(#[from] DomainError),
}

impl Journal {
    /// An empty journal for a deployment with this genesis policy.
    #[must_use]
    pub fn new(genesis: Genesis) -> Self {
        Self {
            state: LedgerState::new(genesis),
            applied: BTreeMap::new(),
            by_seq: BTreeMap::new(),
            buffered: BTreeMap::new(),
            quarantine: Vec::new(),
        }
    }

    pub(crate) fn craps_projection(state: LedgerState) -> Self {
        let mut journal = Self::new(state.genesis);
        journal.state = state;
        journal.state.craps.clear();
        journal
    }

    /// Creates a computational journal at its genesis policy's atomic scale.
    /// # Errors
    /// The requested scale differs from the immutable genesis policy unit.
    pub fn at_atomic_scale(genesis: Genesis, scale: u64) -> Result<Self, DomainError> {
        let mut journal = Self::new(genesis);
        journal.state = LedgerState::at_atomic_scale(genesis, scale)?;
        Ok(journal)
    }

    /// Replays envelopes in the given order.
    pub fn replay<'a>(genesis: Genesis, envelopes: impl IntoIterator<Item = &'a Envelope>) -> Self {
        let mut journal = Self::new(genesis);
        for envelope in envelopes {
            journal.apply(envelope.clone());
        }
        journal
    }

    #[must_use]
    pub fn state(&self) -> &LedgerState {
        &self.state
    }

    #[must_use]
    pub fn quarantine(&self) -> &[Quarantined] {
        &self.quarantine
    }

    /// Envelopes waiting for a missing predecessor, by sequence.
    pub fn buffered(&self) -> impl Iterator<Item = &Envelope> {
        self.buffered.values()
    }

    #[must_use]
    pub fn applied(&self, id: &EventId) -> Option<AppliedEntry> {
        self.applied.get(id).copied()
    }

    /// Sequence and ID of the last applied event.
    #[must_use]
    pub fn head(&self) -> Option<(Seq, EventId)> {
        self.by_seq
            .last_key_value()
            .map(|(seq, id)| (*seq, id.clone()))
    }

    /// The account's EDGE at the journal head (ECONOMY §10 "Holdings and share"): settled
    /// on a copy, so a read never writes.
    ///
    /// # Errors
    ///
    /// Overflow in the settlement or the share.
    pub fn edge(&self, account: AccountId) -> Result<EdgeView, DomainError> {
        self.state
            .edge_view(account, self.head().map(|(seq, _)| seq))
    }

    /// A writer that continues this journal.
    #[must_use]
    pub fn writer(&self) -> EventWriter {
        EventWriter::after(self.head())
    }

    /// Digest of the projected state and the applied index.
    ///
    /// # Errors
    ///
    /// Fails if the state cannot be encoded as canonical JSON.
    pub fn state_digest(&self) -> Result<Digest, serde_json::Error> {
        Digest::of_json(&(&self.state, &self.applied))
    }

    /// # Errors
    ///
    /// Fails if the journal cannot be encoded as canonical JSON.
    pub fn checkpoint(&self) -> Result<Checkpoint, serde_json::Error> {
        Ok(Checkpoint {
            digest: Digest::of_json(self)?,
            journal: self.clone(),
        })
    }

    /// # Errors
    ///
    /// [`CheckpointError::Corrupt`] when the digest does not match the contents, or
    /// [`CheckpointError::InvalidState`] when canonical denomination metadata disagrees.
    pub fn restore(checkpoint: Checkpoint) -> Result<Self, CheckpointError> {
        let computed = Digest::of_json(&checkpoint.journal)?;
        if computed != checkpoint.digest {
            return Err(CheckpointError::Corrupt {
                declared: checkpoint.digest,
                computed,
            });
        }
        checkpoint.journal.state.check_unit_coherence()?;
        Ok(checkpoint.journal)
    }

    /// Quarantines an envelope once; an identical repeat is not recorded again.
    fn set_aside(&mut self, envelope: Envelope, reason: QuarantineReason) -> ApplyOutcome {
        let entry = Quarantined {
            envelope,
            reason: reason.clone(),
        };
        if !self.quarantine.contains(&entry) {
            self.quarantine.push(entry);
        }
        ApplyOutcome::Quarantined(reason)
    }

    fn next_seq(&self) -> Seq {
        self.head().map_or(Seq::FIRST, |(seq, _)| seq.next())
    }

    /// Classifies an envelope that does not extend the head directly.
    fn classify(&self, envelope: &Envelope) -> Option<Result<ApplyOutcome, QuarantineReason>> {
        if let Some(entry) = self.applied.get(&envelope.event_id) {
            if entry.seq != envelope.seq {
                return Some(Err(QuarantineReason::DuplicateEventId {
                    first_seq: entry.seq,
                }));
            }
            return Some(if entry.payload_hash == envelope.payload_hash {
                Ok(ApplyOutcome::Duplicate)
            } else {
                Err(QuarantineReason::ConflictingPayload {
                    applied: entry.payload_hash,
                })
            });
        }
        if let Some(holder) = self.by_seq.get(&envelope.seq) {
            return Some(Err(QuarantineReason::SequenceTaken {
                holder: holder.clone(),
            }));
        }
        let waiting = self.buffered.get(&envelope.seq)?;
        Some(if waiting == envelope {
            Ok(ApplyOutcome::Duplicate)
        } else {
            Err(QuarantineReason::SequenceTaken {
                holder: waiting.event_id.clone(),
            })
        })
    }

    /// Applies one envelope; see the module documentation for the rules.
    pub fn apply(&mut self, envelope: Envelope) -> ApplyOutcome {
        match Digest::of_json(&envelope.event) {
            Ok(computed) if computed == envelope.payload_hash => {}
            Ok(computed) => {
                return self.set_aside(envelope, QuarantineReason::PayloadHashMismatch { computed })
            }
            Err(error) => {
                let reason = QuarantineReason::Rejected {
                    error: error.to_string(),
                };
                return self.set_aside(envelope, reason);
            }
        }
        match self.classify(&envelope) {
            Some(Ok(outcome)) => return outcome,
            Some(Err(reason)) => return self.set_aside(envelope, reason),
            None => {}
        }
        if envelope.seq > self.next_seq() {
            return self.buffer(envelope);
        }
        match self.extend(envelope) {
            ApplyOutcome::Applied { .. } => ApplyOutcome::Applied {
                drained: self.drain(),
            },
            other => other,
        }
    }

    /// Buffers an envelope beyond the head. Of two buffered envelopes sharing an ID, the
    /// later sequence is quarantined: it could never apply after the earlier one (D66).
    fn buffer(&mut self, envelope: Envelope) -> ApplyOutcome {
        let twin = self
            .buffered
            .values()
            .find(|waiting| waiting.event_id == envelope.event_id)
            .map(|waiting| waiting.seq);
        let Some(twin) = twin else {
            self.buffered.insert(envelope.seq, envelope);
            return ApplyOutcome::Buffered;
        };
        if twin < envelope.seq {
            let reason = QuarantineReason::DuplicateEventId { first_seq: twin };
            return self.set_aside(envelope, reason);
        }
        if let Some(later) = self.buffered.remove(&twin) {
            let first_seq = envelope.seq;
            self.set_aside(later, QuarantineReason::DuplicateEventId { first_seq });
        }
        self.buffered.insert(envelope.seq, envelope);
        ApplyOutcome::Buffered
    }

    /// Applies an envelope at the next sequence.
    fn extend(&mut self, envelope: Envelope) -> ApplyOutcome {
        if let Some(first) = self.applied.get(&envelope.event_id) {
            let reason = QuarantineReason::DuplicateEventId {
                first_seq: first.seq,
            };
            return self.set_aside(envelope, reason);
        }
        let expected = self.head().map(|(_, id)| id);
        if envelope.predecessor != expected {
            return self.set_aside(envelope, QuarantineReason::PredecessorMismatch { expected });
        }
        if let Err(error) = self.state.apply(&envelope.event) {
            let reason = QuarantineReason::Rejected {
                error: DomainError::to_string(&error),
            };
            return self.set_aside(envelope, reason);
        }
        self.applied.insert(
            envelope.event_id.clone(),
            AppliedEntry {
                seq: envelope.seq,
                payload_hash: envelope.payload_hash,
            },
        );
        self.by_seq.insert(envelope.seq, envelope.event_id);
        ApplyOutcome::Applied { drained: vec![] }
    }

    /// Applies buffered envelopes that became contiguous; returns those applied.
    fn drain(&mut self) -> Vec<Envelope> {
        let mut drained = Vec::new();
        while let Some(envelope) = self.buffered.remove(&self.next_seq()) {
            let copy = envelope.clone();
            if let ApplyOutcome::Applied { .. } = self.extend(envelope) {
                drained.push(copy);
            } else {
                break;
            }
        }
        drained
    }
}
