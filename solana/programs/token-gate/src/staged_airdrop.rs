use crate::{NativeAirdropV3, NativeAirdropProofV3, NativeAirdropClaimV3, NativeSupply,
    SupplyError, MINING_PROGRAM_ID, AIRDROP_SEED_V3, AIRDROP_CLAIM_SEED_V3,
    AIRDROP_LONGEST_PATH, leaf_v3};
use anchor_lang::prelude::*;
use anchor_spl::{mint,token,token_interface::{Mint,TokenAccount,TokenInterface}};

pub const AIRDROP_PROOF_SEED_V3: &[u8] = b"airdrop-proof-v3";
pub const AIRDROP_PROOF_CHUNK: usize = 8;

pub fn airdrop_proof_transcript_v3(
    airdrop: &Address, config: &NativeAirdropV3, recipient: &Address,
    amount: u64, position: u64, depth: u8,
) -> [u8;32] {
    let leaf=leaf_v3(&config.genesis,&config.currency,&config.mint,recipient,amount,config.decimals);
    solana_keccak_hasher::hashv(&[b"Coremine-Solana-airdrop-proof-v3",airdrop.as_ref(),
        &config.root,&leaf,&position.to_be_bytes(),&[depth]]).to_bytes()
}
fn validate_binding(proof: &NativeAirdropProofV3, address: &Address, config: &NativeAirdropV3) -> Result<()> {
    require!(proof.initialized==1 && proof.airdrop==*address && proof.currency==config.currency
        && proof.mint==config.mint && proof.genesis==config.genesis && proof.root==config.root
        && usize::from(proof.depth)<=AIRDROP_LONGEST_PATH && proof.processed<=proof.depth
        && proof.position >> proof.depth == 0, SupplyError::WrongDomain);
    require!(proof.transcript==airdrop_proof_transcript_v3(address,config,&proof.recipient,
        proof.amount,proof.position,proof.depth), SupplyError::WrongDomain);
    Ok(())
}

pub fn begin_airdrop_proof_v3(
    context: &mut Context<BeginAirdropProofV3AccountConstraints>,
    recipient_address: Address, amount: u64, position: u64, depth: u8, transcript: [u8;32],
) -> Result<()> {
    require!(usize::from(depth)<=AIRDROP_LONGEST_PATH && position >> depth == 0,
        SupplyError::AirdropNotEntitled);
    require!(recipient_address!=anchor_lang::programs::System::id(),SupplyError::WrongDomain);
    let config=&context.accounts.airdrop;
    require!(transcript==airdrop_proof_transcript_v3(config.address(),config,&recipient_address,amount,position,depth),
        SupplyError::WrongDomain);
    let proof=&mut context.accounts.proof;
    if proof.initialized==1 {
        validate_binding(proof,config.address(),config)?;
        require!(proof.authority==*context.accounts.authority.address() && proof.transcript==transcript,
            SupplyError::WrongDomain);
        return Ok(());
    }
    proof.authority=*context.accounts.authority.address();
    proof.airdrop=*config.address();proof.recipient=recipient_address;
    proof.currency=config.currency;proof.mint=config.mint;proof.genesis=config.genesis;
    proof.root=config.root;proof.transcript=transcript;proof.amount=amount;
    proof.position=position;proof.depth=depth;proof.processed=0;proof.initialized=1;
    proof.bump=context.bumps.proof;
    proof.node=leaf_v3(&config.genesis,&config.currency,&config.mint,&recipient_address,amount,config.decimals);
    Ok(())
}

pub fn append_airdrop_proof_v3(
    context: &mut Context<AppendAirdropProofV3AccountConstraints>,
    expected_offset: u8, siblings: Vec<[u8;32]>,
) -> Result<()> {
    let proof=&mut context.accounts.proof;
    validate_binding(proof,context.accounts.airdrop.address(),&context.accounts.airdrop)?;
    require!(proof.processed==expected_offset,SupplyError::AirdropProofSequence);
    require!(!siblings.is_empty() && siblings.len()<=AIRDROP_PROOF_CHUNK,SupplyError::AirdropProofChunk);
    let count=u8::try_from(siblings.len()).map_err(|_|SupplyError::AirdropProofChunk)?;
    let after=proof.processed.checked_add(count).ok_or(SupplyError::AirdropProofChunk)?;
    require!(after<=proof.depth,SupplyError::AirdropProofChunk);
    for sibling in siblings {
        proof.node=if (proof.position >> proof.processed)&1==0 {
            solana_keccak_hasher::hashv(&[&[1],&proof.node,&sibling]).to_bytes()
        } else {
            solana_keccak_hasher::hashv(&[&[1],&sibling,&proof.node]).to_bytes()
        };
        proof.processed=proof.processed.checked_add(1).ok_or(SupplyError::AirdropProofChunk)?;
    }
    Ok(())
}

pub fn claim_staged_airdrop_v3(context: &mut Context<ClaimStagedAirdropV3AccountConstraints>) -> Result<()> {
    let proof=&context.accounts.proof;
    let config=&context.accounts.airdrop;
    validate_binding(proof,config.address(),config)?;
    require!(proof.processed==proof.depth,SupplyError::AirdropProofIncomplete);
    require!(proof.node==config.root,SupplyError::AirdropNotEntitled);
    // The Mine rechecks seeded era at this exact issuance transaction; shared Gate
    // issuance independently checks time, receipt, cap and exact token deltas.
    crate::airdrop::issue_claim_v3(&mut context.accounts.airdrop,&context.accounts.supply,
        &mut context.accounts.claim,&mut context.accounts.mint,&mut context.accounts.destination,
        context.accounts.token_program.address(),proof.recipient,proof.amount,context.bumps.claim)
}

pub fn close_airdrop_proof_v3(_context: &mut Context<CloseAirdropProofV3AccountConstraints>) -> Result<()> {
    Ok(())
}

#[derive(Accounts)]
#[instruction(recipient_address:Address,amount:u64,position:u64,depth:u8,transcript:[u8;32])]
pub struct BeginAirdropProofV3AccountConstraints {
    #[account(mut)]
    pub authority: Signer,
    #[account(seeds=[AIRDROP_SEED_V3,airdrop.currency.as_ref()],bump=airdrop.bump)]
    pub airdrop: Account<NativeAirdropV3>,
    #[account(init_if_needed,payer=authority,seeds=[AIRDROP_PROOF_SEED_V3,airdrop.address().as_ref(),authority.address().as_ref(),&transcript],bump)]
    pub proof: Account<NativeAirdropProofV3>,
    pub system_program: Program<System>,
}
#[derive(Accounts)]
pub struct AppendAirdropProofV3AccountConstraints {
    pub authority: Signer,
    #[account(seeds=[AIRDROP_SEED_V3,airdrop.currency.as_ref()],bump=airdrop.bump)]
    pub airdrop: Account<NativeAirdropV3>,
    #[account(mut,seeds=[AIRDROP_PROOF_SEED_V3,airdrop.address().as_ref(),authority.address().as_ref(),&proof.transcript],bump=proof.bump,
        constraint=proof.authority==*authority.address() @ SupplyError::WrongDomain)]
    pub proof: Account<NativeAirdropProofV3>,
}
#[derive(Accounts)]
pub struct ClaimStagedAirdropV3AccountConstraints {
    #[account(unsafe(dup))]
    pub payer: Signer,
    #[account(address=supply.currency,owner=MINING_PROGRAM_ID)]
    pub currency: Signer,
    #[account(seeds=[b"native-supply",currency.address().as_ref()],bump=supply.bump)]
    pub supply: Account<NativeSupply>,
    #[account(mut,seeds=[AIRDROP_SEED_V3,currency.address().as_ref()],bump=airdrop.bump,
        constraint=airdrop.currency==supply.currency @ SupplyError::WrongDomain,
        constraint=airdrop.supply==*supply.address() @ SupplyError::WrongDomain,
        constraint=airdrop.mint==supply.mint @ SupplyError::WrongDomain)]
    pub airdrop: Account<NativeAirdropV3>,
    #[account(seeds=[AIRDROP_PROOF_SEED_V3,airdrop.address().as_ref(),proof.authority.as_ref(),&proof.transcript],bump=proof.bump,
        constraint=proof.airdrop==*airdrop.address() @ SupplyError::WrongDomain)]
    pub proof: Account<NativeAirdropProofV3>,
    #[account(init_if_needed,payer=payer,seeds=[AIRDROP_CLAIM_SEED_V3,airdrop.address().as_ref(),proof.recipient.as_ref()],bump)]
    pub claim: Account<NativeAirdropClaimV3>,
    #[account(mut,address=supply.mint,mint::authority=supply,mint::decimals=supply.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,
    /// CHECK: exact buffered recipient; both alias slots explicitly opt in, with no data borrow.
    #[account(unsafe(dup),address=proof.recipient)]
    pub recipient: UncheckedAccount,
    #[account(init_if_needed,payer=payer,associated_token::mint=mint,associated_token::authority=recipient,associated_token::token_program=token_program)]
    pub destination: InterfaceAccount<TokenAccount>,
    pub token_program: Interface<'static,TokenInterface>,
    pub associated_token_program: Program<anchor_spl::associated_token::AssociatedToken>,
    pub system_program: Program<System>,
}
#[derive(Accounts)]
pub struct CloseAirdropProofV3AccountConstraints {
    #[account(mut,address=proof.authority)]
    pub authority: Signer,
    #[account(mut,close=authority,seeds=[AIRDROP_PROOF_SEED_V3,proof.airdrop.as_ref(),authority.address().as_ref(),&proof.transcript],bump=proof.bump)]
    pub proof: Account<NativeAirdropProofV3>,
}
