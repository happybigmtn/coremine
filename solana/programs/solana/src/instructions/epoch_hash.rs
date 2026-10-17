use crate::MiningError;
use anchor_lang::prelude::*;

pub(crate) enum StartingHash {
    Pending,
    Available([u8; 32]),
    Expired,
    Unavailable,
}

/// SlotHashes retains produced blocks, so elapsed slots alone cannot prove expiry.
pub(crate) fn starting_hash(
    slot_hashes: &UncheckedAccount,
    start_slot: u64,
    current_slot: u64,
) -> Result<StartingHash> {
    if current_slot <= start_slot {
        return Ok(StartingHash::Pending);
    }
    let bytes = slot_hashes.account().try_borrow()?;
    require!(bytes.len() >= 8, MiningError::SeedUnavailable);
    let count = usize::try_from(u64::from_le_bytes(
        bytes[..8]
            .try_into()
            .map_err(|_| MiningError::SeedUnavailable)?,
    ))
    .map_err(|_| MiningError::SeedUnavailable)?;
    let length = count
        .checked_mul(40)
        .and_then(|size| size.checked_add(8))
        .ok_or(MiningError::SeedUnavailable)?;
    require!(
        count <= 512 && bytes.len() >= length,
        MiningError::SeedUnavailable
    );
    let mut oldest = u64::MAX;
    for entry in bytes[8..length].chunks_exact(40) {
        let slot = u64::from_le_bytes(
            entry[..8]
                .try_into()
                .map_err(|_| MiningError::SeedUnavailable)?,
        );
        oldest = oldest.min(slot);
        if slot == start_slot {
            let mut hash = [0u8; 32];
            hash.copy_from_slice(&entry[8..40]);
            return Ok(if hash == [0; 32] {
                StartingHash::Unavailable
            } else {
                StartingHash::Available(hash)
            });
        }
    }
    Ok(if count > 0 && oldest > start_slot {
        StartingHash::Expired
    } else {
        StartingHash::Unavailable
    })
}
