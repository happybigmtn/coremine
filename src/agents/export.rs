use super::{replay, AgentError, Evidence, RunConfig, SeedFamily};
use crate::economy::journal::store;
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

/// Writes portable deterministic logs; no destination path or wall time is encoded.
/// # Errors
/// Existing nonempty destination, encoding failure or output I/O failure.
pub fn write(out: &Path, evidence: &Evidence) -> Result<(), AgentError> {
    if out.exists() && fs::read_dir(out)?.next().is_some() {
        return Err(AgentError::Config("output directory is not empty".into()));
    }
    fs::create_dir_all(out)?;
    fs::write(out.join("evidence.json"), serde_json::to_vec(evidence)?)?;
    fs::write(
        out.join("economy.jsonl"),
        store::to_jsonl(&evidence.economy)?,
    )?;
    let mut transcript = String::new();
    for row in &evidence.transcript {
        transcript.push_str(&serde_json::to_string(row)?);
        transcript.push('\n');
    }
    fs::write(out.join("transcript.jsonl"), transcript)?;
    for (name, value) in views(evidence)? {
        fs::write(out.join(name), serde_json::to_vec_pretty(&value)?)?;
    }
    Ok(())
}
fn views(evidence: &Evidence) -> Result<Vec<(&'static str, serde_json::Value)>, AgentError> {
    Ok(vec![
        (
            "manifest.json",
            serde_json::json!({
                "format":evidence.format, "config":evidence.config,
                "seed_domains":evidence.seed_domains, "identities":evidence.identities,
                "limitations":evidence.limitations
            }),
        ),
        (
            "accounts.json",
            serde_json::to_value(&evidence.final_state.accounts)?,
        ),
        (
            "aggregate.json",
            serde_json::to_value(&evidence.final_state)?,
        ),
        ("coverage.json", serde_json::to_value(&evidence.coverage)?),
        (
            "invariants.json",
            serde_json::to_value(&evidence.invariants)?,
        ),
    ])
}
/// Loads a transcript packet and independently checks its separate public logs.
/// # Errors
/// Invalid JSON, missing output file, or divergent standalone logs.
pub fn read(out: &Path) -> Result<Evidence, AgentError> {
    let e: Evidence = serde_json::from_slice(&fs::read(out.join("evidence.json"))?)?;
    let events = store::from_jsonl(&fs::read_to_string(out.join("economy.jsonl"))?)?;
    let transcript = fs::read_to_string(out.join("transcript.jsonl"))?
        .lines()
        .map(serde_json::from_str::<super::InputRecord>)
        .collect::<Result<Vec<_>, _>>()?;
    if events != e.economy || transcript != e.transcript {
        return Err(AgentError::Config(
            "standalone transcript/event log differs from packet".into(),
        ));
    }
    for (name, expected) in views(&e)? {
        let actual: serde_json::Value = serde_json::from_slice(&fs::read(out.join(name))?)?;
        if actual != expected {
            return Err(AgentError::Config(format!(
                "exported {name} differs from packet"
            )));
        }
    }
    Ok(e)
}
const HELP: &str = concat!(
    "edge-agents --agents 100 --hours 48 --seed-family dev --root-seed 1 --out DIR\n",
    "edge-agents --replay DIR\n",
    "Real keyboard adapters; no Stage2 or production safety claim.\n",
);

#[derive(Default)]
struct Options {
    config: RunConfig,
    out: Option<PathBuf>,
    replay_dir: Option<PathBuf>,
    configured: bool,
}
impl Options {
    fn set(&mut self, arg: &str, value: OsString) -> Result<(), AgentError> {
        match arg {
            "--out" => self.out = Some(PathBuf::from(value)),
            "--replay" => self.replay_dir = Some(PathBuf::from(value)),
            "--agents" => self.config.agents = number(&value, arg)?,
            "--hours" => self.config.hours = number(&value, arg)?,
            "--root-seed" => self.config.root_seed = number(&value, arg)?,
            "--seed-family" => self.config.seed_family = seed_family(&value)?,
            _ => return Err(AgentError::Config(format!("unknown option {arg}"))),
        }
        self.configured |= ["--agents", "--hours", "--root-seed", "--seed-family"].contains(&arg);
        Ok(())
    }
}
fn seed_family(value: &std::ffi::OsStr) -> Result<SeedFamily, AgentError> {
    match value.to_str() {
        Some("dev") => Ok(SeedFamily::Dev),
        Some("holdout") => Ok(SeedFamily::Holdout),
        _ => Err(AgentError::Config(
            "seed-family must be dev or holdout".into(),
        )),
    }
}
fn options(mut args: impl Iterator<Item = OsString>) -> Result<Option<Options>, AgentError> {
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        let arg = arg
            .to_str()
            .ok_or_else(|| AgentError::Config("option is not UTF8".into()))?;
        if arg == "--help" {
            print!("{HELP}");
            return Ok(None);
        }
        let value = args
            .next()
            .ok_or_else(|| AgentError::Config(format!("missing value for {arg}")))?;
        options.set(arg, value)?;
    }
    Ok(Some(options))
}
/// CLI entry point; the live game terminal and agent binary share all game input handlers.
/// # Errors
/// Invalid arguments, I/O, invariant failure or transcript replay divergence.
pub fn cli(args: impl Iterator<Item = OsString>) -> Result<(), AgentError> {
    let Some(Options {
        config,
        out,
        replay_dir,
        configured,
    }) = options(args)?
    else {
        return Ok(());
    };
    if let Some(path) = replay_dir {
        if out.is_some() || configured {
            return Err(AgentError::Config("--replay takes no run options".into()));
        }
        let evidence = read(&path)?;
        let state = replay(&evidence)?;
        println!("Replay matches {}", state.digest);
        return Ok(());
    }
    let path = out.ok_or_else(|| AgentError::Config("--out is required".into()))?;
    if path.exists() && fs::read_dir(&path)?.next().is_some() {
        return Err(AgentError::Config("output directory is not empty".into()));
    }
    let evidence = super::runner::run_to(&config, &path)?;
    write(&path, &evidence)?;
    println!(
        "{} identities · {} events · {}\nKeyboard run completed; Stage2 targets remain open.",
        evidence.identities.len(),
        evidence.economy.len(),
        evidence.final_state.digest
    );
    Ok(())
}
fn number<T: std::str::FromStr>(value: &std::ffi::OsStr, name: &str) -> Result<T, AgentError> {
    value
        .to_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| AgentError::Config(format!("invalid integer for {name}")))
}
