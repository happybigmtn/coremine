//! The slot boundary (ADR 0001; spec "Slots", "Boundary test"): no file in
//! `crates/edge-table-server/` or `web/` outside a game's slot names that game, by its
//! identifier (the economy's ledger name in any spelling: `three-card-poker`,
//! `three_card_poker`, `ThreeCardPoker`) or its working title. Allowed: the two registries and their own tests,
//! kits naming their consumers in comments, documentation, the root crate's name
//! (`craps_terminal`, `craps-terminal`), and paths into a rule crate from a game's own slot.
//! American Roulette's existing mentions in shared files are S6's to move, so it is not
//! checked here.
//!
//! The games and their titles come from the economy (`GameId::ALL`) and the registry, so
//! this test names no game.
use craps_terminal::economy::quote::types::GameId;
use edge_table_server::game::GameRegistry;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The repository root (this crate is `crates/edge-table-server`).
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The registries, and the registries' own tests, which list every game by design.
const REGISTRIES: [&str; 4] = [
    "crates/edge-table-server/src/games/mod.rs",
    "crates/edge-table-server/tests/lobby.rs",
    "web/src/games/registry.ts",
    "web/src/games/registry.test.ts",
];

/// Shared files that exercise game-agnostic features, each with the reason it may
/// retain identifiers outside a game's slot.
const SHARED: [(&str, &str); 5] = [
    (
        "crates/edge-table-server/tests/projection.rs",
        "the projection is game-agnostic (CM-49); its tests price the economy's own books of \
         the independent-draw games and the reserved methods of the others",
    ),
    (
        "crates/edge-table-server/tests/mcp_journey.rs",
        "the agent's projection journey prices an economy book of another game (CM-49)",
    ),
    (
        "web/journeys/projection.journey.ts",
        "the projection view is game-agnostic (CM-49); its journey projects other games' books",
    ),
    (
        "web/journeys/shell-fixes.journey.ts",
        "the shared shell's S6-fixes journey uses the reference consumer; its historical \
         screenshot campaign path retains the original evidence owner's identifier",
    ),
    (
        "web/journeys/compact-band.journey.ts",
        "the shared shell's compact quote band (S24) is checked while a hand waits on a \
         decision, which needs a game whose rounds decide: it seats the reference consumer's \
         browser seed",
    ),
];

/// The marks tests: each lists the reference's marks (some of which read as a game's
/// working name) to prove no displayed string carries them, so they name no game.
const MARKS_TESTS: [&str; 2] = [
    "web/src/lobby/lobby.test.tsx",
    "web/journeys/lobby.journey.ts",
];

/// A marks test outside the two above declares itself with this line, so the list of marks it
/// scans for is not read as naming a game.
const MARKS_TEST_DECLARATION: &str = "slot-boundary: marks test";

/// Kit directories: a kit may name the games that consume it, in comments.
const KITS: [&str; 2] = ["web/src/kits/", "crates/edge-table-server/src/kits/"];

/// Theme packages (S15, ADR 0009): a theme dresses each game's table, so its token file, the
/// generated `tokens3d.ts` and the token schema key `tableDress` by game id; the theme
/// contract's `Family` names the five game families; and the colour-literal lint's baseline
/// lists the files it ratchets by path.
fn theme_dress(relative: &str) -> bool {
    (relative.starts_with("web/src/themes/")
        && (relative.ends_with("/tokens.json") || relative.ends_with("/tokens3d.ts")))
        || relative == "web/src/themes/tokens.schema.json"
        || relative == "web/src/themes/contract.ts"
        || relative == "web/scripts/colour-literals.baseline.json"
}

/// Generated or vendored directories and files, never source.
const SKIPPED: [&str; 5] = ["node_modules", "dist", "target", ".git", "dist-budget.json"];

struct Game {
    id: &'static str,
    /// The name's forms, lowercase: each identifier and title word sequence joined by `-`,
    /// `_`, a space or nothing.
    forms: Vec<String>,
}

fn forms(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = ["-", "_", " ", ""]
        .iter()
        .map(|sep| words.join(sep).to_ascii_lowercase())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn games() -> Vec<Game> {
    let registry = GameRegistry::standard();
    GameId::ALL
        .into_iter()
        .filter(|game| *game != GameId::AmericanRoulette)
        .map(|game| {
            let id = game.ledger_name();
            let mut all = forms(&id.split('-').map(str::to_owned).collect::<Vec<_>>());
            if let Some(listing) = registry.listing(id) {
                all.extend(forms(
                    &listing
                        .name
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                ));
            }
            all.sort();
            all.dedup();
            Game { id, forms: all }
        })
        .collect()
}

/// Whether `path` (relative, `/`-separated) is inside `id`'s slot.
fn in_slot(path: &str, id: &str) -> bool {
    let snake = id.replace('-', "_");
    path.starts_with(&format!("crates/edge-table-server/src/games/{snake}/"))
        || (path.starts_with(&format!("crates/edge-table-server/tests/{snake}_"))
            && has_extension(path, "rs"))
        // A game's artifacts: its roster and any other of its own (a table geometry, S8).
        || (path.starts_with(&format!("crates/edge-table-server/artifacts/{id}-"))
            && has_extension(path, "json"))
        || path.starts_with(&format!("crates/edge-table-server/fixtures/{id}/"))
        || path.starts_with(&format!("web/src/games/{id}/"))
        || path.starts_with(&format!("web/journeys/{id}/"))
}

fn has_extension(path: &str, extension: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn any_slot(path: &str, games: &[Game]) -> bool {
    games.iter().any(|game| in_slot(path, game.id))
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if SKIPPED.contains(&name.as_str()) {
            continue;
        }
        // A symlink (the worktree's shared node_modules) is never source.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// One mention: the game, the line and the text matched.
#[derive(Debug)]
struct Mention {
    game: &'static str,
    line: usize,
    text: String,
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

/// Every mention of a game in `text`. Overlapping names resolve to the longest (a title that
/// contains another game's name mentions only its own game); an occurrence
/// inside a longer word is not a mention, except at a camel-case or `_` joint.
fn mentions(text: &str, games: &[Game], rule_paths_allowed: bool) -> Vec<Mention> {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut found: Vec<(usize, usize, &'static str)> = Vec::new();
    for game in games {
        for form in &game.forms {
            let mut from = 0;
            while let Some(at) = lower[from..].find(form.as_str()) {
                let start = from + at;
                let end = start + form.len();
                from = start + 1;
                let before_ok = start == 0
                    || !is_word(bytes[start - 1])
                    || (bytes[start].is_ascii_uppercase() && bytes[start - 1].is_ascii_lowercase());
                let after_ok = end >= bytes.len()
                    || !is_word(bytes[end])
                    || bytes[end].is_ascii_uppercase()
                    || (bytes[end] == b's' && (end + 1 >= bytes.len() || !is_word(bytes[end + 1])));
                let root_crate =
                    lower[end..].starts_with("_terminal") || lower[end..].starts_with("-terminal");
                if before_ok && after_ok && !root_crate {
                    found.push((start, end, game.id));
                }
            }
        }
    }
    found.sort_by_key(|(start, end, _)| (std::cmp::Reverse(end - start), *start));
    let mut taken: Vec<(usize, usize)> = Vec::new();
    let mut out = Vec::new();
    for (start, end, game) in found {
        if taken.iter().any(|(s, e)| start < *e && *s < end) {
            continue;
        }
        taken.push((start, end));
        if rule_paths_allowed && in_rule_path(&lower, start) {
            continue;
        }
        out.push(Mention {
            game,
            line: lower[..start].matches('\n').count() + 1,
            text: text[start..end].to_owned(),
        });
    }
    out
}

/// Whether the name at `start` is part of a Rust path into the root crate
/// (`craps_terminal::<rule crate>::rules`).
fn in_rule_path(lower: &str, start: usize) -> bool {
    let head = &lower[..start];
    let path_start = head
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
        .map_or(0, |at| at + 1);
    let path = &head[path_start..];
    path.starts_with("craps_terminal::") || path.starts_with("crate::")
}

fn comment_line(text: &str, line: usize) -> bool {
    text.lines().nth(line - 1).is_some_and(|l| {
        let l = l.trim_start();
        l.starts_with("//") || l.starts_with('*') || l.starts_with("/*") || l.starts_with('#')
    })
}

#[test]
fn no_file_outside_a_games_slot_names_that_game() {
    let root = root();
    let games = games();
    let mut paths = Vec::new();
    for top in ["crates/edge-table-server", "web"] {
        files(&root.join(top), &mut paths);
    }
    let mut violations = Vec::new();
    for path in paths {
        let relative = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if REGISTRIES.contains(&relative.as_str())
            || SHARED.iter().any(|(file, _)| *file == relative)
            || MARKS_TESTS.contains(&relative.as_str())
            || theme_dress(&relative)
            || has_extension(&relative, "md")
            || relative.ends_with("package-lock.json")
        {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue; // binary assets
        };
        if text.contains(MARKS_TEST_DECLARATION) {
            continue;
        }
        let slotted = any_slot(&relative, &games);
        let kit = KITS.iter().any(|kit| relative.starts_with(kit));
        for mention in mentions(&text, &games, slotted) {
            if in_slot(&relative, mention.game) || (kit && comment_line(&text, mention.line)) {
                continue;
            }
            violations.push(format!(
                "{relative}:{}: names {} ({:?})",
                mention.line, mention.game, mention.text
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "files outside a game's slot name it:\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_boundary_check_finds_a_mention_and_spares_what_is_allowed() {
    let games = games();
    let named = |text: &str, rule_paths: bool| -> Vec<&'static str> {
        mentions(text, &games, rule_paths)
            .into_iter()
            .map(|m| m.game)
            .collect()
    };
    let shoe = GameId::ALL
        .into_iter()
        .find(|game| {
            game.ledger_name().contains('-')
                && GameId::ALL
                    .iter()
                    .any(|other| other != game && game.ledger_name().ends_with(other.ledger_name()))
        })
        .unwrap_or_else(|| unreachable!("a game whose identifier ends with another's"));
    let id = shoe.ledger_name();
    let snake = id.replace('-', "_");
    let camel: String = id
        .split('-')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect();
    // Every spelling of the identifier is a mention of that game, and only that game.
    assert_eq!(named(&format!("open_table(\"{id}\")"), false), [id]);
    assert_eq!(named(&format!("mod {snake};"), false), [id]);
    assert_eq!(named(&format!("GameId::{camel}"), false), [id]);
    // A path into the root crate, from a slot, is not.
    assert!(named(&format!("use craps_terminal::{snake}::rules;"), true).is_empty());
    assert_eq!(
        named(&format!("use craps_terminal::{snake}::rules;"), false),
        [id]
    );
    // The root crate's own name is not a mention.
    assert!(named("craps_terminal::economy and craps-terminal", false).is_empty());
    // A name inside a longer word is not.
    assert!(named(&format!("x{snake}y"), false).is_empty());
}

#[test]
fn every_game_but_american_roulette_has_a_server_slot_directory() {
    let root = root();
    for game in games() {
        let snake = game.id.replace('-', "_");
        let slot = root.join(format!("crates/edge-table-server/src/games/{snake}/mod.rs"));
        assert!(
            slot.is_file(),
            "{} has no slot at {}",
            game.id,
            slot.display()
        );
    }
}
