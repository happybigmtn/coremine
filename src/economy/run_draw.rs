//! Recoverable fresh native demonstrations, with caller-chosen seeds.
//!
//! This is pure data and deterministic payout resolution, not entropy, authentication,
//! admission or a financial receipt. Each plan starts a new native RNG: it deliberately
//! changes the old mutable table sequence. No live table or session RNG is read or advanced.
use crate::economy::{
    quote::types::QuoteRequest,
    units::{AtomicPerChip, Cents},
};
use serde::{Deserialize, Serialize};

#[path = "run_draw/american_unit.rs"]
mod american_unit;
#[path = "run_draw/identity.rs"]
mod identity;
#[path = "run_draw/native.rs"]
mod native;
#[path = "run_draw/validate.rs"]
mod validate;

const SCHEMA: u16 = 1;
const ALGORITHM: &str = "fresh-native-demo-sha256-json-v1";

/// An externally chosen demonstration seed, with no fairness or authority claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemoSeed(u64);

impl DemoSeed {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// All external native draw context. Card order is purchase order, not a generated default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NativeInputs {
    FreshIndependent,
    MegaCards(Vec<crate::mega_ball::rules::Card>),
}

/// A versioned immutable input contract. Deserialization grants no authority: resolve
/// revalidates every field, current source fingerprint, request, context and binding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawPlan {
    schema: u16,
    algorithm: String,
    model: String,
    fingerprint: [u8; 32],
    request: QuoteRequest,
    seed: DemoSeed,
    inputs: NativeInputs,
    binding: [u8; 32],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    atomic_per_chip: Option<AtomicPerChip>,
}

/// A real native engine round, preserving joint modifiers, chains and card layouts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum NativeRound {
    American(crate::american_roulette::rules::Round),
    Xxxtreme(crate::xxxtreme_lightning_roulette::rules::Round),
    Dream(crate::dream_catcher::rules::Round),
    Mega(crate::mega_ball::rules::Round),
}

/// Deterministic native result; this value is not a settlement authorization or receipt.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResolvedDraw {
    round: NativeRound,
    gross: Cents,
}

impl ResolvedDraw {
    #[must_use]
    pub const fn round(&self) -> &NativeRound {
        &self.round
    }

    #[must_use]
    pub const fn gross(&self) -> Cents {
        self.gross
    }
}

/// An explicit refusal to resolve a different or invalid contract.
#[derive(Debug, thiserror::Error)]
pub enum DrawError {
    #[error("unsupported native demo game: {0}")]
    Unsupported(crate::economy::quote::types::GameId),
    #[error("native demos require a fresh stateless table")]
    Table,
    #[error("native context does not match the game")]
    Context,
    #[error("expected request differs from the immutable plan")]
    Request,
    #[error("unsupported draw schema")]
    Schema,
    #[error("unsupported draw algorithm")]
    Algorithm,
    #[error("native model differs")]
    Model,
    #[error("native source fingerprint differs")]
    Fingerprint,
    #[error("unsupported native demo platform (requires x86_64 little-endian 64-bit)")]
    UnsupportedPlatform,
    #[error("native demo sampler dependency identity differs")]
    Dependencies,
    #[error("draw plan binding differs")]
    Binding,
    #[error(transparent)]
    Invalid(#[from] crate::economy::quote::validate::InvalidBook),
    #[error("invalid native round: {0}")]
    Native(String),
    #[error("native payout overflows cents")]
    Overflow,
    #[error(transparent)]
    Encoding(#[from] serde_json::Error),
}

impl DrawPlan {
    /// Freeze inputs without sampling, advancing a generator or changing any ledger.
    ///
    /// # Errors
    /// Refuses unsupported games, non-fresh tables, invalid books or mismatched context.
    pub fn prepare(
        request: &QuoteRequest,
        seed: DemoSeed,
        inputs: NativeInputs,
    ) -> Result<Self, DrawError> {
        validate::book(request, &inputs)?;
        let mut plan = Self {
            schema: SCHEMA,
            algorithm: ALGORITHM.into(),
            model: validate::model(request.game)?.into(),
            fingerprint: identity::fingerprint(request.game)?,
            request: request.clone(),
            seed,
            inputs,
            binding: [0; 32],
            atomic_per_chip: None,
        };
        plan.binding = validate::binding(&plan)?;
        Ok(plan)
    }

    /// Validate immutable inputs without sampling or advancing any native engine.
    ///
    /// # Errors
    /// Refuses incompatible versions/dependencies or changed request/context/binding.
    pub fn validate(&self, expected: &QuoteRequest) -> Result<(), DrawError> {
        match self.schema {
            SCHEMA => validate::plan(self, expected),
            american_unit::SCHEMA => american_unit::validate(self, expected),
            _ => Err(DrawError::Schema),
        }
    }

    /// Freezes a fresh American draw with an explicit atomic denomination.
    /// # Errors
    /// Unsupported game/context, invalid unit-aware book or incompatible sampler.
    pub fn prepare_american_on_unit(
        request: &QuoteRequest,
        seed: DemoSeed,
        unit: AtomicPerChip,
    ) -> Result<Self, DrawError> {
        american_unit::prepare(request, seed, unit)
    }

    /// Returns the denomination only after validating the complete stored contract.
    /// # Errors
    /// Any incompatible version, identity, book or binding.
    pub fn atomic_per_chip(&self) -> Result<AtomicPerChip, DrawError> {
        self.validate(&self.request)?;
        Ok(self.atomic_per_chip.unwrap_or(AtomicPerChip::CENTS))
    }

    /// Revalidate the complete contract and resolve using a new native engine instance.
    ///
    /// # Errors
    /// Refuses any changed version, source, model, request, context, binding or invalid book.
    pub fn resolve(&self, expected: &QuoteRequest) -> Result<ResolvedDraw, DrawError> {
        self.validate(expected)?;
        native::resolve(self)
    }

    #[must_use]
    pub const fn request(&self) -> &QuoteRequest {
        &self.request
    }

    #[must_use]
    pub const fn seed(&self) -> DemoSeed {
        self.seed
    }

    #[must_use]
    pub const fn inputs(&self) -> &NativeInputs {
        &self.inputs
    }

    #[must_use]
    pub const fn digest(&self) -> [u8; 32] {
        self.binding
    }
}
