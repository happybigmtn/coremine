//! Where the binary keeps its durable economy log (D80).
use std::{ffi::OsString, path::PathBuf};

/// The variable that names the log file outright.
pub const LOG_ENV: &str = "EVOLUTION_ECONOMY_LOG";

/// The log path: `$EVOLUTION_ECONOMY_LOG`, else
/// `$XDG_DATA_HOME/evolution-terminal/economy.jsonl`, else
/// `~/.local/share/evolution-terminal/economy.jsonl`; `None` when none of them is set. Empty
/// values count as unset, and a relative `XDG_DATA_HOME` is ignored, as the XDG base
/// directory specification requires.
pub fn economy_log_path(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name| var(name).filter(|value: &OsString| !value.is_empty());
    if let Some(path) = set(LOG_ENV) {
        return Some(PathBuf::from(path));
    }
    let data = set("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".local/share")))?;
    Some(data.join("evolution-terminal").join("economy.jsonl"))
}
