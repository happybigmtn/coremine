//! The shared JSON-lines event log: the durable applied-event index and the fixture format
//! the Python oracle reads (see `src/economy/README.md`).
use crate::economy::{
    journal::{events::Envelope, ledger::Genesis, ApplyOutcome, Journal},
    units::{AtomicPerChip, Seq},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const LOG_FORMAT: &str = "edge-economy-log";
pub const LOG_VERSION: u32 = 2;
/// Atomic units per CHIP for the legacy cent-only codec helpers.
pub const ATOMIC_PER_CHIP: u32 = 100;

/// First line of every log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogHeader {
    pub format: String,
    pub version: u32,
    pub atomic_per_chip: u64,
}

impl Default for LogHeader {
    fn default() -> Self {
        Self::at(AtomicPerChip::CENTS)
    }
}

impl LogHeader {
    fn at(unit: AtomicPerChip) -> Self {
        Self {
            format: LOG_FORMAT.into(),
            version: LOG_VERSION,
            atomic_per_chip: unit.get(),
        }
    }
}

/// A log could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("event log I/O failed for {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("event log line {line} is malformed: {source}")]
    Line {
        line: usize,
        source: serde_json::Error,
    },
    #[error(
        "event log header {found:?} is not {expected:?}; convert the log or use a matching build"
    )]
    Header {
        found: LogHeader,
        expected: LogHeader,
    },
    #[error(
        "event log version {found} is not supported: this build reads version {expected}; \
         regenerate the log (older versions are replaced, not migrated)"
    )]
    Version { found: u32, expected: u32 },
    #[error("event log is empty: the header line is missing")]
    MissingHeader,
    #[error("event could not be encoded: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error(
        "event log diverged at seq {seq:?}: replay gave {outcome:?} instead of applying it; \
         the log was written under other rules or edited"
    )]
    ReplayDiverged { seq: Seq, outcome: ApplyOutcome },
}

/// What [`DurableJournal::open`] validated and repaired.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// The file was missing or empty, and the header line was written.
    pub header_written: bool,
    /// Bytes of a torn trailing line (no closing newline) cut back to the last newline.
    pub truncated_bytes: u64,
    /// Envelopes replayed from the log.
    pub replayed: usize,
}

/// Encodes a legacy cent log: header line, then one envelope per line.
///
/// # Errors
///
/// Fails if an envelope cannot be encoded.
pub fn to_jsonl<'a>(
    envelopes: impl IntoIterator<Item = &'a Envelope>,
) -> Result<String, StoreError> {
    let mut out = serde_json::to_string(&LogHeader::default())?;
    out.push('\n');
    for envelope in envelopes {
        out.push_str(&serde_json::to_string(envelope)?);
        out.push('\n');
    }
    Ok(out)
}

/// Decodes a legacy cent log, checking its header.
///
/// # Errors
///
/// A missing or mismatched header ([`StoreError::Version`] for another version)
/// or a malformed line.
pub fn from_jsonl(text: &str) -> Result<Vec<Envelope>, StoreError> {
    from_jsonl_at(text, &LogHeader::default())
}

fn from_jsonl_at(text: &str, expected: &LogHeader) -> Result<Vec<Envelope>, StoreError> {
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty());
    let (_, header) = lines.next().ok_or(StoreError::MissingHeader)?;
    check_header(header, expected)?;
    lines
        .map(|(index, line)| {
            serde_json::from_str(line).map_err(|source| StoreError::Line {
                line: index + 1,
                source,
            })
        })
        .collect()
}

fn check_header(line: &str, expected: &LogHeader) -> Result<(), StoreError> {
    let found: LogHeader =
        serde_json::from_str(line).map_err(|source| StoreError::Line { line: 1, source })?;
    if found.format == expected.format && found.version != expected.version {
        return Err(StoreError::Version {
            found: found.version,
            expected: expected.version,
        });
    }
    if found != *expected {
        return Err(StoreError::Header {
            found,
            expected: expected.clone(),
        });
    }
    Ok(())
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> StoreError + '_ {
    move |source| StoreError::Io {
        path: path.to_owned(),
        source,
    }
}

fn open_file(path: &Path) -> Result<File, StoreError> {
    match OpenOptions::new().read(true).append(true).open(path) {
        Ok(file) => Ok(file),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(path)
            .map_err(io_error(path)),
        Err(error) => Err(io_error(path)(error)),
    }
}

fn decode_prefix(
    path: &Path,
    bytes: &[u8],
    kept: usize,
    expected: &LogHeader,
) -> Result<Vec<Envelope>, StoreError> {
    let prefix = if kept > 0 { &bytes[..kept] } else { bytes };
    let text = std::str::from_utf8(prefix).map_err(|error| {
        io_error(path)(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    })?;
    if kept > 0 {
        return from_jsonl_at(text, expected);
    }
    if !bytes.is_empty() {
        // Preserve the legacy recovery of an unrecognizable torn cent header. A
        // recognizable foreign identity must never be discarded, even without LF.
        match serde_json::from_str::<LogHeader>(text) {
            Ok(_) => check_header(text, expected)?,
            Err(source) if source.is_eof() && expected == &LogHeader::default() => {}
            Err(source) => return Err(StoreError::Line { line: 1, source }),
        }
    }
    Ok(Vec::new())
}

fn commit_repair(
    file: &mut File,
    path: &Path,
    kept: usize,
    expected: &LogHeader,
    report: &mut OpenReport,
) -> Result<(), StoreError> {
    if report.truncated_bytes > 0 {
        file.set_len(u64::try_from(kept).unwrap_or(u64::MAX))
            .map_err(io_error(path))?;
    }
    if kept == 0 {
        let mut header = serde_json::to_string(expected)?;
        header.push('\n');
        file.write_all(header.as_bytes()).map_err(io_error(path))?;
        report.header_written = true;
    }
    file.sync_data().map_err(io_error(path))
}

/// Reads a log file.
///
/// # Errors
///
/// I/O failures, a malformed line, or a header of another format or version.
pub fn read_log(path: &Path) -> Result<Vec<Envelope>, StoreError> {
    let text = std::fs::read_to_string(path).map_err(io_error(path))?;
    from_jsonl(&text)
}

/// The policy hash a log's first envelope activates at genesis, read from its first two
/// lines only. `None` for a missing, empty or unreadable log: the full open reports those.
#[must_use]
pub fn logged_genesis_policy(path: &Path) -> Option<crate::economy::hash::Digest> {
    use crate::economy::journal::events::{EconomicEvent, PolicyActivated};
    use std::io::BufRead;
    let mut lines = std::io::BufReader::new(File::open(path).ok()?).lines();
    lines.next()?.ok()?;
    let envelope: Envelope = serde_json::from_str(&lines.next()?.ok()?).ok()?;
    match envelope.event {
        EconomicEvent::PolicyActivated(PolicyActivated {
            policy_hash,
            genesis: Some(_),
            ..
        }) => Some(policy_hash),
        _ => None,
    }
}

/// Writes a log file, replacing any existing one.
///
/// # Errors
///
/// I/O or encoding failures.
pub fn write_log<'a>(
    path: &Path,
    envelopes: impl IntoIterator<Item = &'a Envelope>,
) -> Result<(), StoreError> {
    std::fs::write(path, to_jsonl(envelopes)?).map_err(io_error(path))
}

/// Replays a log in order, refusing any envelope that does not apply at once.
fn replay_strict(
    genesis: Genesis,
    envelopes: &[Envelope],
    report: &mut OpenReport,
) -> Result<Journal, StoreError> {
    let mut journal = Journal::new(genesis);
    for envelope in envelopes {
        let seq = envelope.seq;
        match journal.apply(envelope.clone()) {
            ApplyOutcome::Applied { drained } if drained.is_empty() => report.replayed += 1,
            outcome @ (ApplyOutcome::Applied { .. }
            | ApplyOutcome::Duplicate
            | ApplyOutcome::Buffered
            | ApplyOutcome::Quarantined(_)) => {
                return Err(StoreError::ReplayDiverged { seq, outcome });
            }
        }
    }
    Ok(journal)
}

/// A journal whose applied envelopes are appended and synced to a log file, so the
/// applied-event index survives a restart. Buffered and quarantined envelopes stay in memory
/// and in checkpoints only.
#[derive(Debug)]
pub struct DurableJournal {
    journal: Journal,
    path: PathBuf,
    file: File,
}

/// A validated snapshot whose file repair awaits the owner's additional checks.
pub(crate) struct PreparedOpen {
    durable: DurableJournal,
    report: OpenReport,
    envelopes: Vec<Envelope>,
    kept: usize,
    expected: LogHeader,
}

impl PreparedOpen {
    pub(crate) fn journal(&self) -> &Journal {
        self.durable.journal()
    }

    pub(crate) fn commit(
        mut self,
    ) -> Result<(DurableJournal, OpenReport, Vec<Envelope>), StoreError> {
        commit_repair(
            &mut self.durable.file,
            &self.durable.path,
            self.kept,
            &self.expected,
            &mut self.report,
        )?;
        Ok((self.durable, self.report, self.envelopes))
    }
}

impl DurableJournal {
    /// Opens (or creates) a log and replays it strictly (D73).
    ///
    /// A torn trailing line, left by a crash during an append, is cut back to the last
    /// newline; a missing or empty file gets the header line. Both repairs are synced and
    /// reported. The header must match the trusted Genesis unit and every complete
    /// envelope must apply in order before any repair. Callers must exclusively own
    /// the log while opening and using it. A unit-only header is not full owner identity.
    ///
    /// # Errors
    ///
    /// I/O failures, a malformed line, a header of another format or version, or
    /// [`StoreError::ReplayDiverged`] naming the first envelope that does not apply.
    pub fn open(path: &Path, genesis: Genesis) -> Result<(Self, OpenReport), StoreError> {
        let (durable, report, _) = Self::prepare(path, genesis)?.commit()?;
        Ok((durable, report))
    }

    /// Validates and replays the same file snapshot without committing a repair.
    pub(crate) fn prepare(path: &Path, genesis: Genesis) -> Result<PreparedOpen, StoreError> {
        let expected = LogHeader::at(genesis.atomic_per_chip);
        let mut file = open_file(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(io_error(path))?;
        let mut report = OpenReport::default();
        let kept = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |i| i + 1);
        if kept < bytes.len() {
            report.truncated_bytes = u64::try_from(bytes.len() - kept).unwrap_or(u64::MAX);
        }
        let envelopes = decode_prefix(path, &bytes, kept, &expected)?;
        let journal = replay_strict(genesis, &envelopes, &mut report)?;
        let durable = Self {
            journal,
            path: path.to_owned(),
            file,
        };
        Ok(PreparedOpen {
            durable,
            report,
            envelopes,
            kept,
            expected,
        })
    }

    #[must_use]
    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    /// Applies an envelope and durably appends every envelope it caused to be applied.
    ///
    /// # Errors
    ///
    /// I/O or encoding failures while appending; the journal has applied the envelope.
    pub fn apply(&mut self, envelope: Envelope) -> Result<ApplyOutcome, StoreError> {
        let copy = envelope.clone();
        let outcome = self.journal.apply(envelope);
        if let ApplyOutcome::Applied { drained } = &outcome {
            let mut text = String::new();
            for applied in std::iter::once(&copy).chain(drained) {
                text.push_str(&serde_json::to_string(applied)?);
                text.push('\n');
            }
            self.file
                .write_all(text.as_bytes())
                .map_err(io_error(&self.path))?;
            self.file.sync_data().map_err(io_error(&self.path))?;
        }
        Ok(outcome)
    }
}
