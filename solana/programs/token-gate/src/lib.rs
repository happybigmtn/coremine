use anchor_lang::{address, prelude::*};
pub mod instructions;
pub mod airdrop;
pub mod staged_airdrop;
pub use staged_airdrop::*;
pub use airdrop::*;
pub mod state;
pub use instructions::*;
pub use state::*;

declare_id!("B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU");

pub const MINING_PROGRAM_ID: Address = address!("268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm");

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

    pub fn initialize_airdrop_v3(
        context: &mut Context<InitializeAirdropV3AccountConstraints>,
        genesis: [u8; 32], root: [u8; 32],
    ) -> Result<()> {
        airdrop::initialize_airdrop_v3(context, genesis, root)
    }

    pub fn claim_airdrop_v3(
        context: &mut Context<ClaimAirdropV3AccountConstraints>,
        recipient_address: Address, amount: u64, position: u64, path: Vec<[u8; 32]>,
    ) -> Result<()> {
        airdrop::claim_airdrop_v3(context, recipient_address, amount, position, path)
    }

    pub fn begin_airdrop_proof_v3(
        context:&mut Context<BeginAirdropProofV3AccountConstraints>, recipient_address:Address,
        amount:u64,position:u64,depth:u8,transcript:[u8;32],
    )->Result<()> {
        staged_airdrop::begin_airdrop_proof_v3(context,recipient_address,amount,position,depth,transcript)
    }
    pub fn append_airdrop_proof_v3(context:&mut Context<AppendAirdropProofV3AccountConstraints>,
        expected_offset:u8,siblings:Vec<[u8;32]>)->Result<()> {
        staged_airdrop::append_airdrop_proof_v3(context,expected_offset,siblings)
    }
    pub fn claim_staged_airdrop_v3(context:&mut Context<ClaimStagedAirdropV3AccountConstraints>)->Result<()> {
        staged_airdrop::claim_staged_airdrop_v3(context)
    }
    pub fn close_airdrop_proof_v3(context:&mut Context<CloseAirdropProofV3AccountConstraints>)->Result<()> {
        staged_airdrop::close_airdrop_proof_v3(context)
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
    AirdropClosed,
    AirdropAlreadyClaimed,
    AirdropNotEntitled,
    AirdropProofSequence,
    AirdropProofIncomplete,
    AirdropProofChunk,
}
