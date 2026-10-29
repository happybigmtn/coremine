//! The research roster and exact laws, embedded at compile time.
//!
//! Sources: `research/economics/wager-ledger.json` (the enabled wager roster),
//! `research/economics/model/inputs/wager-params-v2.json` (exact per-wager laws; the par
//! sheets of ECONOMY §4 are generated from it), `research/economics/models/mega_ball.json`
//! (capped single-card Mega Ball edges) and
//! `research/economics/models/lightning_blackjack_v2.json` (the Lightning Blackjack carry
//! model). Each law row keeps the digest of its source JSON, so any changed weight changes
//! every quote that uses it.
use crate::economy::{
    hash::Digest,
    quote::{
        carry::CarryModel,
        types::{GameId, RoundCap, Target},
    },
    ratio::{Ratio, RatioError},
    units::Cents,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const LEDGER_JSON: &str = include_str!("../../../research/economics/wager-ledger.json");
const PARAMS_JSON: &str =
    include_str!("../../../research/economics/model/inputs/wager-params-v2.json");
const MEGA_BALL_JSON: &str = include_str!("../../../research/economics/models/mega_ball.json");
const LIGHTNING_BLACKJACK_JSON: &str =
    include_str!("../../../research/economics/models/lightning_blackjack_v2.json");

/// Families for odds attached to an established line contract (ledger
/// `additional_state_coverage.craps.attached_odds`), with the point as the instance.
pub const CRAPS_TAKE_ODDS: &str = "TakeOdds";
pub const CRAPS_LAY_ODDS: &str = "LayOdds";

/// The JSON texts a registry is built from.
#[derive(Clone, Copy, Debug)]
pub struct Sources<'a> {
    pub ledger: &'a str,
    pub params: &'a str,
    pub mega_ball: &'a str,
    pub lightning_blackjack: &'a str,
}

impl Sources<'static> {
    pub const EMBEDDED: Self = Self {
        ledger: LEDGER_JSON,
        params: PARAMS_JSON,
        mega_ball: MEGA_BALL_JSON,
        lightning_blackjack: LIGHTNING_BLACKJACK_JSON,
    };
}

/// A registry source failed to parse or is missing a required field.
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("registry JSON is malformed: {0}")]
    Json(#[from] serde_json::Error),
    #[error("registry field {field} is missing or malformed in {context}")]
    Field {
        context: String,
        field: &'static str,
    },
    #[error("registry value in {context} is not an exact rational: {source}")]
    Ratio { context: String, source: RatioError },
    #[error("ledger game {0:?} is not one of the eleven games")]
    UnknownGame(String),
    #[error("duplicate law row {0:?}")]
    DuplicateRow(String),
}

/// One exact per-unit law from `wager-params-v2.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LawRow {
    pub id: String,
    /// Correlation group: the draw this wager resolves on.
    pub group: String,
    /// `(probability, gross return per unit of principal)`; empty when the row has no exact law.
    pub outcomes: Vec<(Ratio, Ratio)>,
    pub fee_unit: Ratio,
    pub max_profit_multiple: Option<Ratio>,
    /// Largest per-unit profit a profit round cap applies to, before principal returned and
    /// fees (512 for the boosted mains, 1,310,720 for the Tie, 576 for the Pairs).
    pub capped_profit_multiple: Option<Ratio>,
    /// The §4 edge per unit of principal: `edge_exact` where the row states it, otherwise
    /// the decimal estimate of a policy-estimate row (the Blackjack main, Lightning
    /// Blackjack), read exactly as written. Admission uses it as the mean of an unpriced book
    /// (ECONOMY §3.4 "Books without an exact per-draw law"); it never sets C.
    pub edge: Option<Ratio>,
    pub round_cap: Option<RoundCap>,
    pub digest: Digest,
}

/// One enabled wager ID: game, family and instance.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RosterEntry {
    pub game: GameId,
    pub family: String,
    pub target: Target,
}

/// Roster, law rows and capped Mega Ball edges.
#[derive(Clone, Debug)]
pub struct Registry {
    rows: BTreeMap<String, LawRow>,
    roster: Vec<RosterEntry>,
    enabled: BTreeSet<(GameId, String, Target)>,
    mega_capped: BTreeMap<i64, Ratio>,
    mega_digest: Digest,
    lightning_carry: CarryModel,
}

fn field<'v>(
    value: &'v Value,
    name: &'static str,
    context: &str,
) -> Result<&'v Value, RegistryError> {
    value.get(name).ok_or_else(|| RegistryError::Field {
        context: context.to_owned(),
        field: name,
    })
}

fn text<'v>(value: &'v Value, name: &'static str, context: &str) -> Result<&'v str, RegistryError> {
    field(value, name, context)?
        .as_str()
        .ok_or_else(|| RegistryError::Field {
            context: context.to_owned(),
            field: name,
        })
}

fn ratio_of(value: &Value, context: &str) -> Result<Ratio, RegistryError> {
    let raw = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => {
            return Err(RegistryError::Field {
                context: context.to_owned(),
                field: "rational",
            })
        }
    };
    raw.parse().map_err(|source| RegistryError::Ratio {
        context: context.to_owned(),
        source,
    })
}

fn optional_ratio(value: Option<&Value>, context: &str) -> Result<Option<Ratio>, RegistryError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(v) => ratio_of(v, context).map(Some),
    }
}

fn parse_outcomes(
    row: &Value,
    fee_unit: Ratio,
    id: &str,
) -> Result<Vec<(Ratio, Ratio)>, RegistryError> {
    let Some(Value::Array(points)) = row.get("outcome_distribution_exact") else {
        return Ok(Vec::new());
    };
    let error = |source| RegistryError::Ratio {
        context: id.to_owned(),
        source,
    };
    let base = Ratio::ONE.checked_add(fee_unit).map_err(error)?;
    points
        .iter()
        .map(|point| {
            let pair =
                point
                    .as_array()
                    .filter(|p| p.len() == 2)
                    .ok_or_else(|| RegistryError::Field {
                        context: id.to_owned(),
                        field: "outcome_distribution_exact",
                    })?;
            let probability = ratio_of(&pair[0], id)?;
            let net = ratio_of(&pair[1], id)?;
            Ok((probability, net.checked_add(base).map_err(error)?))
        })
        .collect()
}

fn parse_cap(row: &Value, id: &str) -> Result<Option<RoundCap>, RegistryError> {
    let Some(cap) = row.get("round_cap") else {
        return Ok(None);
    };
    let malformed = || RegistryError::Field {
        context: id.to_owned(),
        field: "round_cap",
    };
    let chips = field(cap, "chip", id)?.as_i64().ok_or_else(malformed)?;
    let cents = Cents(chips.checked_mul(100).ok_or_else(malformed)?);
    match text(cap, "kind", id)? {
        "profit" => Ok(Some(RoundCap::Profit { cents })),
        "return" => Ok(Some(RoundCap::Return { cents })),
        _ => Err(malformed()),
    }
}

fn parse_row(row: &Value) -> Result<LawRow, RegistryError> {
    let id = text(row, "wager_id", "wager-params row")?.to_owned();
    let fee_unit = ratio_of(field(row, "fee_per_unit", &id)?, &id)?;
    Ok(LawRow {
        group: text(row, "correlation_group", &id)?.to_owned(),
        outcomes: parse_outcomes(row, fee_unit, &id)?,
        max_profit_multiple: optional_ratio(row.get("max_profit_multiple"), &id)?,
        capped_profit_multiple: optional_ratio(row.get("capped_profit_multiple"), &id)?,
        edge: match optional_ratio(row.get("edge_exact"), &id)? {
            Some(exact) => Some(exact),
            None => optional_ratio(row.get("edge"), &id)?,
        },
        round_cap: parse_cap(row, &id)?,
        digest: Digest::of_json(row)?,
        fee_unit,
        id,
    })
}

fn parse_rows(params: &Value) -> Result<BTreeMap<String, LawRow>, RegistryError> {
    let wagers = field(params, "wagers", "wager-params")?
        .as_array()
        .ok_or_else(|| RegistryError::Field {
            context: "wager-params".into(),
            field: "wagers",
        })?;
    let mut rows = BTreeMap::new();
    for row in wagers {
        let row = parse_row(row)?;
        if rows.contains_key(&row.id) {
            return Err(RegistryError::DuplicateRow(row.id));
        }
        rows.insert(row.id.clone(), row);
    }
    Ok(rows)
}

fn parse_family(family: &Value) -> Result<Vec<RosterEntry>, RegistryError> {
    let game_name = text(family, "game_id", "ledger family")?;
    let game = GameId::from_ledger_name(game_name)
        .ok_or_else(|| RegistryError::UnknownGame(game_name.to_owned()))?;
    let name = text(family, "native_family", game_name)?;
    let instances = field(family, "instances", name)?
        .as_array()
        .ok_or_else(|| RegistryError::Field {
            context: name.to_owned(),
            field: "instances",
        })?;
    instances
        .iter()
        .map(|instance| {
            let target = Target::from_ledger(instance).ok_or_else(|| RegistryError::Field {
                context: format!("{game_name} {name}"),
                field: "instances",
            })?;
            Ok(RosterEntry {
                game,
                family: name.to_owned(),
                target,
            })
        })
        .collect()
}

fn craps_odds_roster(ledger: &Value) -> Result<Vec<RosterEntry>, RegistryError> {
    let craps = field(
        field(ledger, "additional_state_coverage", "ledger")?,
        "craps",
        "ledger",
    )?;
    let points = field(
        field(craps, "line_contract_points", "craps")?,
        "points",
        "craps",
    )?;
    let kinds = field(craps, "attached_odds", "craps")?;
    let malformed = || RegistryError::Field {
        context: "craps".into(),
        field: "attached_odds",
    };
    let mut roster = Vec::new();
    for kind in kinds.as_array().ok_or_else(malformed)? {
        let family = match kind.as_str() {
            Some("take") => CRAPS_TAKE_ODDS,
            Some("lay") => CRAPS_LAY_ODDS,
            _ => return Err(malformed()),
        };
        for point in points.as_array().ok_or_else(malformed)? {
            roster.push(RosterEntry {
                game: GameId::Craps,
                family: family.to_owned(),
                target: Target::from_ledger(point).ok_or_else(malformed)?,
            });
        }
    }
    Ok(roster)
}

fn parse_roster(ledger: &Value) -> Result<Vec<RosterEntry>, RegistryError> {
    let families = field(ledger, "families", "ledger")?
        .as_array()
        .ok_or_else(|| RegistryError::Field {
            context: "ledger".into(),
            field: "families",
        })?;
    let mut roster = Vec::new();
    for family in families {
        roster.extend(parse_family(family)?);
    }
    roster.extend(craps_odds_roster(ledger)?);
    Ok(roster)
}

fn parse_mega(mega: &Value) -> Result<BTreeMap<i64, Ratio>, RegistryError> {
    let table = field(mega, "per_stake_single_card", "mega_ball")?
        .as_object()
        .ok_or_else(|| RegistryError::Field {
            context: "mega_ball".into(),
            field: "per_stake_single_card",
        })?;
    let mut out = BTreeMap::new();
    for (stake, entry) in table {
        let context = format!("mega_ball stake {stake}");
        let cents: i64 = stake.parse().map_err(|_| RegistryError::Field {
            context: context.clone(),
            field: "stake",
        })?;
        let edge = ratio_of(
            field(field(entry, "edge", &context)?, "exact", &context)?,
            &context,
        )?;
        out.insert(cents, edge);
    }
    Ok(out)
}

impl Registry {
    /// The registry compiled into the binary.
    ///
    /// # Errors
    ///
    /// Fails when the compiled-in JSON is malformed.
    pub fn embedded() -> Result<Self, RegistryError> {
        Self::from_sources(Sources::EMBEDDED)
    }

    /// Builds a registry from JSON texts (tests use this to perturb a weight).
    ///
    /// # Errors
    ///
    /// Fails when a source is malformed, a row is duplicated or a value is not an exact rational.
    pub fn from_sources(sources: Sources<'_>) -> Result<Self, RegistryError> {
        let ledger: Value = serde_json::from_str(sources.ledger)?;
        let params: Value = serde_json::from_str(sources.params)?;
        let mega: Value = serde_json::from_str(sources.mega_ball)?;
        let lightning: Value = serde_json::from_str(sources.lightning_blackjack)?;
        let roster = parse_roster(&ledger)?;
        let enabled = roster
            .iter()
            .map(|e| (e.game, e.family.clone(), e.target))
            .collect();
        Ok(Self {
            rows: parse_rows(&params)?,
            roster,
            enabled,
            mega_capped: parse_mega(&mega)?,
            mega_digest: Digest::of_json(&mega)?,
            lightning_carry: CarryModel::parse(&lightning)?,
        })
    }

    #[must_use]
    pub fn row(&self, id: &str) -> Option<&LawRow> {
        self.rows.get(id)
    }

    pub fn rows(&self) -> impl Iterator<Item = &LawRow> {
        self.rows.values()
    }

    /// Every enabled wager ID: ledger families × instances, plus attached Craps odds.
    #[must_use]
    pub fn roster(&self) -> &[RosterEntry] {
        &self.roster
    }

    /// True when the wager ID is on the roster.
    #[must_use]
    pub fn is_enabled(&self, game: GameId, family: &str, target: Target) -> bool {
        self.enabled.contains(&(game, family.to_owned(), target))
    }

    /// Exact capped single-card Mega Ball edge at a tabulated price.
    #[must_use]
    pub fn mega_capped_edge(&self, price: Cents) -> Option<Ratio> {
        self.mega_capped.get(&price.0).copied()
    }

    #[must_use]
    pub fn mega_digest(&self) -> Digest {
        self.mega_digest
    }

    /// The Lightning Blackjack carry model (h(m) and the per-carry round laws).
    #[must_use]
    pub fn lightning_carry(&self) -> &CarryModel {
        &self.lightning_carry
    }
}
