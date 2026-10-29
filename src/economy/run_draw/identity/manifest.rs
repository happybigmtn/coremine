//! Restricted manifest selection validation, not a general TOML parser.
//! The v1 boundary supports the exact one-line main dependency declarations only.
//! Relevant aliases, target/patch/workspace overrides and dependency subtables refuse.
//! Escaped or multiline TOML strings refuse rather than disguising a selection record.
use super::{DrawError, DIRECT};

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
}

fn relevant(text: &str) -> bool {
    tokens(text).any(|token| matches!(token, "rand" | "serde" | "serde_json" | "sha2"))
}

fn dependency_table(text: &str) -> bool {
    tokens(text).any(|token| {
        matches!(
            token,
            "dependencies" | "dev-dependencies" | "build-dependencies" | "patch" | "replace"
        )
    })
}

fn package_alias(line: &str) -> bool {
    let compact: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
    let compact = compact
        .replace("\"package\"", "package")
        .replace("'package'", "package");
    ["rand", "serde", "serde_json", "sha2"]
        .into_iter()
        .any(|name| {
            compact.contains(&format!("package=\"{name}\""))
                || compact.contains(&format!("package='{name}'"))
        })
}

fn declaration<'a>(line: &'a str, section: &str, seen: &mut Vec<&'a str>) -> Result<(), DrawError> {
    let Some((key, _)) = line.split_once('=') else {
        return Err(DrawError::Dependencies);
    };
    if dependency_table(key) && relevant(key) {
        return Err(DrawError::Dependencies);
    }
    if !dependency_table(section) {
        return Ok(());
    }
    if relevant(key) {
        return record_selected(line, section, seen);
    }
    reject_alias(line)
}

fn record_selected<'a>(
    line: &'a str,
    section: &str,
    seen: &mut Vec<&'a str>,
) -> Result<(), DrawError> {
    if section != "[dependencies]" || !DIRECT.lines().any(|expected| expected == line) {
        return Err(DrawError::Dependencies);
    }
    if seen.contains(&line) {
        return Err(DrawError::Dependencies);
    }
    seen.push(line);
    Ok(())
}

fn reject_alias(line: &str) -> Result<(), DrawError> {
    if package_alias(line) {
        return Err(DrawError::Dependencies);
    }
    Ok(())
}

fn section_allowed(line: &str) -> Result<(), DrawError> {
    if dependency_table(line) && relevant(line) {
        return Err(DrawError::Dependencies);
    }
    Ok(())
}

pub(super) fn validate(manifest: &str) -> Result<(), DrawError> {
    let mut section = "";
    let mut seen = Vec::new();
    for raw in manifest.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        check_string_form(line)?;
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            section_allowed(line)?;
            section = line;
        } else {
            declaration(line, section, &mut seen)?;
        }
    }
    if seen.len() != DIRECT.lines().count() {
        return Err(DrawError::Dependencies);
    }
    Ok(())
}

fn check_string_form(line: &str) -> Result<(), DrawError> {
    if line.contains('\\') || line.contains("\"\"\"") || line.contains("'''") {
        return Err(DrawError::Dependencies);
    }
    Ok(())
}
