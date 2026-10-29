//! The running Table Server: a loopback listener, one thread per connection, and one thread
//! that owns the core (the economy is single-threaded) and executes every MCP request and
//! every browser call in arrival order. After each it appends the new transcript records and
//! journal envelopes to the state directory, before the answer is sent.
//!
//! One origin serves three things (spec "Reach"): MCP at `/mcp`, the browser's WebSocket at
//! `/ws`, and the table's web bundle at every other `GET` path.
//!
//! Reach (ADR 0015): the listener binds `127.0.0.1` and nothing else; every request must
//! carry an allowlisted `Host` (`127.0.0.1:<port>`, `localhost:<port>`, and each configured
//! tailnet name such as `miner-05.<tailnet>.ts.net:8743`) and any `Origin` must be one of
//! the allowlisted origins, before anything else is looked at, so a rebinding page is
//! refused before authentication. Then `/mcp` needs a bearer token in `Authorization`, a
//! socket needs one in its first message within five seconds, and `/status` needs a
//! status-reader token; a token anywhere else (a URL, a cookie) is never looked at. The
//! bundle holds no secret and needs no token. Identities, roles and limits are the
//! [`Node`]'s; at most [`MAX_CONNECTIONS`] connections are served at once.
use crate::{
    backend::{
        local::{seed_digest, JournalHandle, LocalLedger, WalletEntry, WalletHandle},
        LedgerBackend,
    },
    browser,
    game::GameRegistry,
    http,
    identity::{self, Budgets, Label, Registry, Request, Role},
    node::{Denied, Node, SocketAnswer},
    projection::{Projector, ProjectorConfig},
    tournament::{self, Tournaments},
    transcript::{self, Header},
    web::{self, Bundle},
    websocket::{self, close, Message, ReadError, Reader, Side},
};
use craps_terminal::economy::{
    clock::{Clock, ScriptedClock, SystemClock, UnixTime},
    journal::{
        events::{EconomicEvent, Envelope},
        store::to_jsonl,
    },
    owner::Economy,
    quote::policy::PolicyVersion,
    units::{AtomicPerChip, Cents},
};
use rand::{rngs::OsRng, TryRngCore};
use std::{
    fs::{self, OpenOptions},
    io::{self, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Condvar, Mutex, PoisonError,
    },
    thread,
    time::{Duration, Instant},
};

/// The Table Server's port (spec "Reach").
pub const DEFAULT_PORT: u16 = 8740;

/// How long an idle keep-alive connection is held.
const IDLE: Duration = Duration::from_secs(60);

/// How long a new socket has to send its `{"auth": …}` message (spec "Tokens travel").
pub const AUTH_DEADLINE: Duration = Duration::from_secs(5);

/// How long an authenticated socket may stay silent; the page pings well inside it.
const SOCKET_IDLE: Duration = Duration::from_secs(120);

/// How often the core thread lets the Run executor play due rounds when no request comes.
const TICK: Duration = Duration::from_millis(50);

/// The most connections served at once; one more is closed unread.
pub const MAX_CONNECTIONS: usize = 64;

/// A socket closed for a valid token whose role has no session here (a status reader, a
/// watcher naming a session it may not watch).
pub const FORBIDDEN: u16 = 4403;

/// The funded local profile's house donation (`serve --funded-local`, CR-MB1 "Decision for
/// local play"): 10,000,000.00 CMLOC in atomic units, at which the house's capacity admits one
/// card of the table-drawn draw games per round. The economy's rules, odds and limits are
/// unchanged; only the development house is funded.
pub const FUNDED_LOCAL_DONATION: i64 = 1_000_000_000;

/// Where and how to serve.
#[derive(Clone, Debug)]
pub struct Config {
    /// The loopback port; 0 lets the system choose (tests).
    pub port: u16,
    /// Holds `identities.json`, the development `token`, and this run's `seed`,
    /// `transcript.jsonl`, `journal.jsonl` and `wallet.jsonl` (earlier
    /// runs' are kept beside them, suffixed with their genesis).
    pub state_dir: PathBuf,
    /// A fixed development seed (64 hex characters) instead of a fresh one, for journeys
    /// that must draw the same pockets twice, such as the transport parity test. The seed
    /// file is read, never written; the state directory then holds no `seed`.
    pub seed_file: Option<PathBuf>,
    /// The built web bundle to serve; `None` serves no page.
    pub web_dir: Option<PathBuf>,
    /// The node's tailnet names with their port (`miner-05.<tailnet>.ts.net:8743`): each is
    /// an allowed `Host`, and `https://` each an allowed `Origin`, for `tailscale serve`.
    pub public_hosts: Vec<String>,
    /// The Coremine worker's status file `miner_status` reads (a stub file on the local
    /// ledger); `None` answers `miner_unavailable`.
    pub miner_status: Option<PathBuf>,
    /// A journey-only file holding a number of seconds the local ledger's economic clock runs
    /// ahead of the wall clock, re-read before every request, so a journey can reach an EDGE
    /// close without waiting a day. Economic time still never runs backwards.
    pub clock_file: Option<PathBuf>,
    /// A journey-only fault hook: while this file reads `settle-after-accept`, the economy's
    /// clock falls back three days once the economy has accepted a new book, so the
    /// settlement that follows acceptance fails in the same call and the table holds the
    /// round (S2-recovery). Removing the file clears the fault. Local ledger only; off by
    /// default; refused beside a public host; recorded in the transcript header.
    pub fault_file: Option<PathBuf>,
    /// The identity's projection-CPU budget, milliseconds per minute.
    pub projection_cpu_ms: u64,
    /// A development-only house donation, in atomic units, made at genesis through the
    /// economy's published `donate` (CR-MB1): it raises the house capacity so tables whose
    /// single book can return 10,000× its stake are admitted on the local ledger. Off by
    /// default; the transcript header records it so a replay rebuilds the same ledger.
    pub house_donation: Option<i64>,
    /// Journey-only hooks ledgers attached to games (S21: `--ledger-fixture GAME=FILE`), each
    /// in place of the ledger the game's module registers; a test fixture, never a game's
    /// own registration.
    pub ledger_fixtures: Vec<(String, crate::hooks::Ledger)>,
}

/// Binds the loopback listener. There is deliberately no way to bind anything else.
///
/// # Errors
/// The port is taken.
pub fn bind(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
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

/// Reads a 32-byte secret stored as hex in `path`, creating it (mode 0600) when absent:
/// the bearer token persists across runs, the seed is new for every run.
fn secret(path: &Path) -> io::Result<[u8; 32]> {
    if let Ok(text) = fs::read_to_string(path) {
        return decode(text.trim())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "secret is not 64 hex"));
    }
    let mut bytes = [0_u8; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| io::Error::other("no OS entropy"))?;
    let mut file = private(OpenOptions::new().write(true).create_new(true)).open(path)?;
    writeln!(file, "{}", encode(&bytes))?;
    Ok(bytes)
}

fn encode(bytes: &[u8]) -> String {
    crate::hex(bytes)
}

fn decode(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0_u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

#[cfg(unix)]
fn restrict(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn restrict(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// The files one development ledger's run leaves in the state directory.
const RUN_FILES: [&str; 4] = ["transcript.jsonl", "journal.jsonl", "wallet.jsonl", "seed"];

/// Moves the previous run's transcript, journal and seed aside, named by that run's
/// genesis, so a restart never overwrites an audit trail and never reuses a seed: the
/// development ledger restarts fresh (until edge-economy 18R's recovery contract), and a
/// reused seed would repeat the previous run's draws, which its transcript discloses.
fn archive(dir: &Path) -> io::Result<()> {
    let transcript = dir.join("transcript.jsonl");
    let stamp = fs::read_to_string(&transcript)
        .ok()
        .and_then(|text| {
            let first = text.lines().next()?.to_owned();
            serde_json::from_str::<Header>(&first).ok()
        })
        .map_or_else(|| SystemClock.now().0, |header| header.genesis);
    for name in RUN_FILES {
        let path = dir.join(name);
        if path.exists() {
            let (stem, extension) = name.split_once('.').unwrap_or((name, ""));
            let named = |copy: u32| {
                let suffix = if copy == 0 {
                    String::new()
                } else {
                    format!("-{copy}")
                };
                if extension.is_empty() {
                    dir.join(format!("{stem}-{stamp}{suffix}"))
                } else {
                    dir.join(format!("{stem}-{stamp}{suffix}.{extension}"))
                }
            };
            // Two runs started within one second share a genesis; never overwrite.
            let archived = (0..u32::MAX)
                .map(named)
                .find(|candidate| !candidate.exists())
                .unwrap_or_else(|| named(u32::MAX));
            fs::rename(&path, archived)?;
        }
    }
    Ok(())
}

/// The bearer token in `path`, as the proxy reads it.
///
/// # Errors
/// The file is missing or malformed.
pub fn read_token(path: &Path) -> io::Result<String> {
    let text = fs::read_to_string(path)?;
    let token = text.trim();
    decode(token)
        .map(|_| token.to_owned())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "token is not 64 hex"))
}

/// A status, its extra headers and its body.
type Answer = (u16, Vec<(String, String)>, Option<Vec<u8>>);

/// One piece of work for the core, and where its answer goes.
enum Job {
    /// One HTTP request to `/mcp`.
    Mcp {
        request: http::Message,
        reply: mpsc::Sender<Answer>,
    },
    /// One `GET /status`.
    Status {
        request: http::Message,
        reply: mpsc::Sender<Answer>,
    },
    /// A socket's first message: its caller name and welcome, or why it was denied.
    Open {
        text: String,
        reply: mpsc::Sender<Result<(String, String), Denied>>,
    },
    /// One message on an authenticated socket.
    Socket {
        caller: String,
        text: String,
        reply: mpsc::Sender<SocketAnswer>,
    },
    /// A socket ended.
    Closed { caller: String },
    /// The one-second ticker: tournaments open, start, end and pay with nobody connected.
    Tick,
}

/// What every connection checks before anything else: `Host` and `Origin`.
#[derive(Clone)]
struct Gate {
    hosts: Vec<String>,
    origins: Vec<String>,
    /// The tailnet names, served over HTTPS by `tailscale serve`.
    secure: Vec<String>,
}

impl Gate {
    fn new(port: u16, public_hosts: &[String]) -> Self {
        let local = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let mut origins: Vec<String> = local.iter().map(|host| format!("http://{host}")).collect();
        origins.extend(public_hosts.iter().map(|host| format!("https://{host}")));
        let mut hosts = local.to_vec();
        hosts.extend(public_hosts.iter().cloned());
        Self {
            hosts,
            origins,
            secure: public_hosts.to_vec(),
        }
    }

    /// Whether `request` names a `Host` or `Origin` outside the allowlist (answered 403).
    fn foreign(&self, request: &http::Message) -> bool {
        !request
            .header("host")
            .is_some_and(|host| self.hosts.iter().any(|allowed| allowed == host))
            || request
                .header("origin")
                .is_some_and(|origin| !self.origins.iter().any(|allowed| allowed == origin))
    }

    /// Whether the request's `Host` is served over HTTPS (a tailnet name).
    fn secure(&self, request: &http::Message) -> bool {
        request
            .header("host")
            .is_some_and(|host| self.secure.iter().any(|name| name == host))
    }
}

/// What a connection thread needs besides its stream.
#[derive(Clone)]
struct Shared {
    gate: Gate,
    jobs: mpsc::Sender<Job>,
    bundle: Arc<Option<Bundle>>,
}

/// Sends `job` to the core and waits for its answer on `rx`.
fn ask<T>(shared: &Shared, job: Job, rx: &mpsc::Receiver<T>) -> Option<T> {
    shared.jobs.send(job).ok()?;
    rx.recv().ok()
}

fn respond_answer(writer: &mut TcpStream, answer: &Answer) -> io::Result<()> {
    let (status, headers, body) = answer;
    let headers: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    http::respond(writer, *status, &headers, body.as_deref())
}

fn connection(stream: TcpStream, shared: &Shared) -> io::Result<()> {
    stream.set_read_timeout(Some(IDLE))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    while let Some(request) = http::read(&mut reader)? {
        let close = request
            .header("connection")
            .is_some_and(|value| value.eq_ignore_ascii_case("close"));
        if shared.gate.foreign(&request) {
            http::respond(&mut writer, 403, &[], None)?;
            return Ok(());
        }
        let path = request
            .second
            .split('?')
            .next()
            .unwrap_or_default()
            .to_owned();
        if path == "/ws" {
            // The socket owns the stream from here; nothing is buffered past the head
            // because a client sends no frame before it reads the 101.
            return socket(&request, writer, reader, shared);
        }
        if path == "/status" {
            if request.first != "GET" {
                http::respond(&mut writer, 405, &[("Allow", "GET")], None)?;
                return Ok(());
            }
            let (tx, rx) = mpsc::channel();
            let Some(answer) = ask(shared, Job::Status { request, reply: tx }, &rx) else {
                return Ok(());
            };
            respond_answer(&mut writer, &answer)?;
            if close || answer.0 != 200 {
                return Ok(());
            }
            continue;
        }
        if path != "/mcp" {
            page(&mut writer, &request, shared)?;
            if close {
                return Ok(());
            }
            continue;
        }
        let (tx, rx) = mpsc::channel();
        let Some(answer) = ask(shared, Job::Mcp { request, reply: tx }, &rx) else {
            return Ok(());
        };
        respond_answer(&mut writer, &answer)?;
        if close || matches!(answer.0, 401 | 403) {
            return Ok(());
        }
    }
    Ok(())
}

/// Serves one file of the web bundle.
fn page(writer: &mut TcpStream, request: &http::Message, shared: &Shared) -> io::Result<()> {
    let bundle = shared.bundle.as_ref().as_ref();
    let Some(asset) = bundle.and_then(|bundle| bundle.get(&request.second)) else {
        return http::respond(writer, 404, &[], None);
    };
    if request.first != "GET" {
        return http::respond(writer, 405, &[("Allow", "GET")], None);
    }
    let policy = web::content_security_policy(
        request.header("host").unwrap_or_default(),
        shared.gate.secure(request),
    );
    let headers = [
        ("Content-Type", asset.content_type),
        ("Cache-Control", asset.cache),
        ("Content-Security-Policy", policy.as_str()),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Opener-Policy", "same-origin"),
    ];
    http::respond(writer, 200, &headers, Some(&asset.body))
}

fn close_with(writer: &mut TcpStream, code: u16) -> io::Result<()> {
    websocket::write_frame(writer, &Message::Close(Some(code)), None)
}

/// Upgrades to a WebSocket, authenticates the first message, then relays each call to the
/// core and its answer back, in order.
fn socket(
    request: &http::Message,
    mut writer: TcpStream,
    reader: BufReader<TcpStream>,
    shared: &Shared,
) -> io::Result<()> {
    let upgrade = request
        .header("upgrade")
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
    let key = request.header("sec-websocket-key");
    let (true, Some(key), Some("13")) = (upgrade, key, request.header("sec-websocket-version"))
    else {
        return http::respond(&mut writer, 400, &[("Sec-WebSocket-Version", "13")], None);
    };
    if request.first != "GET" {
        return http::respond(&mut writer, 405, &[("Allow", "GET")], None);
    }
    let accept = websocket::accept_key(key);
    http::respond(
        &mut writer,
        101,
        &[
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Accept", accept.as_str()),
        ],
        None,
    )?;
    let stream = reader.into_inner();
    stream.set_read_timeout(Some(AUTH_DEADLINE))?;
    let mut frames = Reader::new(stream, Side::Server);
    let opened = match frames.read() {
        Ok(Message::Text(text)) => {
            let (tx, rx) = mpsc::channel();
            ask(shared, Job::Open { text, reply: tx }, &rx).unwrap_or(Err(Denied::Unauthorized))
        }
        _ => Err(Denied::Unauthorized),
    };
    let caller = match opened {
        Ok((caller, welcome)) => {
            websocket::write_frame(&mut writer, &Message::Text(welcome), None)?;
            caller
        }
        Err(Denied::Unauthorized) => return close_with(&mut writer, close::UNAUTHORIZED),
        Err(Denied::Forbidden) => return close_with(&mut writer, FORBIDDEN),
    };
    let result = relay(&caller, &mut frames, &mut writer, shared);
    let _ = shared.jobs.send(Job::Closed { caller });
    result
}

/// Relays an authenticated socket's messages to the core and its answers back, in order.
fn relay(
    caller: &str,
    frames: &mut Reader<TcpStream>,
    writer: &mut TcpStream,
    shared: &Shared,
) -> io::Result<()> {
    frames.get_ref().set_read_timeout(Some(SOCKET_IDLE))?;
    loop {
        match frames.read() {
            Ok(Message::Text(text)) => {
                if let Some(pong) = browser::pong(&text) {
                    websocket::write_frame(writer, &Message::Text(pong), None)?;
                    continue;
                }
                let (tx, rx) = mpsc::channel();
                let job = Job::Socket {
                    caller: caller.to_owned(),
                    text,
                    reply: tx,
                };
                match ask(shared, job, &rx) {
                    Some(SocketAnswer::Send(answer)) => {
                        websocket::write_frame(writer, &Message::Text(answer), None)?;
                    }
                    Some(SocketAnswer::Close(code)) => return close_with(writer, code),
                    None => return close_with(writer, 1011),
                }
            }
            Ok(Message::Ping(payload)) => {
                websocket::write_frame(writer, &Message::Pong(payload), None)?;
            }
            Ok(Message::Pong(_)) => {}
            Ok(Message::Binary(_)) => return close_with(writer, close::UNSUPPORTED),
            Ok(Message::Close(_)) => return close_with(writer, 1000),
            Err(ReadError::Violation(violation)) => return close_with(writer, violation.code),
            Err(ReadError::Io(_)) => return Ok(()),
        }
    }
}

/// Appends what the core and the ledger produced since the last flush: the transcript, the
/// economy's journal and the wallets' movements outside custody.
struct Exports {
    transcript: fs::File,
    journal: fs::File,
    wallet: fs::File,
    records: usize,
    envelopes: usize,
    movements: usize,
}

impl Exports {
    fn open(dir: &Path, header: &Header, ledger: &LocalLedger) -> io::Result<Self> {
        let mut transcript = private(OpenOptions::new().write(true).create(true).truncate(true))
            .open(dir.join("transcript.jsonl"))?;
        transcript.write_all(transcript::line(header)?.as_bytes())?;
        let mut journal = private(OpenOptions::new().write(true).create(true).truncate(true))
            .open(dir.join("journal.jsonl"))?;
        journal.write_all(to_jsonl([].iter()).map_err(io::Error::other)?.as_bytes())?;
        let wallet = private(OpenOptions::new().write(true).create(true).truncate(true))
            .open(dir.join("wallet.jsonl"))?;
        let mut exports = Self {
            transcript,
            journal,
            wallet,
            records: 0,
            envelopes: 0,
            movements: 0,
        };
        exports.flush(
            &[],
            &ledger.journal_handle().envelopes_since(0),
            &ledger.wallet_handle().entries_since(0),
        )?;
        Ok(exports)
    }

    /// Appends what is new: `records`, and the ledger's envelopes and wallet movements past
    /// the counts already written (the caller reads only those).
    fn flush(
        &mut self,
        records: &[transcript::Record],
        envelopes: &[craps_terminal::economy::journal::events::Envelope],
        movements: &[WalletEntry],
    ) -> io::Result<()> {
        for movement in movements {
            self.wallet
                .write_all(transcript::line(movement)?.as_bytes())?;
        }
        self.movements += movements.len();
        self.wallet.flush()?;
        for record in records {
            self.transcript
                .write_all(transcript::line(record)?.as_bytes())?;
        }
        self.records += records.len();
        for envelope in envelopes {
            self.journal
                .write_all(transcript::line(envelope)?.as_bytes())?;
        }
        self.envelopes += envelopes.len();
        self.transcript.flush()?;
        self.journal.flush()
    }
}

/// Serves until the listener fails. Writes the bound URL to `announce` once listening.
///
/// # Errors
/// The state directory, its secrets or the listener could not be set up.
pub fn serve(config: &Config, announce: &mut impl Write) -> io::Result<()> {
    fs::create_dir_all(&config.state_dir)?;
    restrict(&config.state_dir)?;
    bootstrap(&config.state_dir)?;
    let fixed = match &config.seed_file {
        Some(path) => Some(
            fs::read_to_string(path)
                .ok()
                .and_then(|text| decode(text.trim()))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{}: not a 64-hex seed", path.display()),
                    )
                })?,
        ),
        None => None,
    };
    let bundle = config.web_dir.as_deref().map(Bundle::load).transpose()?;
    archive(&config.state_dir)?;
    let seed = match fixed {
        Some(seed) => seed,
        None => secret(&config.state_dir.join("seed"))?,
    };
    let listener = bind(config.port)?;
    let port = listener.local_addr()?.port();
    let gate = Gate::new(port, &config.public_hosts);
    let (jobs, queue) = mpsc::channel::<Job>();
    let core_config = config.clone();
    let (ready_tx, ready_rx) = mpsc::channel::<io::Result<()>>();
    let ticker = jobs.clone();
    thread::spawn(move || core(&core_config, &seed, &queue, &ticker, &ready_tx));
    ready_rx
        .recv()
        .map_err(|_| io::Error::other("the core thread stopped"))??;
    if bundle.is_some() {
        writeln!(
            announce,
            "edge-table-server table at http://127.0.0.1:{port}/"
        )?;
    }
    writeln!(
        announce,
        "edge-table-server listening on http://127.0.0.1:{port}/mcp"
    )?;
    announce.flush()?;
    let shared = Shared {
        gate,
        jobs,
        bundle: Arc::new(bundle),
    };
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let stream = stream?;
        if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            open.fetch_sub(1, Ordering::SeqCst);
            drop(stream);
            continue;
        }
        let shared = shared.clone();
        let open = Arc::clone(&open);
        thread::spawn(move || {
            let _ = connection(stream, &shared);
            open.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}

/// A state directory with no registry yet gets the development identity, `dev`, a writer
/// labelled agent, whose token is the `token` file (an existing one is adopted, so a token
/// an earlier version wrote keeps working). A directory with a registry gets nothing, even
/// an empty one: identities an operator issued or revoked stay as they are.
fn bootstrap(dir: &Path) -> io::Result<()> {
    let registry = Registry::open(dir).map_err(io::Error::other)?;
    if registry.exists() {
        return Ok(());
    }
    let path = dir.join("token");
    let existing = fs::read_to_string(&path)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|token| decode(token).is_some());
    let token = if let Some(token) = existing {
        token
    } else {
        let token = identity::new_token()?;
        let _ = fs::remove_file(&path);
        identity::write_token_file(&path, &token)?;
        token
    };
    let request = Request {
        name: "dev".into(),
        label: Label::Agent,
        role: Role::Writer,
        budgets: Budgets::default(),
    };
    Registry::issue_with(dir, request, SystemClock.now().0, Some(token))
        .map(|_| ())
        .map_err(io::Error::other)
}

/// What the core thread runs on: the node, its exports and the ledger's read handles.
struct Core {
    node: Node,
    exports: Exports,
    journal: JournalHandle,
    wallets: WalletHandle,
}

impl Core {
    /// The development ledger at `clock`'s instant, its exports and the node over the
    /// state directory's identities, with the sessions opened at start exported.
    fn open(config: &Config, seed: &[u8; 32], clock: &ScriptedClock) -> io::Result<Self> {
        let dir = config.state_dir.as_path();
        let mut root = match &config.fault_file {
            None => LocalLedger::development(clock.clone(), *seed).map_err(io::Error::other)?,
            Some(file) => {
                // The fault clock reads the economy's own durable log to see an acceptance
                // land, so the hook's ledger keeps one beside the state directory's exports;
                // it starts empty every run.
                let folder = dir.join("fault-economy");
                let _ = fs::remove_dir_all(&folder);
                fs::create_dir_all(&folder)?;
                let log = folder.join("journal.jsonl");
                let fault = SettleAfterAccept::new(clock.clone(), file.clone(), log.clone());
                let economy =
                    Economy::open_under(&log, PolicyVersion::COREMINE, AtomicPerChip::CENTS, fault)
                        .map_err(io::Error::other)?;
                LocalLedger::on_economy(economy, *seed)
            }
        };
        if let Some(amount) = config.house_donation {
            root = root
                .with_house_donation(Cents(amount))
                .map_err(io::Error::other)?;
        }
        let header = Header {
            house_donation: config.house_donation,
            fault_hook: config.fault_file.is_some(),
            ..Header::local(clock.now().0, seed_digest(seed))
        };
        let exports = Exports::open(dir, &header, &root)?;
        let registry = Registry::open(dir).map_err(io::Error::other)?;
        let journal = root.journal_handle();
        let wallets = root.wallet_handle();
        let tournaments = Tournaments::new(tournament::Config::load(dir, root.escrow_handle()));
        // The node's one projection worker, pricing with the ledger's own quote service.
        let projector = Projector::spawn(root.quote_service(), ProjectorConfig::default())?;
        let seats = Box::new(move |identity| {
            root.seat_for(identity)
                .map(|ledger| Box::new(ledger) as Box<dyn LedgerBackend>)
        });
        let fixtures = config.ledger_fixtures.clone();
        let games = move || {
            let mut games = GameRegistry::standard();
            for (game, ledger) in &fixtures {
                games.attach_ledger(game, ledger.clone());
            }
            games
        };
        let node = Node::new(
            registry,
            seats,
            games,
            clock.clone(),
            "local",
            config.miner_status.clone(),
            Some((projector, config.projection_cpu_ms)),
        )
        .with_tournaments(tournaments);
        let mut core = Self {
            node,
            exports,
            journal,
            wallets,
        };
        core.flush()?;
        Ok(core)
    }

    /// Appends what the node and the ledger produced since the last flush.
    fn flush(&mut self) -> io::Result<()> {
        let envelopes = self.journal.envelopes_since(self.exports.envelopes);
        let movements = self.wallets.entries_since(self.exports.movements);
        self.exports
            .flush(&self.node.new_records(), &envelopes, &movements)
    }
}

/// What woke the core: a job, a tick with no request, or every sender gone.
enum Wake {
    Job(Job),
    Tick,
    Closed,
}

/// The core's next wake. With a Run open, wake at least every TICK so its rounds play with
/// nobody asking, and at once while the last tick took a step (a finishing Run plays a
/// round a tick, answering requests between them); with none, wait for a request (an idle
/// node costs nothing).
fn next_wake(queue: &mpsc::Receiver<Job>, running: bool, stepping: bool) -> Wake {
    if running && stepping {
        match queue.try_recv() {
            Ok(job) => Wake::Job(job),
            Err(mpsc::TryRecvError::Empty) => Wake::Tick,
            Err(mpsc::TryRecvError::Disconnected) => Wake::Closed,
        }
    } else if running {
        match queue.recv_timeout(TICK) {
            Ok(job) => Wake::Job(job),
            Err(mpsc::RecvTimeoutError::Timeout) => Wake::Tick,
            Err(mpsc::RecvTimeoutError::Disconnected) => Wake::Closed,
        }
    } else {
        queue.recv().map_or(Wake::Closed, Wake::Job)
    }
}

/// The core thread: builds the ledger and the node, then executes jobs in order.
fn core(
    config: &Config,
    seed: &[u8; 32],
    queue: &mpsc::Receiver<Job>,
    jobs: &mpsc::Sender<Job>,
    ready: &mpsc::Sender<io::Result<()>>,
) {
    let clock = ScriptedClock::at(SystemClock.now());
    let mut core = match Core::open(config, seed, &clock) {
        Ok(core) => core,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    if ready.send(Ok(())).is_err() {
        return;
    }
    let alarm = Arc::new(Alarm::default());
    spawn_ticker(jobs.clone(), Arc::clone(&alarm));
    let _disarm = Disarm(Arc::clone(&alarm));
    // Whether the last tick took a step: a finishing Run has its next round due at once.
    let mut stepping = false;
    loop {
        // Tournament Mode's next deadline, after whatever the last job or tick changed: the
        // ticker sleeps until then (an idle node does not wake).
        alarm.set(core.node.next_tournament_tick(Instant::now()));
        let job = match next_wake(queue, core.node.running(), stepping) {
            Wake::Job(job) => Some(job),
            Wake::Tick => None,
            Wake::Closed => return,
        };
        // Economic time never runs backwards, whatever the wall clock (or a journey's
        // clock file) does.
        let ahead = config.clock_file.as_deref().map_or(0, clock_offset);
        let edge_now = UnixTime(SystemClock.now().0.saturating_add(ahead));
        clock.set(edge_now.max(clock.now()));
        core.node.refresh();
        let now = Instant::now();
        let Some(job) = job else {
            // No request: the Run executor plays the rounds that are due, and they are
            // exported like any command's. A tick that took no step wrote nothing.
            stepping = core.node.tick() > 0;
            if !stepping {
                continue;
            }
            if let Err(error) = core.flush() {
                let _ = writeln!(io::stderr(), "edge-table-server: export failed: {error}");
            }
            continue;
        };
        match job {
            Job::Mcp { request, reply } => {
                let response = core.node.mcp(&request, now);
                if let Err(error) = core.flush() {
                    let body = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": {"code": -32603, "message": format!("export failed: {error}")}
                    });
                    let _ = reply.send((500, Vec::new(), Some(body.to_string().into_bytes())));
                    continue;
                }
                let headers = response
                    .session
                    .map(|session| vec![("Mcp-Session-Id".to_owned(), session)])
                    .unwrap_or_default();
                let body = response.body.map(|body| body.to_string().into_bytes());
                let _ = reply.send((response.status, headers, body));
            }
            Job::Status { request, reply } => {
                let (status, body) = core.node.status(&request, now);
                let headers = vec![
                    ("Content-Type".to_owned(), "application/json".to_owned()),
                    ("Cache-Control".to_owned(), "no-store".to_owned()),
                ];
                let body = body.map(|body| body.to_string().into_bytes());
                let _ = reply.send((status, headers, body));
            }
            Job::Open { text, reply } => {
                let _ = reply.send(core.node.open_socket(&text, now));
            }
            Job::Socket {
                caller,
                text,
                reply,
            } => {
                let answer = core.node.socket_message(&caller, &text, now);
                let answer = match core.flush() {
                    Ok(()) => answer,
                    Err(error) => SocketAnswer::Send(
                        serde_json::json!({"id": null, "error": format!("export failed: {error}")})
                            .to_string(),
                    ),
                };
                let _ = reply.send(answer);
            }
            Job::Closed { caller } => core.node.close_socket(&caller),
            Job::Tick => {
                if core.node.tick_tournaments(now) {
                    if let Err(error) = core.flush() {
                        let _ = writeln!(io::stderr(), "edge-table-server: export failed: {error}");
                    }
                }
            }
        }
    }
}

/// When the core next wants a [`Job::Tick`], as the core last computed it (Tournament
/// Mode's next deadline), shared with the ticker.
#[derive(Default)]
struct Alarm {
    state: Mutex<AlarmState>,
    changed: Condvar,
}

#[derive(Default)]
struct AlarmState {
    next: Option<Instant>,
    /// The core stopped: the ticker ends.
    closed: bool,
}

impl Alarm {
    /// Arms the ticker for `next` (`None`: no tick wanted); wakes it only when that changed.
    fn set(&self, next: Option<Instant>) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.next != next {
            state.next = next;
            self.changed.notify_one();
        }
    }

    fn close(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closed = true;
        self.changed.notify_one();
    }
}

/// Closes the alarm when the core thread ends, however it returns.
struct Disarm(Arc<Alarm>);

impl Drop for Disarm {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Posts a tick to the core's queue at each deadline the core armed, so tournaments move with
/// nobody connected (registration closes, the countdown opens, the horn sounds, prizes are
/// paid), and sleeps in between: with no deadline due it does not wake at all.
fn spawn_ticker(jobs: mpsc::Sender<Job>, alarm: Arc<Alarm>) {
    thread::spawn(move || loop {
        let mut state = alarm.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if state.closed {
                return;
            }
            match state.next {
                None => {
                    state = alarm
                        .changed
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                Some(at) => {
                    let now = Instant::now();
                    if at <= now {
                        break;
                    }
                    state = alarm
                        .changed
                        .wait_timeout(state, at - now)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
        }
        // Consumed: the core arms the next deadline once it has run this tick.
        state.next = None;
        drop(state);
        if jobs.send(Job::Tick).is_err() {
            return;
        }
    });
}

/// The seconds a journey's clock file sets the economic clock ahead; 0 when it holds none.
fn clock_offset(path: &Path) -> i64 {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// The economy's clock under the journey-only fault hook: `inner` until the fault file
/// reads `settle-after-accept` and the economy's durable log at `log` holds an acceptance
/// that arrived after the file armed it; then three days earlier, so the settlement that
/// follows acceptance fails in the same call. Clearing the file restores `inner`.
struct SettleAfterAccept {
    inner: ScriptedClock,
    file: PathBuf,
    log: PathBuf,
    /// Acceptances already in the log when the fault armed (the rounds before it).
    baseline: std::sync::Mutex<Option<usize>>,
}

impl SettleAfterAccept {
    const ARMED: &'static str = "settle-after-accept";
    const FALL: i64 = 3 * 86_400;

    fn new(inner: ScriptedClock, file: PathBuf, log: PathBuf) -> Self {
        Self {
            inner,
            file,
            log,
            baseline: std::sync::Mutex::new(None),
        }
    }

    fn accepted(&self) -> usize {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter_map(|line| serde_json::from_str::<Envelope>(line).ok())
            .filter(|row| matches!(row.event, EconomicEvent::Accepted(_)))
            .count()
    }
}

impl Clock for SettleAfterAccept {
    fn now(&self) -> UnixTime {
        let now = self.inner.now();
        let armed = fs::read_to_string(&self.file).is_ok_and(|text| text.trim() == Self::ARMED);
        let Ok(mut baseline) = self.baseline.lock() else {
            return now;
        };
        if !armed {
            *baseline = None;
            return now;
        }
        let accepted = self.accepted();
        let first = *baseline.get_or_insert(accepted);
        if accepted > first {
            UnixTime(now.0 - Self::FALL)
        } else {
            now
        }
    }
}
