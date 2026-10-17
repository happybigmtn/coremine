use anchor_lang::{address, prelude::*};
pub mod instructions;
pub mod state;
pub use instructions::*;
pub use state::*;

declare_id!("3ZvESShPULHcJSWHaMPv4GKzH2zebR6AEWKwDShmPfFs");

pub const MINING_PROGRAM_ID: Address = address!("FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES");

// Versioned initialization domain; mint authority remains the supply PDA.
pub const MINT_SEED_V2: &[u8] = b"native-mint-v2";

pub struct TokenGateProgram;
impl Id for TokenGateProgram {
    fn id() -> Address {
        ID
    }
}

// A CPI consumer needs the wire interface, not a second exported dispatcher.
// Anchor v2 exports one fixed __anchor_dispatch symbol for no-entrypoint builds.
#[cfg_attr(feature = "cpi", program(interface))]
#[cfg_attr(not(feature = "cpi"), program)]
pub mod coremine_token_gate {
    use super::*;

    pub fn initialize_supply_v2(
        context: &mut Context<InitializeSupplyV2AccountConstraints>,
        founder: Address,
        identity: [u8; 32],
        genesis: [u8; 32],
        schedule: SupplySchedule,
    ) -> Result<()> {
        instructions::initialize_supply_v2(context, schedule)
    }

    pub fn mint_mined(
        context: &mut Context<MintMinedAccountConstraints>,
        amount: u64,
    ) -> Result<()> {
        instructions::mint_mined(context, amount)
    }
}

#[error_code]
pub enum SupplyError {
    InvalidSchedule,
    ArithmeticOverflow,
    BeforeFirstWindow,
    AboveCeiling,
    Conservation,
    WrongDomain,
}
