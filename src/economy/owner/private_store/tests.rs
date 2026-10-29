//! The owner-only guard: mode 0600 regular files on unix, no file at all elsewhere.
use super::{invalid, pending, publish, read, regular, Identity, Store};
use crate::economy::{
    hash::Digest,
    owner::EconomyError,
    units::{AccountId, AtomicPerChip},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const SUFFIX: &str = ".test-private";

/// A fresh directory under `TMPDIR` (the WASI runner preopens it) or the system temp dir.
fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let folder = base.join(format!("edge-private-store-{name}-{nanos}"));
    std::fs::create_dir(&folder).unwrap();
    folder
}

fn identity(owner: &Path) -> Identity {
    Identity {
        version: 1,
        genesis: Digest::of_bytes(b"genesis"),
        owner: owner.to_owned(),
        unit: AtomicPerChip::CENTS,
        source: Digest::of_bytes(b"source"),
    }
}

fn is_invalid<T>(result: &Result<T, EconomyError>) -> bool {
    matches!(result, Err(error) if error.to_string() == invalid().to_string())
}

/// The consumers' `Store::open` beside an owner log, and the companion path it binds.
fn opened(folder: &Path) -> (PathBuf, Store<u32>) {
    let owner = folder.join("owner.jsonl");
    std::fs::write(&owner, b"").unwrap();
    let store = Store::open(&owner, identity(&owner), SUFFIX).unwrap();
    let path = store.destination.as_ref().unwrap().0.clone();
    (path, store)
}

#[test]
fn an_absent_companion_reads_as_no_records() {
    let folder = scratch("absent");
    let path = folder.join(format!("owner.jsonl{SUFFIX}"));
    assert!(!regular(&path).unwrap());
    assert!(read::<u32>(&path, &identity(&folder)).unwrap().is_empty());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_in_memory_store_acknowledges_without_files() {
    let mut store = Store::<u32>::default();
    store.discard_unpublished().unwrap();
    store.acknowledge(AccountId(7), 11).unwrap();
    assert_eq!(store.records, BTreeMap::from([(AccountId(7), 11)]));
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn mode(path: &Path) -> u32 {
        std::fs::symlink_metadata(path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777
    }

    fn chmod(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn mode_0600_regular_files_are_owner_only_and_every_other_mode_is_refused() {
        let folder = scratch("modes");
        let path = folder.join("companion");
        std::fs::write(&path, b"{}").unwrap();
        chmod(&path, 0o600);
        assert!(regular(&path).unwrap());
        for refused in [
            0o644, 0o640, 0o604, 0o660, 0o666, 0o700, 0o400, 0o200, 0o000,
        ] {
            chmod(&path, refused);
            assert!(is_invalid(&regular(&path)), "mode {refused:o} accepted");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn directories_and_symlinks_are_refused_even_when_they_point_at_owner_only_files() {
        let folder = scratch("kinds");
        let target = folder.join("target");
        std::fs::write(&target, b"{}").unwrap();
        chmod(&target, 0o600);
        let link = folder.join("link");
        symlink(&target, &link).unwrap();
        assert!(is_invalid(&regular(&link)));
        let directory = folder.join("directory");
        std::fs::create_dir(&directory).unwrap();
        chmod(&directory, 0o600);
        assert!(is_invalid(&regular(&directory)));
        chmod(&directory, 0o700);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn acknowledgements_publish_atomically_as_mode_0600_and_reopen() {
        let folder = scratch("publish");
        let (path, mut store) = opened(&folder);
        assert!(store.records.is_empty());
        assert!(!path.exists());
        store.acknowledge(AccountId(7), 11).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
        assert!(!pending(&path).exists());
        store.acknowledge(AccountId(8), 12).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert!(!pending(&path).exists());
        let (_, reopened) = opened(&folder);
        assert_eq!(
            reopened.records,
            BTreeMap::from([(AccountId(7), 11), (AccountId(8), 12)])
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_published_companion_whose_mode_widens_is_refused_on_reopen() {
        let folder = scratch("widened");
        let (path, mut store) = opened(&folder);
        store.acknowledge(AccountId(7), 11).unwrap();
        chmod(&path, 0o644);
        let owner = folder.join("owner.jsonl");
        assert!(is_invalid(&Store::<u32>::open(
            &owner,
            identity(&owner),
            SUFFIX
        )));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn publishing_never_reuses_an_existing_pending_file() {
        let folder = scratch("pending");
        let (path, mut store) = opened(&folder);
        store.acknowledge(AccountId(7), 11).unwrap();
        let published = std::fs::read(&path).unwrap();
        std::fs::write(pending(&path), b"stale").unwrap();
        chmod(&pending(&path), 0o600);
        assert!(matches!(
            publish(&path, b"replacement"),
            Err(EconomyError::Store(_))
        ));
        assert!(store.acknowledge(AccountId(8), 12).is_err());
        assert_eq!(store.records, BTreeMap::from([(AccountId(7), 11)]));
        assert_eq!(std::fs::read(&path).unwrap(), published);
        assert_eq!(std::fs::read(pending(&path)).unwrap(), b"stale");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_an_owner_only_pending_file_is_discarded() {
        let folder = scratch("discard");
        let (path, store) = opened(&folder);
        std::fs::write(pending(&path), b"stale").unwrap();
        chmod(&pending(&path), 0o644);
        assert!(is_invalid(&store.discard_unpublished()));
        assert!(pending(&path).exists());
        chmod(&pending(&path), 0o600);
        store.discard_unpublished().unwrap();
        assert!(!pending(&path).exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

#[cfg(not(unix))]
mod other {
    use super::super::{owner_only_options, Snapshot};
    use super::*;

    /// The bytes `persist` would publish for these records.
    fn snapshot(identity: &Identity, records: &BTreeMap<AccountId, u32>) -> Vec<u8> {
        serde_json::to_vec(&Snapshot {
            identity: identity.clone(),
            records: records.clone(),
            digest: Digest::of_json(&(identity, records)).unwrap(),
        })
        .unwrap()
    }

    #[test]
    fn no_existing_file_is_owner_only() {
        let folder = scratch("modes");
        let path = folder.join("companion");
        std::fs::write(&path, b"{}").unwrap();
        assert!(is_invalid(&regular(&path)));
        let directory = folder.join("directory");
        std::fs::create_dir(&directory).unwrap();
        assert!(is_invalid(&regular(&directory)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_valid_companion_is_never_read() {
        let folder = scratch("read");
        let (path, store) = opened(&folder);
        let identity = store.destination.unwrap().1;
        let records = BTreeMap::from([(AccountId(7), 11)]);
        std::fs::write(&path, snapshot(&identity, &records)).unwrap();
        assert!(is_invalid(&read::<u32>(&path, &identity)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn opening_beside_an_existing_companion_fails() {
        let folder = scratch("open");
        let (path, store) = opened(&folder);
        let (owner, identity) = (folder.join("owner.jsonl"), store.destination.unwrap().1);
        let bytes = snapshot(&identity, &BTreeMap::from([(AccountId(7), 11)]));
        std::fs::write(&path, &bytes).unwrap();
        assert!(is_invalid(&Store::<u32>::open(&owner, identity, SUFFIX)));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn owner_only_files_are_never_created() {
        let folder = scratch("publish");
        let (path, mut store) = opened(&folder);
        assert!(owner_only_options().is_err());
        assert!(is_invalid(&publish(&path, b"{}")));
        assert!(is_invalid(&store.acknowledge(AccountId(7), 11)));
        assert!(store.records.is_empty());
        assert!(!path.exists());
        assert!(!pending(&path).exists());
        let names: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["owner.jsonl"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_unpublished_file_is_never_discarded() {
        let folder = scratch("discard");
        let (path, store) = opened(&folder);
        std::fs::write(pending(&path), b"stale").unwrap();
        assert!(is_invalid(&store.discard_unpublished()));
        assert_eq!(std::fs::read(pending(&path)).unwrap(), b"stale");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
