//! The JSONL transcript (spec "Transcripts"): a header, then one record per command with its
//! identity, time, command, result and the events it emitted. It replays to the same
//! snapshot and journal on the local ledger, and [`canonical_journal`] is the comparison
//! every parity test uses (ADR 0007): identity labels, tokens, session IDs and wall-clock
//! times dropped and intents renumbered by order; sequence, commands, events, amounts,
//! targets and pockets kept.
//!
//! No token is ever written to a transcript; the development seed appears only as its
//! digest, because it fixes every future draw.
use crate::{
    protocol::{PublicEvent, Refusal},
    server::{Command, TableServer},
};
use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, fmt};

/// The transcript format's name and version, on its header line.
pub const FORMAT: &str = "edge-ts-transcript";
pub const VERSION: u32 = 1;

/// The transcript's first line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub format: String,
    pub version: u32,
    pub backend: String,
    /// The development ledger's genesis instant, Unix seconds.
    pub genesis: i64,
    /// The digest of the development seed, never the seed.
    pub seed_digest: String,
    /// The development house donation made at genesis, in atomic units, when the run made
    /// one (`serve --house-donation`); a replay makes the same donation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house_donation: Option<i64>,
    /// Whether the run served the journey-only fault hook (`serve --fault-file`), so a
    /// reader of the transcript knows a held round may be a provoked one. Such a transcript
    /// is not replayable (the fault file is out of band): [`replay_transcript`] refuses it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fault_hook: bool,
}

impl Header {
    #[must_use]
    pub fn local(genesis: i64, seed_digest: String) -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            backend: "local".into(),
            genesis,
            seed_digest,
            house_donation: None,
            fault_hook: false,
        }
    }
}

/// One executed command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The command's position in the transcript, from 1.
    pub n: u64,
    /// When the server executed it, Unix seconds on its clock.
    pub time: i64,
    pub identity: String,
    /// `human` or `agent`.
    pub label: String,
    /// The session the command acted on, named after its writer (equal to `identity`
    /// unless a watcher sent it).
    #[serde(default)]
    pub session: String,
    /// The transport session the command came from.
    pub caller: String,
    pub command: Command,
    #[serde(with = "outcome")]
    pub outcome: Result<Value, Refusal>,
    pub events: Vec<PublicEvent>,
}

/// `{"ok": …}` or `{"refused": …}`, as in a reply.
mod outcome {
    use crate::protocol::Refusal;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde_json::Value;

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Wire {
        Ok(Value),
        Refused(Refusal),
    }

    pub fn serialize<S: Serializer>(
        outcome: &Result<Value, Refusal>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match outcome {
            Ok(value) => Wire::Ok(value.clone()),
            Err(refusal) => Wire::Refused(refusal.clone()),
        }
        .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Result<Value, Refusal>, D::Error> {
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Ok(value) => Ok(value),
            Wire::Refused(refusal) => Err(refusal),
        })
    }
}

/// Why a transcript could not be read or replayed.
#[derive(Debug, PartialEq, Eq)]
pub enum TranscriptError {
    /// Line `line` (from 1) is not what it should be.
    Malformed { line: usize, reason: String },
    /// Replaying record `n` emitted other events, or another result, than it recorded.
    Diverged { n: u64 },
    /// The transcript records a run no replay can reproduce (MB-61): the journey-only fault
    /// hook's out-of-band fault file decides which acceptances settle, and is not recorded.
    NotReplayable { reason: String },
}

impl fmt::Display for TranscriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { line, reason } => write!(f, "transcript line {line}: {reason}"),
            Self::Diverged { n } => write!(f, "replay diverged at record {n}"),
            Self::NotReplayable { reason } => write!(f, "transcript is not replayable: {reason}"),
        }
    }
}

impl std::error::Error for TranscriptError {}

/// One JSONL line.
///
/// # Errors
/// Serialization failed, which plain records cannot cause.
pub fn line(value: &impl Serialize) -> Result<String, serde_json::Error> {
    let mut line = serde_json::to_string(value)?;
    line.push('\n');
    Ok(line)
}

/// The header and records of a JSONL transcript.
///
/// # Errors
/// A missing or foreign header, or a malformed record.
pub fn parse(text: &str) -> Result<(Header, Vec<Record>), TranscriptError> {
    let malformed = |line: usize, reason: String| TranscriptError::Malformed { line, reason };
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty());
    let (_, first) = lines
        .next()
        .ok_or_else(|| malformed(1, "no header".into()))?;
    let header: Header =
        serde_json::from_str(first).map_err(|error| malformed(1, error.to_string()))?;
    if header.format != FORMAT || header.version != VERSION {
        return Err(malformed(
            1,
            format!(
                "{} v{} is not {FORMAT} v{VERSION}",
                header.format, header.version
            ),
        ));
    }
    let records = lines
        .map(|(index, line)| {
            serde_json::from_str(line).map_err(|error| malformed(index + 1, error.to_string()))
        })
        .collect::<Result<_, _>>()?;
    Ok((header, records))
}

/// [`replay`] through the transcript's header: a run that served the journey-only fault hook
/// is refused ([`TranscriptError::NotReplayable`]) before any record executes, because its
/// held and recovered rounds follow a fault file the transcript does not record.
///
/// # Errors
/// [`TranscriptError::NotReplayable`], or [`replay`]'s.
pub fn replay_transcript(
    header: &Header,
    records: &[Record],
    server: &mut TableServer,
    clock: &ScriptedClock,
) -> Result<(), TranscriptError> {
    if header.fault_hook {
        return Err(TranscriptError::NotReplayable {
            reason: "fault hook".into(),
        });
    }
    replay(records, server, clock)
}

/// Replays `records` into `server`, a fresh server on a ledger built from the transcript's
/// header and seed, setting `clock` to each record's time first. Each record must emit the
/// same result and events it recorded; a read of something outside the server (the miner's
/// status file) must reproduce its events only.
///
/// # Errors
/// [`TranscriptError::Diverged`] at the first record that does not reproduce.
pub fn replay(
    records: &[Record],
    server: &mut TableServer,
    clock: &ScriptedClock,
) -> Result<(), TranscriptError> {
    for record in records {
        clock.set(UnixTime(record.time));
        let actor = crate::server::Identity {
            name: record.identity.clone(),
            label: record.label.clone(),
            ..server.identity().clone()
        };
        let gate = match (&record.outcome, record.events.is_empty()) {
            // A command the node refused before the session saw it replays as that refusal.
            (Err(refusal), true) if gated(refusal) => Some(refusal.clone()),
            _ => None,
        };
        server.execute_as(&actor, &record.caller, record.command.clone(), gate);
        let replayed = server.transcript().last();
        let same = replayed.is_some_and(|r| {
            same_events(&r.events, &record.events)
                && (record.command.reads_outside() || r.outcome == record.outcome)
        });
        if !same {
            return Err(TranscriptError::Diverged { n: record.n });
        }
    }
    Ok(())
}

/// Whether two event lists say the same thing: equal but for the presentation clock's
/// stamps (`committed.at`, `reveal_at`), which pace a reveal and change with every run.
fn same_events(a: &[PublicEvent], b: &[PublicEvent]) -> bool {
    let unstamped = |events: &[PublicEvent]| -> Vec<Value> {
        events
            .iter()
            .map(|event| {
                let mut value = serde_json::to_value(event).unwrap_or(Value::Null);
                if let Value::Object(map) = &mut value {
                    map.remove("at");
                    map.remove("reveal_at");
                    map.remove("reveal_from");
                    map.remove("next_at");
                }
                value
            })
            .collect()
    };
    a.len() == b.len() && unstamped(a) == unstamped(b)
}

/// Whether `refusal` is one the node gives before a command reaches its session (an
/// identity's role or budget).
fn gated(refusal: &Refusal) -> bool {
    refusal.budget.is_some() || refusal.rule == crate::node::ROLE_RULE
}

/// Fields that identify who, which transport or when, never what happened.
const DROPPED: [&str; 11] = [
    "identity",
    "label",
    "caller",
    "session",
    "token",
    "time",
    "at",
    "reveal_at",
    "reveal_from",
    "next_at",
    // Which transport started a Run (it decides only whether a hidden tab pauses it).
    "origin",
];

/// Fields holding backend-assigned handles, renumbered by first appearance.
/// Each is paired with the numbering it draws from: a recovery's `recovered_book_id` shares
/// `book_id`'s map, so it keeps naming the same accepted book (MB-68).
const RENUMBERED: [(&str, &str); 4] = [
    ("intent", "intent"),
    ("book_id", "book_id"),
    ("recovered_book_id", "book_id"),
    ("request", "request"),
];

/// The canonical journal of `records`: the commands that edit or commit (reads are a
/// transport's presentation choice and are left out), each with its result and events,
/// stripped of identity, transport and wall-clock fields, with intents, ledger book IDs and
/// `decide` request IDs (each client chooses its own, S4/S8) renumbered in order of first
/// appearance.
#[must_use]
pub fn canonical_journal(records: &[Record]) -> Vec<Value> {
    let mut numbering: BTreeMap<&str, BTreeMap<String, u64>> = BTreeMap::new();
    records
        .iter()
        .filter(|record| !record.command.is_read())
        .map(|record| {
            let mut entry = json!({
                "command": record.command,
                "events": record.events,
            });
            match &record.outcome {
                Ok(value) => entry["ok"] = value.clone(),
                Err(refusal) => entry["refused"] = json!(refusal),
            }
            canonicalise(&mut entry, &mut numbering);
            entry
        })
        .collect()
}

fn canonicalise(value: &mut Value, numbering: &mut BTreeMap<&'static str, BTreeMap<String, u64>>) {
    match value {
        Value::Object(map) => {
            let kept: Map<String, Value> = std::mem::take(map)
                .into_iter()
                .filter(|(key, _)| !DROPPED.contains(&key.as_str()))
                .map(|(key, mut field)| {
                    if let Some(kind) = RENUMBERED.iter().find(|(name, _)| *name == key) {
                        if !field.is_null() {
                            let seen = numbering.entry(kind.1).or_default();
                            let next = seen.len() as u64 + 1;
                            field = json!(*seen.entry(field.to_string()).or_insert(next));
                        }
                    } else {
                        canonicalise(&mut field, numbering);
                    }
                    (key, field)
                })
                .collect();
            *map = kept;
        }
        Value::Array(items) => {
            for item in items {
                canonicalise(item, numbering);
            }
        }
        _ => {}
    }
}
