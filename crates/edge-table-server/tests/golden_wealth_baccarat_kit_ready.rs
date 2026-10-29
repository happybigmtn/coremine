//! Kit readiness (ADR GW-0002; grill Q70, Q176, F12, C14): the boosted core under
//! `games/golden_wealth_baccarat/boosted/` names neither boosted table and imports nothing from
//! another game's slot, so the integrator's extraction is a move; and only `profile.rs` names
//! `RULES`.
use std::path::{Path, PathBuf};

fn slot() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/games/golden_wealth_baccarat")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| unreachable!("{}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Words matched anywhere, case-sensitive as listed.
const BANNED: [&str; 16] = [
    "golden",
    "Golden",
    "GOLDEN",
    "touchstone",
    "Touchstone",
    "assay",
    "Assay",
    "gilt",
    "Gilt",
    "hallmark",
    "Hallmark",
    "tarnish",
    "Tarnish",
    "Electrum",
    "electrum",
    "vitrine",
];

/// Identifier forms of both boosted tables, matched anywhere: the kebab, snake and camel
/// spellings of each table's id, read from the two rule crates so that this file need not
/// spell another game's name (the seam's boundary test).
fn ids() -> Vec<String> {
    [
        craps_terminal::golden_wealth_baccarat::rules::RULES.game_id,
        craps_terminal::lightning_baccarat::rules::RULES.game_id,
    ]
    .into_iter()
    .flat_map(|id| {
        let camel: String = id
            .split('-')
            .map(|word| {
                let mut chars = word.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_ascii_uppercase().to_string() + chars.as_str()
                })
            })
            .collect();
        [id.to_owned(), id.replace('-', "_"), camel]
    })
    .collect()
}

/// Words matched only whole (F12), case-insensitively.
const WHOLE: [&str; 1] = ["gw"];

/// Documented false positives: `(file name, matched text)`. The crate's own identifiers
/// (`LightningCard`, `Round::lightning`) and the protocol's field names (`charged`, `arcs`) are
/// not banned, so they need no entry.
const ALLOWED: [(&str, &str); 0] = [];

/// The crate's modules the core may import (ADR GW-0002).
const TERMINAL: [&str; 3] = [
    "craps_terminal::boosted_baccarat",
    "craps_terminal::economy",
    "craps_terminal::baccarat",
];

/// The server crate's modules that belong to a game rather than to the shared server.
const GAME_MODULES: [&str; 2] = ["games", "american_roulette"];

/// External crates the core may use.
const EXTERNAL: [&str; 5] = ["std", "core", "serde", "serde_json", "rand"];

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn whole_word_at(text: &str, word: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    lower.match_indices(word).any(|(at, _)| {
        let before = at == 0 || !is_word(bytes[at - 1]);
        let end = at + word.len();
        let after = end >= bytes.len() || !is_word(bytes[end]);
        before && after
    })
}

/// Every banned name in `text`.
fn names(file: &str, text: &str) -> Vec<String> {
    let mut found: Vec<String> = BANNED
        .iter()
        .map(|word| (*word).to_owned())
        .chain(ids())
        .filter(|word| text.contains(word.as_str()))
        .collect();
    found.extend(
        WHOLE
            .iter()
            .filter(|word| whole_word_at(text, word))
            .map(|word| (*word).to_owned()),
    );
    found.retain(|word| !ALLOWED.contains(&(file, word.as_str())));
    found
}

/// The first segment after each `root::`, including each name of a `root::{…}` group.
fn first_segments(text: &str, root: &str) -> Vec<String> {
    let mut out = Vec::new();
    let needle = format!("{root}::");
    let bytes = text.as_bytes();
    for (at, _) in text.match_indices(&needle) {
        if at > 0 && is_word(bytes[at - 1]) {
            continue;
        }
        let rest = &text[at + needle.len()..];
        if let Some(group) = rest.strip_prefix('{') {
            let mut depth = 1;
            let mut item = String::new();
            let mut items = Vec::new();
            for c in group.chars() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    ',' if depth == 1 => items.push(std::mem::take(&mut item)),
                    _ => {}
                }
                if depth == 1 && c != ',' {
                    item.push(c);
                }
            }
            items.push(item);
            for item in items {
                let name: String = item
                    .trim()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    out.push(name);
                }
            }
        } else {
            out.push(
                rest.chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect(),
            );
        }
    }
    out
}

/// The external crates a file's `use` items start from.
fn use_roots(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim_start)
        .filter_map(|line| {
            line.strip_prefix("pub use ")
                .or_else(|| line.strip_prefix("use "))
        })
        .map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect()
        })
        .collect()
}

/// Every import of `text` from outside the core.
fn foreign_imports(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    if text.contains("super::super") {
        found.push("super::super".to_owned());
    }
    for module in first_segments(text, "craps_terminal") {
        let path = format!("craps_terminal::{module}");
        if !TERMINAL.contains(&path.as_str()) {
            found.push(path);
        }
    }
    for module in first_segments(text, "crate") {
        if GAME_MODULES.contains(&module.as_str()) {
            found.push(format!("crate::{module}"));
        }
    }
    for root in use_roots(text) {
        let local = ["crate", "super", "self", "craps_terminal"].contains(&root.as_str());
        if !local && !EXTERNAL.contains(&root.as_str()) {
            found.push(root);
        }
    }
    found
}

fn names_rules(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.match_indices("RULES").any(|(at, _)| {
        let end = at + "RULES".len();
        (at == 0 || !is_word(bytes[at - 1])) && (end >= bytes.len() || !is_word(bytes[end]))
    })
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| unreachable!("{}: {e}", path.display()))
}

#[test]
fn the_core_names_neither_boosted_table() {
    let mut files = Vec::new();
    rust_files(&slot().join("boosted"), &mut files);
    assert!(files.len() >= 4, "the core has its files");
    for path in files {
        let file = path
            .file_name()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        let found = names(&file, &read(&path));
        assert!(found.is_empty(), "{} names {found:?}", path.display());
    }
}

#[test]
fn the_core_imports_only_shared_modules_and_the_boosted_mechanism() {
    let mut files = Vec::new();
    rust_files(&slot().join("boosted"), &mut files);
    for path in files {
        let found = foreign_imports(&read(&path));
        assert!(found.is_empty(), "{} imports {found:?}", path.display());
    }
}

#[test]
fn only_the_profile_names_rules() {
    let mut files = Vec::new();
    rust_files(&slot(), &mut files);
    let naming: Vec<String> = files
        .iter()
        .filter(|path| names_rules(&read(path)))
        .filter_map(|path| path.strip_prefix(slot()).ok())
        .map(|path| path.display().to_string())
        .collect();
    assert_eq!(naming, vec!["profile.rs".to_owned()]);
}

#[test]
fn the_checks_find_what_they_ban_and_spare_what_is_allowed() {
    assert_eq!(names("x.rs", "let gw = 1;"), vec!["gw"]);
    assert!(names("x.rs", "let gw_cache = 1; // gwen").is_empty());
    assert_eq!(names("x.rs", "an Assay card"), vec!["Assay"]);
    assert_eq!(
        names("x.rs", "GameId::GoldenWealthBaccarat"),
        vec!["Golden", "GoldenWealthBaccarat"]
    );
    let sibling = format!(
        "\"{}\"",
        craps_terminal::lightning_baccarat::rules::RULES.game_id
    );
    assert_eq!(names("x.rs", &sibling).len(), 1, "{sibling}");
    assert!(names("x.rs", "round.lightning: Vec<LightningCard>; charged, arcs").is_empty());

    assert_eq!(
        foreign_imports("use crate::{game::Edit, games::other::Book};"),
        vec!["crate::games"]
    );
    assert_eq!(
        foreign_imports("use craps_terminal::{economy::x, other_game::y};"),
        vec!["craps_terminal::other_game"]
    );
    assert_eq!(
        foreign_imports("use super::super::profile::PROFILE;"),
        vec!["super::super"]
    );
    assert_eq!(foreign_imports("use ratatui::Frame;"), vec!["ratatui"]);
    assert!(foreign_imports(
        "use super::refusals;\nuse crate::{favourites::BookFacts, protocol::{EventBody, Refusal}};\nuse craps_terminal::economy::quote::types::QuoteRequest;\nuse std::collections::BTreeMap;"
    )
    .is_empty());

    assert!(names_rules("pub static RULES: Rules"));
    assert!(!names_rules("rules: &'static Rules, ALL_RULES_X"));
}
