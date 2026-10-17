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
