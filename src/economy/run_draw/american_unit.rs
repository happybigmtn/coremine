//! Explicit atomic-unit American contract; legacy sampler bytes stay unchanged.
use super::{identity, DemoSeed, DrawError, DrawPlan, NativeInputs};
use crate::{
    american_roulette::{economy::wager, rules::Bet},
    economy::{
        adapter::TargetLimits,
        quote::{
            types::{GameId, QuoteRequest, TableState},
            validate::{InvalidBook, ValidateBook},
        },
        units::{AtomicPerChip, Cents},
    },
};
use sha2::{Digest, Sha256};

pub(super) const SCHEMA: u16 = 2;
const ALGORITHM: &str = "fresh-native-american-atomic-sha256-json-v2";
const MODEL: &str = "american-native-atomic-v2";
const DOMAIN: &str = "edge-american-atomic-plan-v2";

fn fingerprint() -> Result<[u8; 32], DrawError> {
    let mut hash = Sha256::new();
    hash.update(DOMAIN.as_bytes());
    hash.update(identity::fingerprint(GameId::AmericanRoulette)?);
    hash.update(include_bytes!("american_unit.rs"));
    Ok(hash.finalize().into())
}

fn binding(plan: &DrawPlan) -> Result<[u8; 32], DrawError> {
    let bytes = serde_json::to_vec(&(
        DOMAIN,
        plan.schema,
        &plan.algorithm,
        &plan.model,
        plan.fingerprint,
        plan.atomic_per_chip,
        &plan.request,
        plan.seed,
        &plan.inputs,
    ))?;
    Ok(Sha256::digest(bytes).into())
}

fn amount(chips: i64, unit: AtomicPerChip) -> Result<Cents, DrawError> {
    i64::try_from(i128::from(chips) * i128::from(unit.get()))
        .map(Cents)
        .map_err(|_| DrawError::Overflow)
}

fn book(request: &QuoteRequest, unit: AtomicPerChip) -> Result<(), DrawError> {
    if request.game != GameId::AmericanRoulette {
        return Err(DrawError::Unsupported(request.game));
    }
    if request.table != TableState::Stateless {
        return Err(DrawError::Table);
    }
    if request.legs.is_empty() {
        return Err(InvalidBook::Rule("a native demo requires a nonempty book".into()).into());
    }
    let divisor = gcd(unit.get(), 10);
    let quantum = i64::try_from(unit.get() / divisor).map_err(|_| DrawError::Overflow)?;
    TargetLimits {
        game: GameId::AmericanRoulette,
        quantum: Cents(quantum),
        table_limit: amount(250_000, unit)?,
        limit_of: |family: &str, target| {
            Bet::roster()
                .into_iter()
                .find(|bet| wager(*bet) == (family, target))
                .and_then(|bet| amount(bet.limit() / 100, unit).ok())
        },
    }
    .validate_book(request)?;
    Ok(())
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

pub(super) fn prepare(
    request: &QuoteRequest,
    seed: DemoSeed,
    unit: AtomicPerChip,
) -> Result<DrawPlan, DrawError> {
    book(request, unit)?;
    let mut plan = DrawPlan {
        schema: SCHEMA,
        algorithm: ALGORITHM.into(),
        model: MODEL.into(),
        fingerprint: fingerprint()?,
        request: request.clone(),
        seed,
        inputs: NativeInputs::FreshIndependent,
        binding: [0; 32],
        atomic_per_chip: Some(unit),
    };
    plan.binding = binding(&plan)?;
    Ok(plan)
}

pub(super) fn validate(plan: &DrawPlan, expected: &QuoteRequest) -> Result<(), DrawError> {
    let unit = plan.atomic_per_chip.ok_or(DrawError::Schema)?;
    if plan.algorithm != ALGORITHM {
        return Err(DrawError::Algorithm);
    }
    if plan.model != MODEL {
        return Err(DrawError::Model);
    }
    if plan.fingerprint != fingerprint()? {
        return Err(DrawError::Fingerprint);
    }
    if &plan.request != expected {
        return Err(DrawError::Request);
    }
    if plan.inputs != NativeInputs::FreshIndependent {
        return Err(DrawError::Context);
    }
    book(&plan.request, unit)?;
    if plan.binding != binding(plan)? {
        return Err(DrawError::Binding);
    }
    Ok(())
}
