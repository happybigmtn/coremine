//! The Craps roster artifact (ADR 0006, seam Q112): every target of `Bet::all()` with its
//! stable ID from `Bet::target_id`, its wager-ledger family, payout and limit, and the
//! templates that derive the targets a roll creates: a travelled Come or Don't Come contract
//! on its number, and the odds behind any established contract. The browser's hit map reads
//! targets and templates from `artifacts/craps-roster.json`, which a test keeps equal to
//! [`artifact_json`]; no browser code parses an ID.
use craps_terminal::craps::{
    demo::{Bet, CHIPS},
    economy::{wager, STAKE_QUANTUM},
};
use serde::{Deserialize, Serialize};

/// The artifact's schema version; a change to its shape bumps it.
pub const SCHEMA: u32 = 2;

/// The artifact's file name, as `TableInfo.roster.artifact` names it.
pub const ARTIFACT: &str = "craps-roster.json";

/// The whole roster of the Craps table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterArtifact {
    pub schema: u32,
    pub game: String,
    /// Where the roster comes from, so a reader can find the single source.
    pub source: String,
    pub table: TableRules,
    pub targets: Vec<RosterTarget>,
    /// How the targets a roll creates are named.
    pub templates: Vec<Template>,
    /// The My Numbers bundles, one per total, kept apart from the wagers (craps grill F2): a
    /// bundle is placed as one edit and is not a bet.
    pub bundles: Vec<Bundle>,
}

/// A derived target that places one chip on every spot that wins on a total
/// (`DemoTable::place_batch` over `craps::app::number_bets`). The spots for the phase are
/// the game state's `bundles`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bundle {
    /// `craps.total.<n>`.
    pub id: String,
    pub total: u8,
    pub label: String,
    pub explanation: String,
}

/// The prefix of a bundle target.
pub const BUNDLE_PREFIX: &str = "craps.total.";

/// The bundles, 2 through 12.
#[must_use]
pub fn bundles() -> Vec<Bundle> {
    (2..=12)
        .map(|total| Bundle {
            id: format!("{BUNDLE_PREFIX}{total}"),
            total,
            label: format!("Bet the {total}"),
            explanation: format!(
                "One chip on every spot that wins when a {total} rolls, placed as one edit (all or nothing; one Undo takes it back)"
            ),
        })
        .collect()
}

/// The total a bundle target names, if it is one.
#[must_use]
pub fn bundle(id: &str) -> Option<u8> {
    let total: u8 = id.strip_prefix(BUNDLE_PREFIX)?.parse().ok()?;
    ((2..=12).contains(&total) && id == format!("{BUNDLE_PREFIX}{total}")).then_some(total)
}

/// The table's stake rules, in cents of the local unit. Craps has no captured maximum over
/// a whole book, so there is no table limit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRules {
    /// The stake step and the minimum per target.
    pub stake_quantum: i64,
    /// The chip denominations in rail order.
    pub chips: Vec<i64>,
    /// Odds are capped at this multiple of their contract's base stake.
    pub odds_multiple: i64,
}

/// One base target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterTarget {
    /// The stable ID, such as `craps.pass` or `craps.hardway.6`.
    pub id: String,
    /// The wager-ledger family the economy prices it as.
    pub family: String,
    pub label: String,
    /// The profit ratio as the felt prints it, such as `7:6`.
    pub ratio: String,
    /// The per-target maximum stake in cents.
    pub limit: i64,
    /// Whether the wager can outlive a roll (line contracts, place, lay, hardways).
    pub multi_roll: bool,
    /// Whether it is a line contract (Pass, Don't Pass, Come, Don't Come).
    pub line: bool,
    /// The rule in words, for the tooltip and agents.
    pub explanation: String,
}

/// A derived-target template: `{point}` is a point number, `{ordinal}` the 2nd, 3rd … of
/// identical contracts on one number (by acceptance order), `{contract}` any contract ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    /// `contract` or `odds`.
    pub kind: String,
    pub pattern: String,
    /// The base target the template derives from.
    pub from: String,
    pub description: String,
}

fn template(kind: &str, pattern: &str, from: &str, description: &str) -> Template {
    Template {
        kind: kind.into(),
        pattern: pattern.into(),
        from: from.into(),
        description: description.into(),
    }
}

/// The derive-target templates, in the order a reader should try them.
#[must_use]
pub fn templates() -> Vec<Template> {
    let pass = Bet::Pass.target_id();
    let dont_pass = Bet::DontPass.target_id();
    let come = Bet::Come.target_id();
    let dont_come = Bet::DontCome.target_id();
    vec![
        template(
            "contract",
            &pass,
            &pass,
            "An established Pass Line keeps its ID; its point is the table's point",
        ),
        template(
            "contract",
            &dont_pass,
            &dont_pass,
            "An established Don't Pass keeps its ID; its point is the table's point",
        ),
        template(
            "contract",
            &format!("{come}.{{point}}"),
            &come,
            "A Come bet that travelled to {point}",
        ),
        template(
            "contract",
            &format!("{dont_come}.{{point}}"),
            &dont_come,
            "A Don't Come bet that travelled to {point}",
        ),
        template(
            "contract",
            &format!("{come}.{{point}}.{{ordinal}}"),
            &come,
            "A further Come contract on {point} (2, 3 …, by acceptance order)",
        ),
        template(
            "contract",
            &format!("{dont_come}.{{point}}.{{ordinal}}"),
            &dont_come,
            "A further Don't Come contract on {point} (2, 3 …, by acceptance order)",
        ),
        template(
            "odds",
            "{contract}.odds",
            "{contract}",
            "Take odds behind a light contract, lay odds behind a dark one, up to 1x its stake",
        ),
    ]
}

/// The artifact, generated from `Bet::all()`.
#[must_use]
pub fn artifact() -> RosterArtifact {
    RosterArtifact {
        schema: SCHEMA,
        game: "craps".into(),
        source: "craps_terminal::craps::demo::Bet::all".into(),
        table: TableRules {
            stake_quantum: STAKE_QUANTUM,
            chips: CHIPS.to_vec(),
            odds_multiple: 1,
        },
        targets: Bet::all()
            .into_iter()
            .map(|bet| RosterTarget {
                id: bet.target_id(),
                family: wager(bet).0.into(),
                label: bet.label(),
                ratio: bet.ratio_label(),
                limit: bet.limit(),
                multi_roll: bet.multi(),
                line: bet.line(),
                explanation: bet.explanation(),
            })
            .collect(),
        templates: templates(),
        bundles: bundles(),
    }
}

/// The base target with ID `id`, if the table offers it.
#[must_use]
pub fn bet(id: &str) -> Option<Bet> {
    Bet::all().into_iter().find(|bet| bet.target_id() == id)
}

/// The artifact as the checked-in JSON file holds it: pretty-printed, newline-terminated.
///
/// # Errors
/// Serialization failed, which a roster of plain strings and integers cannot cause.
pub fn artifact_json() -> Result<String, serde_json::Error> {
    let mut json = serde_json::to_string_pretty(&artifact())?;
    json.push('\n');
    Ok(json)
}
