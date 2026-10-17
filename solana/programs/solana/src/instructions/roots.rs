//! Ordered mining-commitment trees. Record/admission wiring remains separate
//! from the unchanged work-proof predicate and recipient claim registry.
use crate::MiningError;
use anchor_lang::prelude::*;

pub const NATIVE_MAX_COMMITMENT_PATH: usize = 24;
// Proposed native packet bound; real signed maximum-size measurements are
// required before this new unpublished source can be accepted.
pub const NATIVE_MAX_PUBLISHED_LEAVES: usize = 16;

pub fn commitment_leaf(commitment: &[u8; 32]) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[&[0], commitment]).to_bytes()
}
fn inner(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[&[1], left, right]).to_bytes()
}

/// Position bits encode order; sibling hashes are never sorted by value.
/// Empty paths accept position zero and preserve single-leaf roots.
pub fn commitment_root_from_path(
    commitment: &[u8; 32],
    position: u64,
    path: &[[u8; 32]],
) -> Result<[u8; 32]> {
    require!(
        path.len() <= NATIVE_MAX_COMMITMENT_PATH && position >> path.len() == 0,
        MiningError::InvalidProof
    );
    let mut node = commitment_leaf(commitment);
    for (level, sibling) in path.iter().enumerate() {
        node = if (position >> level) & 1 == 0 {
            inner(&node, sibling)
        } else {
            inner(sibling, &node)
        };
    }
    Ok(node)
}

/// Published leaves preserve input order and duplicate commitments. Padding is
/// the literal zero node, never a hashed zero commitment or a carried-up leaf.
pub fn published_commitment_root(commitments: &[[u8; 32]]) -> Result<[u8; 32]> {
    require!(
        !commitments.is_empty() && commitments.len() <= NATIVE_MAX_PUBLISHED_LEAVES,
        MiningError::InvalidLength
    );
    let mut row: Vec<[u8; 32]> = commitments.iter().map(commitment_leaf).collect();
    row.resize(row.len().next_power_of_two(), [0; 32]);
    while row.len() > 1 {
        row = row.chunks_exact(2).map(|pair| inner(&pair[0], &pair[1])).collect();
    }
    Ok(row[0])
}
