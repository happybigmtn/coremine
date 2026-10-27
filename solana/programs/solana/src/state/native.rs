use crate::Verification;
use anchor_lang::prelude::*;

#[derive(SchemaRead, SchemaWrite, Clone, IdlType)]
pub struct CurrencyParameters {
    pub identity: [u8; 32],
    pub genesis: [u8; 32],
    pub name: [u8; 64],
    pub symbol: [u8; 16],
    pub modulus: [u8; 256],
    pub decimals: u8,
    pub epoch_budget: u64,
    pub era_length: u64,
    pub squarings: u64,
    pub work_window: u64,
    pub proof_window: u64,
    pub earliest_start: u64,
    pub airdrop_ceiling: u64,
}

#[account]
pub struct NativeCurrency {
    pub founder: Address,
    pub identity: [u8; 32],
    pub genesis: [u8; 32],
    pub mint: Address,
    pub supply: Address,
    pub name: [u8; 64],
    pub symbol: [u8; 16],
    pub modulus: [u8; 256],
    pub epoch_budget: u64,
    pub era_length: u64,
    pub squarings: u64,
    pub work_window: u64,
    pub proof_window: u64,
    pub earliest_start: u64,
    pub airdrop_ceiling: u64,
    pub mined_lifetime: u64,
    pub mined_total: u64,
    pub latest_epoch: u64,
    pub seeded_count: u64,
    pub last_seeded_epoch: u64,
    pub bump: u8,
    pub decimals: u8,
    pub padding: [u8; 6],
}

#[account]
pub struct NativeEpoch {
    pub currency: Address,
    pub number: u64,
    pub start_slot: u64,
    pub start_time: u64,
    pub commit_deadline: u64,
    pub proof_deadline: u64,
    pub budget: u64,
    pub count: u64,
    pub collected_count: u64,
    pub rent_recipient: Address,
    pub seed: [u8; 32],
    pub digest: [u8; 32],
    pub previous_seed: [u8; 32],
    pub previous_digest: [u8; 32],
    pub bump: u8,
    pub padding: [u8; 7],
}

#[account]
pub struct NativeCommitment {
    pub currency: Address,
    pub epoch: Address,
    pub value: [u8; 32],
    pub registered: u64,
    pub expires: u64,
    pub rent_recipient: Address,
    pub bump: u8,
    pub padding: [u8; 7],
}

/// A recipient's authorization of one fee-paying helper key (see `instructions::helper`).
#[account]
pub struct NativeHelper {
    pub currency: Address,
    pub recipient: Address,
    pub helper: Address,
    pub expires: u64,
    pub max_claims: u64,
    pub used: u64,
    pub bump: u8,
    pub padding: [u8; 7],
}

#[account]
pub struct NativeVerification {
    pub core: Verification,
    pub currency: Address,
    pub epoch: Address,
    pub recipient: Address,
    pub seed: [u8; 32],
    pub number: u64,
    pub expires: u64,
    pub sequence: u64,
    pub rent_recipient: Address,
    pub hint: u16,
    pub bump: u8,
    pub padding: [u8; 5],
}

#[account]
pub struct NativeClaim {
    pub currency: Address,
    pub epoch: Address,
    pub recipient: Address,
    pub rent_recipient: Address,
    pub expires: u64,
    pub admitted: u64,
    pub collected: u64,
    pub bump: u8,
    pub padding: [u8; 7],
}

// Additive sidecar; existing NativeClaim/verification/currency layouts are unchanged.
#[account]
pub struct NativeTip {
    pub currency: Address,
    pub epoch: Address,
    pub claim: Address,
    pub recipient: Address,
    pub paid_to: Address,
    pub rent_recipient: Address,
    pub tip: u64,
    pub expires: u64,
    pub settled: u64,
    pub bump: u8,
    pub padding: [u8; 7],
}

// Transaction-local consent: successful admission consumes/closes it. There is
// no standalone close/reuse API and no change to any existing account layout.
#[account]
pub struct NativePdaTipConsent {
    pub binding: [u8; 32],
    pub recipient: Address,
    pub rent_recipient: Address,
    pub controller: Address,
    pub slot: u64,
    pub timestamp: u64,
    pub instruction_index: u16,
    pub bump: u8,
    pub padding: [u8; 5],
}

/// Immutable runtime recipient authorization. This never grants admission/mint.
#[account]
pub struct NativePdaWorkConsent {
    pub currency: Address,
    pub epoch: Address,
    pub recipient: Address,
    pub controller: Address,
    pub rent_recipient: Address,
    pub authorization: [u8; 32],
    pub seed: [u8; 32],
    pub number: u64,
    pub proof_deadline: u64,
    pub created_slot: u64,
    pub created_time: u64,
    pub bump: u8,
    pub padding: [u8; 7],
}

/// Root records occupy a distinct namespace/kind from direct commitments.
#[account]
pub struct NativeRoot {
    pub currency: Address,
    pub epoch: Address,
    pub value: [u8;32],
    pub registered: u64,
    pub expires: u64,
    pub rent_recipient: Address,
    pub bump: u8,
    pub padding: [u8;7],
}

/// Ordered, full-depth membership transport bound to actual verified work.
#[account]
pub struct NativeRootPath {
    pub currency: Address,
    pub epoch: Address,
    pub verification: Address,
    pub recipient: Address,
    pub authority: Address,
    pub root: Address,
    pub root_value: [u8;32],
    pub commitment: [u8;32],
    pub binding: [u8;32],
    pub path_hash: [u8;32],
    pub siblings: [[u8;32];24],
    pub position: u64,
    pub length: u64,
    pub cursor: u64,
    pub tip: u64,
    pub payee: Address,
    pub expires: u64,
    pub ready: u8,
    pub payee_present: u8,
    pub bump: u8,
    pub padding: [u8;5],
}
