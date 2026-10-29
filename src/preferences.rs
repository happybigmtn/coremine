//! App-owned appearance preferences, separate from game and economic state.
use crate::presentation::Theme;
use std::{
    io,
    path::{Path, PathBuf},
};

pub fn path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))?;
    Some(base.join("edge/preferences.json"))
}
pub fn load(path: &Path) -> Option<Theme> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Theme::from_id(data.get("theme")?.as_str()?)
}
pub fn save(path: &Path, theme: Theme) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Preference path needs a parent",
        )
    })?;
    std::fs::create_dir_all(parent)?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(
        &temporary,
        serde_json::to_vec_pretty(&serde_json::json!({"schema_version":1,"theme":theme.id()}))?,
    )?;
    std::fs::rename(temporary, path)
}
