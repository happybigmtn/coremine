//! Owner-private atomic shoe acknowledgements, independent of the economic event stream.
use crate::economy::{
    hash::Digest,
    journal::{ledger::DomainError, store::StoreError},
    owner::EconomyError,
    units::{AccountId, AtomicPerChip, BookId},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::economy::owner) struct Identity {
    pub version: u16,
    pub genesis: Digest,
    pub owner: PathBuf,
    pub unit: AtomicPerChip,
    pub source: Digest,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot<R> {
    identity: Identity,
    records: BTreeMap<AccountId, R>,
    digest: Digest,
}

pub(in crate::economy::owner) struct Store<R> {
    destination: Option<(PathBuf, Identity)>,
    pub(in crate::economy::owner) records: BTreeMap<AccountId, R>,
}

pub(in crate::economy::owner) fn invalid() -> EconomyError {
    DomainError::NativeDraw {
        book: BookId(0),
        detail: "invalid private shoe progress; preserve companion and reopen",
    }
    .into()
}

fn io_error(path: &Path, source: std::io::Error) -> EconomyError {
    StoreError::Io {
        path: path.to_owned(),
        source,
    }
    .into()
}

fn companion(owner: &Path, suffix: &str) -> PathBuf {
    let mut name = owner.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn pending(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".pending");
    PathBuf::from(name)
}

fn regular(path: &Path) -> Result<bool, EconomyError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            if !owner_only(&metadata) {
                return Err(invalid());
            }
            Ok(true)
        }
        Ok(_) => Err(invalid()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(path, error)),
    }
}

fn read<R: serde::de::DeserializeOwned + Serialize>(
    path: &Path,
    expected: &Identity,
) -> Result<BTreeMap<AccountId, R>, EconomyError> {
    if !regular(path)? {
        return Ok(BTreeMap::new());
    }
    let bytes = std::fs::read(path).map_err(|error| io_error(path, error))?;
    let snapshot: Snapshot<R> = serde_json::from_slice(&bytes)?;
    if snapshot.identity != *expected {
        return Err(invalid());
    }
    if snapshot.digest != Digest::of_json(&(&snapshot.identity, &snapshot.records))? {
        return Err(invalid());
    }
    Ok(snapshot.records)
}

impl<R> Default for Store<R> {
    fn default() -> Self {
        Self {
            destination: None,
            records: BTreeMap::new(),
        }
    }
}

impl<R: Clone + Serialize + serde::de::DeserializeOwned> Store<R> {
    pub(in crate::economy::owner) fn open(
        owner: &Path,
        identity: Identity,
        suffix: &str,
    ) -> Result<Self, EconomyError> {
        let owner = std::fs::canonicalize(owner).map_err(|error| io_error(owner, error))?;
        let path = companion(&owner, suffix);
        let identity = Identity { owner, ..identity };
        let records = read(&path, &identity)?;
        Ok(Self {
            destination: Some((path, identity)),
            records,
        })
    }

    /// Called only after the canonical snapshot and every record passed owner validation.
    pub(in crate::economy::owner) fn discard_unpublished(&self) -> Result<(), EconomyError> {
        let Some((path, _)) = &self.destination else {
            return Ok(());
        };
        let unpublished = pending(path);
        if regular(&unpublished)? {
            std::fs::remove_file(&unpublished).map_err(|error| io_error(&unpublished, error))?;
        }
        Ok(())
    }

    fn persist(&self, records: &BTreeMap<AccountId, R>) -> Result<(), EconomyError> {
        let Some((path, identity)) = &self.destination else {
            return Ok(());
        };
        let snapshot = Snapshot {
            identity: identity.clone(),
            records: records.clone(),
            digest: Digest::of_json(&(identity, records))?,
        };
        let bytes = serde_json::to_vec(&snapshot)?;
        publish(path, &bytes)
    }

    pub(in crate::economy::owner) fn acknowledge(
        &mut self,
        account: AccountId,
        record: R,
    ) -> Result<(), EconomyError> {
        let mut records = self.records.clone();
        records.insert(account, record);
        self.persist(&records)?;
        self.records = records;
        Ok(())
    }
}

/// Whether the file is readable and writable by its owner alone (mode 0600).
#[cfg(unix)]
fn owner_only(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o777 == 0o600
}

/// Without unix permissions no file can be shown to be owner-only, so none is.
#[cfg(not(unix))]
fn owner_only(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Options that create a file readable and writable by its owner alone (mode 0600).
#[cfg(unix)]
fn owner_only_options() -> Result<OpenOptions, EconomyError> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options.mode(0o600);
    Ok(options)
}

/// Without unix permissions an owner-only file cannot be made, so nothing is written.
#[cfg(not(unix))]
fn owner_only_options() -> Result<OpenOptions, EconomyError> {
    Err(invalid())
}

fn publish(path: &Path, bytes: &[u8]) -> Result<(), EconomyError> {
    let unpublished = pending(path);
    let mut file = owner_only_options()?
        .write(true)
        .create_new(true)
        .open(&unpublished)
        .map_err(|error| io_error(&unpublished, error))?;
    file.write_all(bytes)
        .map_err(|error| io_error(&unpublished, error))?;
    file.sync_all()
        .map_err(|error| io_error(&unpublished, error))?;
    std::fs::rename(&unpublished, path).map_err(|error| io_error(path, error))?;
    let parent = path.parent().ok_or_else(invalid)?;
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| io_error(parent, error))
}

#[cfg(test)]
mod tests;
