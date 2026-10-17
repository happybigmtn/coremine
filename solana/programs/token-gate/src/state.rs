use anchor_lang::prelude::*;

#[derive(SchemaRead, SchemaWrite, Clone, IdlType)]
pub struct SupplySchedule {
    pub epoch_budget: u64,
    pub work_window: u64,
    pub era_length: u64,
    pub earliest_start: u64,
    pub airdrop_ceiling: u64,
    pub decimals: u8,
}

#[account]
pub struct NativeSupply {
    pub currency: Address,
    pub mint: Address,
    pub epoch_budget: u64,
    pub work_window: u64,
    pub era_length: u64,
    pub earliest_start: u64,
    pub airdrop_ceiling: u64,
    pub mined_lifetime: u64,
    pub mined_total: u64,
    pub decimals: u8,
    pub bump: u8,
    pub padding: [u8; 6],
}

// Separate account types preserve every existing NativeSupply byte and discriminator.
#[account]
pub struct NativeAirdropV3 {
    pub currency: Address,
    pub supply: Address,
    pub mint: Address,
    pub genesis: [u8; 32],
    pub root: [u8; 32],
    pub ceiling: u64,
    pub airdropped_total: u64,
    pub decimals: u8,
    pub bump: u8,
    pub padding: [u8; 6],
}

// Permanent receipts have no close/reset handler: rent recovery cannot reopen a claim.
#[account]
pub struct NativeAirdropClaimV3 {
    pub airdrop: Address,
    pub recipient: Address,
    pub amount: u64,
    pub claimed: u8,
    pub bump: u8,
    pub padding: [u8; 6],
}


// Rolling ordered Merkle proof; immutable transcript plus checked cursor permits resume.
// Its rent is recoverable by authority; the separate recipient claim receipt is permanent.
#[account]
pub struct NativeAirdropProofV3 {
    pub authority: Address,
    pub airdrop: Address,
    pub recipient: Address,
    pub currency: Address,
    pub mint: Address,
    pub genesis: [u8; 32],
    pub root: [u8; 32],
    pub node: [u8; 32],
    pub transcript: [u8; 32],
    pub amount: u64,
    pub position: u64,
    pub depth: u8,
    pub processed: u8,
    pub initialized: u8,
    pub bump: u8,
    pub padding: [u8; 4],
}
