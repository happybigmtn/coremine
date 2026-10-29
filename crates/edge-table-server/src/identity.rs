//! Identities (spec "Identities", "Tokens travel"; ADR 0015): who may act on a Table Server.
//!
//! Each identity is a name, a human or agent [`Label`], a [`Role`] (writer of its own
//! session, watcher of named sessions, or status reader) and its [`Budgets`], bound to one
//! bearer token. `edge-table-server identity add` issues the token once and the
//! [`Registry`] keeps only its SHA-256 digest, in `identities.json` (mode 0600) in the state
//! directory. A running server re-reads the file when it changes, so an identity added or
//! revoked takes effect at the next authentication.
//!
//! The browser exchanges its identity token once, in the socket's first message, for a
//! [`SessionTokens`] token that is valid 15 minutes and refreshed over the socket; session
//! tokens live only in the server's memory, also as digests.
//!
//! No token is ever written anywhere but the one place the operator asked for (stdout of
//! `identity add`, or its `--token-file`); every comparison is between equal-length digests
//! and runs over all of them, so timing says nothing about a token.
use crate::backend::IdentityId;
use rand::{rngs::OsRng, TryRngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

/// The registry file's name in the state directory.
pub const FILE: &str = "identities.json";
/// The registry format's name and version.
pub const FORMAT: &str = "edge-ts-identities";
pub const VERSION: u32 = 1;

/// How long a browser session token is valid (spec "Tokens travel").
pub const SESSION_TTL: Duration = Duration::from_secs(15 * 60);

/// The most live session tokens one identity holds; issuing another retires its oldest, so
/// refreshing in a loop cannot grow the server's memory.
pub const SESSION_TOKENS_PER_IDENTITY: usize = 32;

/// The default books per EDGE hour: room for the longest local Run (10,000 rounds) twice.
pub const DEFAULT_BOOKS_PER_EDGE_HOUR: u64 = 20_000;

/// Whether a person or a program acts under the identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Label {
    Human,
    Agent,
}

impl Label {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }
}

/// What the identity may do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Role {
    /// Changes and commits the books of its own session (named after the identity).
    Writer,
    /// Reads the named sessions and may stop their Runs; never bets.
    Watcher { sessions: Vec<String> },
    /// Reads the node's `/status` and nothing else.
    Status,
}

impl Role {
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Writer => "writer",
            Self::Watcher { .. } => "watcher",
            Self::Status => "status",
        }
    }

    /// Whether this role may send the command named `command` to a session: a writer
    /// anything, a watcher reads (`is_read`) and `stop_run`, a status reader nothing.
    #[must_use]
    pub fn permits(&self, command: &str, is_read: bool) -> bool {
        match self {
            Self::Writer => true,
            Self::Watcher { .. } => is_read || command == "stop_run",
            Self::Status => false,
        }
    }
}

/// The identity budgets the Table Server enforces whatever the client asks (spec "Identity
/// budgets"). This slice enforces books per EDGE hour; the others are bound to the identity
/// here and enforced where their quantity exists (the longest Run and Σ max profit with
/// Runs, SOL with the devnet backend, projection CPU with the projection worker).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budgets {
    pub books_per_edge_hour: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub longest_run: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_profit_per_edge_hour: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sol_lamports_per_day: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection_cpu_ms_per_minute: Option<u64>,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            books_per_edge_hour: DEFAULT_BOOKS_PER_EDGE_HOUR,
            longest_run: None,
            max_profit_per_edge_hour: None,
            sol_lamports_per_day: None,
            projection_cpu_ms_per_minute: None,
        }
    }
}

/// One identity as the registry keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub id: u32,
    pub name: String,
    pub label: Label,
    #[serde(flatten)]
    pub role: Role,
    pub budgets: Budgets,
    /// When it was issued, Unix seconds.
    pub issued: i64,
    /// The token's digest ([`digest`]), never the token.
    pub token_sha256: String,
}

impl Identity {
    #[must_use]
    pub fn key(&self) -> IdentityId {
        IdentityId(self.id)
    }

    /// The identity without its digest, as `identity list` and `/status` show it.
    #[must_use]
    pub fn public(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        if let Some(map) = value.as_object_mut() {
            map.remove("token_sha256");
        }
        value
    }
}

/// What `identity add` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub name: String,
    pub label: Label,
    pub role: Role,
    pub budgets: Budgets,
}

/// Why the registry refused or failed.
#[derive(Debug)]
pub enum RegistryError {
    Invalid(String),
    Io(io::Error),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(reason) => f.write_str(reason),
            Self::Io(error) => write!(f, "{FILE}: {error}"),
        }
    }
}

impl std::error::Error for RegistryError {}

impl From<io::Error> for RegistryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// A fresh 256-bit token as 64 lowercase hex characters.
///
/// # Errors
/// The OS has no entropy to give.
pub fn new_token() -> io::Result<String> {
    let mut bytes = [0_u8; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| io::Error::other("no OS entropy"))?;
    Ok(crate::hex(&bytes))
}

/// The digest a token is stored and compared as.
#[must_use]
pub fn digest(token: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"edge-ts-token-v1\0");
    hash.update(token.trim().as_bytes());
    hash.finalize().into()
}

fn decode_digest(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0_u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

/// Equal-length comparison that always looks at every byte.
fn same(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0_u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// Whether `name` can name an identity and its session: 1–32 of `a-z`, `0-9` and `-`,
/// starting with a letter or digit.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    /// The next id to issue: ids are never reused, so nothing held for a revoked identity
    /// (a session token, a session, a limit) can pass to a later one.
    #[serde(default)]
    next_id: u32,
    identities: Vec<Identity>,
}

#[cfg(unix)]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600)
}

#[cfg(not(unix))]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

/// Writes `text` to `path` with mode 0600, replacing it atomically.
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let partial = path.with_extension("partial");
    let _ = fs::remove_file(&partial);
    let mut file = private(OpenOptions::new().write(true).create_new(true)).open(&partial)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&partial, path)
}

/// Writes a token where the operator asked (`--token-file`), mode 0600, never replacing a
/// file that exists.
///
/// # Errors
/// The file exists or cannot be written.
pub fn write_token_file(path: &Path, token: &str) -> io::Result<()> {
    let mut file = private(OpenOptions::new().write(true).create_new(true)).open(path)?;
    writeln!(file, "{token}")?;
    file.sync_all()
}

/// The identities of one state directory.
#[derive(Debug)]
pub struct Registry {
    path: PathBuf,
    identities: Vec<Identity>,
    next_id: u32,
    /// The file's modification time when last read, to notice changes.
    stamp: Option<SystemTime>,
}

fn stamp(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Registry {
    /// Reads `dir`'s registry; an absent file is an empty registry.
    ///
    /// # Errors
    /// The file exists but cannot be read or is not a registry.
    pub fn open(dir: &Path) -> Result<Self, RegistryError> {
        let path = dir.join(FILE);
        let mut registry = Self {
            path,
            identities: Vec::new(),
            next_id: 1,
            stamp: None,
        };
        registry.reload()?;
        Ok(registry)
    }

    fn reload(&mut self) -> Result<(), RegistryError> {
        let stamp = stamp(&self.path);
        let (identities, next_id) = match fs::read_to_string(&self.path) {
            Ok(text) => {
                let file: File = serde_json::from_str(&text)
                    .map_err(|e| RegistryError::Invalid(format!("{FILE}: {e}")))?;
                if file.format != FORMAT || file.version != VERSION {
                    return Err(RegistryError::Invalid(format!(
                        "{FILE}: {} v{} is not {FORMAT} v{VERSION}",
                        file.format, file.version
                    )));
                }
                let floor = file.identities.iter().map(|i| i.id).max().unwrap_or(0) + 1;
                (file.identities, file.next_id.max(floor))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Vec::new(), 1),
            Err(error) => return Err(error.into()),
        };
        self.identities = identities;
        self.next_id = next_id;
        self.stamp = stamp;
        Ok(())
    }

    /// Re-reads the file if it changed since it was read. A file that became unreadable
    /// keeps the identities already known.
    pub fn refresh(&mut self) {
        if stamp(&self.path) != self.stamp {
            let _ = self.reload();
        }
    }

    fn save(&self) -> io::Result<()> {
        let file = File {
            format: FORMAT.into(),
            version: VERSION,
            next_id: self.next_id,
            identities: self.identities.clone(),
        };
        let mut text = serde_json::to_string_pretty(&file).map_err(io::Error::other)?;
        text.push('\n');
        write_private(&self.path, &text)
    }

    /// Holds the registry's lock file for one read-modify-write by the identity command.
    fn locked<T>(
        dir: &Path,
        change: impl FnOnce(&mut Self) -> Result<T, RegistryError>,
    ) -> Result<T, RegistryError> {
        let lock = private(OpenOptions::new().write(true).create(true).truncate(false))
            .open(dir.join("identities.lock"))?;
        lock.lock()?;
        let mut registry = Self::open(dir)?;
        let result = change(&mut registry)?;
        registry.save()?;
        Ok(result)
    }

    /// Issues an identity in `dir` and returns it with its token, the only time the token
    /// exists outside the caller's hands.
    ///
    /// # Errors
    /// An invalid or taken name, a watcher with no sessions, or the file cannot be written.
    pub fn issue(
        dir: &Path,
        request: Request,
        now: i64,
    ) -> Result<(Identity, String), RegistryError> {
        Self::issue_with(dir, request, now, None)
    }

    /// [`Self::issue`] with a given token instead of a fresh one (the development identity
    /// adopts the token file an earlier version wrote).
    ///
    /// # Errors
    /// As [`Self::issue`].
    pub fn issue_with(
        dir: &Path,
        request: Request,
        now: i64,
        token: Option<String>,
    ) -> Result<(Identity, String), RegistryError> {
        if !valid_name(&request.name) {
            return Err(RegistryError::Invalid(format!(
                "{:?}: a name is 1-32 of a-z, 0-9 and -",
                request.name
            )));
        }
        if let Role::Watcher { sessions } = &request.role {
            if sessions.is_empty() || !sessions.iter().all(|s| valid_name(s)) {
                return Err(RegistryError::Invalid(
                    "a watcher names the sessions it watches (--sessions a,b)".into(),
                ));
            }
        }
        let token = match token {
            Some(token) => token,
            None => new_token()?,
        };
        Self::locked(dir, |registry| {
            if registry.identities.iter().any(|i| i.name == request.name) {
                return Err(RegistryError::Invalid(format!(
                    "an identity named {} exists",
                    request.name
                )));
            }
            let id = registry.next_id;
            registry.next_id += 1;
            let identity = Identity {
                id,
                name: request.name,
                label: request.label,
                role: request.role,
                budgets: request.budgets,
                issued: now,
                token_sha256: crate::hex(&digest(&token)),
            };
            registry.identities.push(identity.clone());
            Ok((identity, token))
        })
    }

    /// Removes the identity named `name`; its tokens stop working at the next
    /// authentication.
    ///
    /// # Errors
    /// No such identity, or the file cannot be written.
    pub fn revoke(dir: &Path, name: &str) -> Result<(), RegistryError> {
        Self::locked(dir, |registry| {
            let before = registry.identities.len();
            registry.identities.retain(|i| i.name != name);
            if registry.identities.len() == before {
                return Err(RegistryError::Invalid(format!("no identity named {name}")));
            }
            Ok(())
        })
    }

    /// Whether the registry file exists (an empty registry may be one whose identities were
    /// all revoked).
    #[must_use]
    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    #[must_use]
    pub fn identities(&self) -> &[Identity] {
        &self.identities
    }

    #[must_use]
    pub fn get(&self, id: IdentityId) -> Option<&Identity> {
        self.identities.iter().find(|i| i.id == id.0)
    }

    #[must_use]
    pub fn named(&self, name: &str) -> Option<&Identity> {
        self.identities.iter().find(|i| i.name == name)
    }

    /// The identity whose token is `token`, comparing against every digest.
    #[must_use]
    pub fn authenticate(&self, token: &str) -> Option<&Identity> {
        let presented = digest(token);
        let mut found = None;
        for identity in &self.identities {
            let stored = decode_digest(&identity.token_sha256).unwrap_or([0; 32]);
            if same(&presented, &stored) && found.is_none() {
                found = Some(identity);
            }
        }
        found
    }
}

/// The browser's short-lived session tokens, in memory only.
#[derive(Debug, Default)]
pub struct SessionTokens {
    live: Vec<([u8; 32], IdentityId, Instant)>,
}

impl SessionTokens {
    /// A new token for `identity`, valid for [`SESSION_TTL`] from `now`, and its expiry.
    ///
    /// # Errors
    /// The OS has no entropy to give.
    pub fn issue(&mut self, identity: IdentityId, now: Instant) -> io::Result<(String, Instant)> {
        self.live.retain(|(_, _, expires)| *expires > now);
        let held = self
            .live
            .iter()
            .filter(|(_, id, _)| *id == identity)
            .count();
        if held >= SESSION_TOKENS_PER_IDENTITY {
            if let Some(oldest) = self.live.iter().position(|(_, id, _)| *id == identity) {
                self.live.remove(oldest);
            }
        }
        let token = new_token()?;
        let expires = now + SESSION_TTL;
        self.live.push((digest(&token), identity, expires));
        Ok((token, expires))
    }

    /// The identity a live session token belongs to, and when the token expires.
    #[must_use]
    pub fn authenticate(&self, token: &str, now: Instant) -> Option<(IdentityId, Instant)> {
        let presented = digest(token);
        let mut found = None;
        for (stored, identity, expires) in &self.live {
            if same(&presented, stored) && *expires > now && found.is_none() {
                found = Some((*identity, *expires));
            }
        }
        found
    }

    /// Forgets every token of identities `keep` rejects (revoked identities).
    pub fn retain(&mut self, keep: impl Fn(IdentityId) -> bool) {
        self.live.retain(|(_, identity, _)| keep(*identity));
    }
}
