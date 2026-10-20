//! The retained feasibility harness's adapter over the shared verifier: it binds
//! a payload to its published EVM context, then runs the verifier's steps.
use crate::{
    verifier::{self, layout, layout::published},
    MiningError, Verification,
};
use anchor_lang::prelude::*;
use crypto_bigint::U2048;
use verifier::word;

pub use verifier::primality_slice;

/// One harness step: the first authenticates the staged transcript, the
/// operands and the published context; each later one advances the verifier.
pub fn step(state: &mut Verification) -> Result<()> {
    require!(state.verified == 0, MiningError::AlreadyVerified);
    require!(
        state.length == state.data.len() as u64,
        MiningError::InvalidLength
    );
    if state.phase == verifier::phase::BIND {
        let actual = transcript(&state.data);
        require!(actual == state.transcript, MiningError::InvalidOperand);
        verifier::check_operands(state)?;
        validate_domain(&state.data)?;
        // Domain reconstruction and its RSA square have their own bounded stage.
        verifier::start(state);
        return Ok(());
    }
    verifier::advance(state)
}

/// Bind immutable staged bytes to this exact verifier deployment as well as the
/// original chain/deployment/epoch/recipient context inside the payload.
pub fn transcript(data: &[u8]) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[b"Coremine-feasibility-v1", crate::ID.as_ref(), data]).to_bytes()
}


#[inline(never)]
fn validate_domain(data: &[u8]) -> Result<()> {
    require!(data[published::PADDING] == [0u8; 6], MiningError::InvalidOperand);
    let chain = u64::from_le_bytes(data[published::CHAIN].try_into().unwrap());
    let epoch = u64::from_le_bytes(data[published::EPOCH].try_into().unwrap());
    let work = verifier::squarings(data);
    require!(chain > 0 && epoch > 0, MiningError::InvalidOperand);
    let mut modulus = data[layout::MODULUS].to_vec();
    modulus.reverse();
    let modulus_id = solana_keccak_hasher::hash(&modulus);
    let h = solana_keccak_hasher::hashv(&[
        b"PERP-base",
        &word(chain),
        &data[published::DEPLOYMENT],
        modulus_id.as_ref(),
        &word(epoch),
        &data[published::SEED],
        &word(work),
        &data[published::RECIPIENT],
    ]);
    let base = verifier::base_from_hash(&data[layout::MODULUS], h.as_ref())?;
    require!(
        base > U2048::ONE && base == U2048::from_le_slice(&data[layout::BASE]),
        MiningError::InvalidOperand
    );
    let mut g = data[layout::BASE].to_vec();
    g.reverse();
    let mut y = data[layout::RESULT].to_vec();
    y.reverse();
    let hint = u16::from_le_bytes(data[published::HINT].try_into().unwrap()).to_be_bytes();
    let mut candidate = solana_keccak_hasher::hashv(&[
        b"PERP-prime",
        &word(chain),
        &data[published::DEPLOYMENT],
        modulus_id.as_ref(),
        &word(epoch),
        &data[published::SEED],
        &word(work),
        &data[published::RECIPIENT],
        &g,
        &y,
        &hint,
    ])
    .to_bytes();
    candidate[0] |= 128;
    candidate[31] |= 3;
    candidate.reverse();
    require!(candidate == data[layout::PRIME], MiningError::InvalidPrime);
    Ok(())
}

