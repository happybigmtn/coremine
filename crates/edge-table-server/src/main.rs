//! `edge-table-server serve [--port N] [--state-dir DIR] [--web-dir DIR] [--seed-file FILE]
//! [--miner-status FILE] [--clock-file FILE] [--fault-file FILE] [--projection-cpu-ms N] [--funded-local | --house-donation N]`
//! runs the Table Server on
//! `127.0.0.1` (default port 8740) with the local development ledger, serving the table's web
//! bundle from `--web-dir` (default: the web package's build in this checkout, when it exists)
//! and `miner_status` from the worker status file `--miner-status` (default: this checkout's
//! stub status file), with `--projection-cpu-ms` the projection-CPU budget per minute of
//! each identity whose own budgets set none; `--seed-file`, `--clock-file`, `--fault-file`
//! (a held round on demand: while it reads `settle-after-accept` the economy cannot settle what it
//! accepted), `--house-donation` (a development-only house donation at genesis, CR-MB1) and
//! `--ledger-fixture GAME=FILE` (a test ledger attached to a game, S21) are for journeys,
//! and `--funded-local` is the funded local profile, the donation every table-drawn game's
//! local play uses (`runtime::FUNDED_LOCAL_DONATION`);
//! `edge-table-server mcp-stdio [--url URL] [--token-file FILE]` is the stdio proxy a local
//! agent host launches; `edge-table-server audit [--state-dir DIR]` prints a run's journal
//! projection and canonical journal as JSON; `edge-table-server identity add|list|revoke`
//! issues, lists and revokes identities (an issued token is shown once, or written only to
//! `--token-file`).
use edge_table_server::{
    audit,
    identity::{self, Budgets, Label, Registry, Request, Role},
    projection::DEFAULT_CPU_MS_PER_MINUTE,
    proxy::{self, Endpoint},
    runtime::{self, Config, DEFAULT_PORT, FUNDED_LOCAL_DONATION},
};
use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

/// What `--funded-local` is, for `--help`.
const FUNDED_LOCAL_HELP: &str =
    "--funded-local     the funded local profile: a development house donation of
                   10,000,000.00 at genesis (--house-donation 1000000000), so the
                   house's capacity admits a table-drawn game's smallest book";

const USAGE: &str =
    "usage: edge-table-server serve [--port N] [--state-dir DIR] [--web-dir DIR] [--seed-file FILE]
                               [--miner-status FILE] [--clock-file FILE] [--fault-file FILE] [--public-host NAME:PORT]...
                               [--projection-cpu-ms N] [--funded-local | --house-donation N] [--ledger-fixture GAME=FILE]
       edge-table-server mcp-stdio [--url URL] [--token-file FILE]
       edge-table-server audit [--state-dir DIR]
       edge-table-server identity add --name NAME --label human|agent --role writer|watcher|status
                [--sessions A,B] [--books-per-hour N] [--token-file FILE] [--state-dir DIR]
       edge-table-server identity list [--state-dir DIR]
       edge-table-server identity revoke --name NAME [--state-dir DIR]";

/// The web package's build in the checkout this binary was built from.
fn default_web_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/dist"));
    dir.join("index.html").is_file().then_some(dir)
}

/// The stub worker status file in the checkout this binary was built from.
fn default_miner_status() -> Option<PathBuf> {
    let file = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/worker-status-stub.json"
    ));
    file.is_file().then_some(file)
}

fn default_state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EDGE_TS_STATE_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("edge-table-server")
}

/// `--name value` pairs; anything else is an error.
fn options(args: &[String], allowed: &[&str]) -> Result<Vec<(String, String)>, String> {
    let mut pairs = Vec::new();
    let mut args = args.iter();
    while let Some(name) = args.next() {
        if !allowed.contains(&name.as_str()) {
            return Err(format!("unknown option {name}"));
        }
        let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
        pairs.push((name.clone(), value.clone()));
    }
    Ok(pairs)
}

fn serve(args: &[String]) -> Result<(), String> {
    let mut config = Config {
        port: DEFAULT_PORT,
        state_dir: default_state_dir(),
        seed_file: None,
        web_dir: default_web_dir(),
        public_hosts: Vec::new(),
        miner_status: default_miner_status(),
        clock_file: None,
        fault_file: None,
        projection_cpu_ms: DEFAULT_CPU_MS_PER_MINUTE,
        house_donation: None,
        ledger_fixtures: Vec::new(),
    };
    let allowed = [
        "--port",
        "--state-dir",
        "--web-dir",
        "--seed-file",
        "--public-host",
        "--miner-status",
        "--clock-file",
        "--fault-file",
        "--projection-cpu-ms",
        "--house-donation",
        "--ledger-fixture",
    ];
    // `--funded-local` is the one option without a value.
    let funded_local = args.iter().any(|arg| arg == "--funded-local");
    let args: Vec<String> = args
        .iter()
        .filter(|arg| *arg != "--funded-local")
        .cloned()
        .collect();
    for (name, value) in options(&args, &allowed)? {
        match name.as_str() {
            "--port" => config.port = value.parse().map_err(|_| format!("bad port {value}"))?,
            "--web-dir" => config.web_dir = Some(PathBuf::from(value)),
            "--seed-file" => config.seed_file = Some(PathBuf::from(value)),
            "--public-host" => config.public_hosts.push(value),
            "--miner-status" => config.miner_status = Some(PathBuf::from(value)),
            "--clock-file" => config.clock_file = Some(PathBuf::from(value)),
            "--fault-file" => config.fault_file = Some(PathBuf::from(value)),
            "--projection-cpu-ms" => {
                config.projection_cpu_ms = value
                    .parse()
                    .map_err(|_| format!("bad projection CPU budget {value}"))?;
            }
            "--house-donation" => {
                config.house_donation = Some(
                    value
                        .parse()
                        .ok()
                        .filter(|amount: &i64| *amount > 0)
                        .ok_or_else(|| format!("bad house donation {value}"))?,
                );
            }
            "--ledger-fixture" => {
                let (game, path) = value
                    .split_once('=')
                    .ok_or_else(|| format!("--ledger-fixture is GAME=FILE, not {value}"))?;
                let text = std::fs::read_to_string(path)
                    .map_err(|error| format!("--ledger-fixture {path}: {error}"))?;
                let ledger = edge_table_server::hooks::Ledger::parse(&text).map_err(|errors| {
                    let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
                    format!("--ledger-fixture {path}: {}", errors.join("; "))
                })?;
                config.ledger_fixtures.push((game.to_owned(), ledger));
            }
            _ => config.state_dir = PathBuf::from(value),
        }
    }
    if config.fault_file.is_some() && !config.public_hosts.is_empty() {
        return Err("--fault-file is for local journeys only; drop --public-host".into());
    }
    if funded_local {
        if config.house_donation.is_some() {
            return Err(
                "--funded-local is a house donation already; drop --house-donation or the profile"
                    .into(),
            );
        }
        config.house_donation = Some(FUNDED_LOCAL_DONATION);
    }
    runtime::serve(&config, &mut io::stderr()).map_err(|error| error.to_string())
}

fn stdio(args: &[String]) -> Result<(), String> {
    let mut url = format!("http://127.0.0.1:{DEFAULT_PORT}/mcp");
    let mut token_file = default_state_dir().join("token");
    for (name, value) in options(args, &["--url", "--token-file"])? {
        match name.as_str() {
            "--url" => url = value,
            _ => token_file = PathBuf::from(value),
        }
    }
    let endpoint = Endpoint::parse(&url)?;
    let token = runtime::read_token(&token_file)
        .map_err(|error| format!("{}: {error}", token_file.display()))?;
    proxy::run(&endpoint, &token, io::stdin().lock(), io::stdout().lock())
        .map_err(|error| error.to_string())
}

fn audit(args: &[String]) -> Result<(), String> {
    let mut dir = default_state_dir();
    for (_, value) in options(args, &["--state-dir"])? {
        dir = PathBuf::from(value);
    }
    let report = audit::audit(&dir).map_err(|error| error.to_string())?;
    writeln!(io::stdout(), "{report}").map_err(|error| error.to_string())
}

fn identity_command(args: &[String]) -> Result<(), String> {
    let (verb, rest) = args.split_first().ok_or(USAGE)?;
    let allowed: &[&str] = match verb.as_str() {
        "add" => &[
            "--name",
            "--label",
            "--role",
            "--sessions",
            "--books-per-hour",
            "--token-file",
            "--state-dir",
        ],
        "list" => &["--state-dir"],
        "revoke" => &["--name", "--state-dir"],
        _ => return Err(USAGE.into()),
    };
    let pairs = options(rest, allowed)?;
    let get = |name: &str| {
        pairs
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    let dir = get("--state-dir").map_or_else(default_state_dir, PathBuf::from);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = io::stdout().lock();
    match verb.as_str() {
        "list" => {
            let registry = Registry::open(&dir).map_err(|e| e.to_string())?;
            for identity in registry.identities() {
                writeln!(out, "{}", identity.public()).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        "revoke" => {
            let name = get("--name").ok_or("revoke needs --name")?;
            Registry::revoke(&dir, &name).map_err(|e| e.to_string())?;
            writeln!(out, "identity {name} revoked").map_err(|e| e.to_string())
        }
        _ => add_identity(&dir, &get, &mut out),
    }
}

/// `identity add`: issues the identity and shows its token once, or writes it only to
/// `--token-file` (mode 0600, never replacing a file).
fn add_identity(
    dir: &std::path::Path,
    get: &dyn Fn(&str) -> Option<String>,
    out: &mut impl Write,
) -> Result<(), String> {
    let fail = |e: io::Error| e.to_string();
    let name = get("--name").ok_or("add needs --name")?;
    let label = match get("--label").as_deref() {
        Some("human") => Label::Human,
        Some("agent") => Label::Agent,
        _ => return Err("--label is human or agent".into()),
    };
    let sessions: Vec<String> = get("--sessions")
        .map(|list| list.split(',').map(|s| s.trim().to_owned()).collect())
        .unwrap_or_default();
    let role = match get("--role").as_deref() {
        Some("writer") => Role::Writer,
        Some("watcher") => Role::Watcher { sessions },
        Some("status") => Role::Status,
        _ => return Err("--role is writer, watcher or status".into()),
    };
    let mut budgets = Budgets::default();
    if let Some(books) = get("--books-per-hour") {
        budgets.books_per_edge_hour = books
            .parse()
            .map_err(|_| format!("bad --books-per-hour {books}"))?;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let token_file = get("--token-file").map(PathBuf::from);
    if let Some(path) = token_file.as_ref().filter(|path| path.exists()) {
        return Err(format!("{}: exists; not replaced", path.display()));
    }
    let request = Request {
        name,
        label,
        role,
        budgets,
    };
    let (issued, token) = Registry::issue(dir, request, now).map_err(|e| e.to_string())?;
    writeln!(
        out,
        "identity {} ({} {}) issued",
        issued.name,
        issued.label.as_str(),
        issued.role.name()
    )
    .map_err(fail)?;
    if let Some(path) = token_file {
        identity::write_token_file(&path, &token)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        return writeln!(out, "token written to {} (mode 0600)", path.display()).map_err(fail);
    }
    writeln!(out, "token: {token}").map_err(fail)?;
    writeln!(
        out,
        "This token is shown once; the Table Server keeps only its digest."
    )
    .map_err(fail)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("serve") => serve(&args[1..]),
        Some("mcp-stdio") => stdio(&args[1..]),
        Some("audit") => audit(&args[1..]),
        Some("identity") => identity_command(&args[1..]),
        Some("--help" | "-h" | "help") => {
            writeln!(io::stdout(), "{USAGE}\n\n{FUNDED_LOCAL_HELP}").map_err(|e| e.to_string())
        }
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr(), "edge-table-server: {error}");
            ExitCode::from(2)
        }
    }
}
