use crate::{NativeSupply, NativeAirdropV3, NativeAirdropClaimV3, SupplyError, MINING_PROGRAM_ID};
use anchor_lang::{prelude::*, CpiContext};
use anchor_spl::{mint, token, token_interface::{self, Mint, TokenAccount, TokenInterface}};

pub const AIRDROP_SEED_V3: &[u8] = b"native-airdrop-v3";
pub const AIRDROP_CLAIM_SEED_V3: &[u8] = b"airdrop-claim-v3";
pub const AIRDROP_LABEL_V3: &[u8] = b"Coremine-Solana-airdrop-v3";
pub const AIRDROP_LONGEST_PATH: usize = 32;

pub fn leaf_v3(
    genesis: &[u8; 32], currency: &Address, mint: &Address,
    recipient: &Address, amount: u64, decimals: u8,
) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[
        &[0], AIRDROP_LABEL_V3, genesis, MINING_PROGRAM_ID.as_ref(), crate::ID.as_ref(),
        currency.as_ref(), mint.as_ref(), recipient.as_ref(), &amount.to_be_bytes(), &[decimals],
    ]).to_bytes()
}

pub fn root_from_v3(mut node: [u8; 32], position: u64, path: &[[u8; 32]]) -> Result<[u8; 32]> {
    require!(path.len() <= AIRDROP_LONGEST_PATH, SupplyError::AirdropNotEntitled);
    require!(position >> path.len() == 0, SupplyError::AirdropNotEntitled);
    for (level, sibling) in path.iter().enumerate() {
        node = if (position >> level) & 1 == 0 {
            solana_keccak_hasher::hashv(&[&[1], &node, sibling]).to_bytes()
        } else {
            solana_keccak_hasher::hashv(&[&[1], sibling, &node]).to_bytes()
        };
    }
    Ok(node)
}

pub fn initialize_airdrop_v3(
    context: &mut Context<InitializeAirdropV3AccountConstraints>,
    genesis: [u8; 32], root: [u8; 32],
) -> Result<()> {
    let supply = &context.accounts.supply;
    require!(supply.mined_total == 0 && context.accounts.mint.supply() == 0, SupplyError::WrongDomain);
    let airdrop = &mut context.accounts.airdrop;
    airdrop.currency = supply.currency;
    airdrop.supply = *supply.address();
    airdrop.mint = supply.mint;
    airdrop.genesis = genesis;
    airdrop.root = root;
    airdrop.ceiling = supply.airdrop_ceiling;
    airdrop.decimals = supply.decimals;
    airdrop.bump = context.bumps.airdrop;
    Ok(())
}

pub fn claim_airdrop_v3(
    context: &mut Context<ClaimAirdropV3AccountConstraints>,
    recipient_address: Address, amount: u64, position: u64, path: Vec<[u8; 32]>,
) -> Result<()> {
    let supply = &context.accounts.supply;
    let airdrop = &mut context.accounts.airdrop;
    let receipt = &mut context.accounts.claim;
    let timestamp = u64::try_from(Clock::get()?.unix_timestamp).map_err(|_| SupplyError::AirdropClosed)?;
    require!(timestamp >= supply.earliest_start, SupplyError::AirdropClosed);
    require!(receipt.claimed == 0, SupplyError::AirdropAlreadyClaimed);
    require!(recipient_address != anchor_lang::programs::System::id(), SupplyError::WrongDomain);
    require!(airdrop.ceiling == supply.airdrop_ceiling && airdrop.decimals == supply.decimals, SupplyError::WrongDomain);
    let leaf = leaf_v3(&airdrop.genesis, &supply.currency, &supply.mint, &recipient_address, amount, supply.decimals);
    require!(root_from_v3(leaf, position, &path)? == airdrop.root, SupplyError::AirdropNotEntitled);
    issue_claim_v3(&mut context.accounts.airdrop, &context.accounts.supply,
        &mut context.accounts.claim, &mut context.accounts.mint, &mut context.accounts.destination,
        context.accounts.token_program.address(), recipient_address, amount, context.bumps.claim)
}

pub(crate) fn issue_claim_v3(
    airdrop: &mut Account<NativeAirdropV3>, supply: &Account<NativeSupply>,
    receipt: &mut Account<NativeAirdropClaimV3>, mint: &mut InterfaceAccount<Mint>,
    destination: &mut InterfaceAccount<TokenAccount>, token_program: &Address,
    recipient_address: Address, amount: u64, claim_bump: u8,
) -> Result<()> {
    let timestamp=u64::try_from(Clock::get()?.unix_timestamp).map_err(|_| SupplyError::AirdropClosed)?;
    require!(timestamp>=supply.earliest_start, SupplyError::AirdropClosed);
    require!(receipt.claimed==0, SupplyError::AirdropAlreadyClaimed);
    require!(recipient_address!=anchor_lang::programs::System::id(), SupplyError::WrongDomain);
    require!(airdrop.ceiling==supply.airdrop_ceiling && airdrop.decimals==supply.decimals, SupplyError::WrongDomain);
    let after = airdrop.airdropped_total.checked_add(amount).ok_or(SupplyError::AboveCeiling)?;
    require!(after <= airdrop.ceiling, SupplyError::AboveCeiling);
    let total_after = supply.mined_total.checked_add(after).ok_or(SupplyError::AboveCeiling)?;
    let lifetime = supply.mined_lifetime.checked_add(airdrop.ceiling).ok_or(SupplyError::AboveCeiling)?;
    require!(total_after <= lifetime, SupplyError::AboveCeiling);
    let before = mint.supply();
    let balance = destination.amount();
    let total_before = supply.mined_total.checked_add(airdrop.airdropped_total).ok_or(SupplyError::AboveCeiling)?;
    require!(before <= total_before, SupplyError::Conservation);
    airdrop.airdropped_total = after;
    receipt.airdrop = *airdrop.address();
    receipt.recipient = recipient_address;
    receipt.amount = amount;
    receipt.claimed = 1;
    receipt.bump = claim_bump;
    let bump = [supply.bump];
    let seeds = [b"native-supply".as_ref(), supply.currency.as_ref(), bump.as_ref()];
    token_interface::mint_to_checked(
        CpiContext::new_with_signer(token_program, token_interface::MintToChecked {
            mint: mint.try_to_cpi_handle_mut()?,
            to: destination.try_to_cpi_handle_mut()?, authority: supply.to_cpi_handle(),
        }, &[&seeds[..]]), amount, supply.decimals,
    )?;
    mint.revalidate_after_cpi()?;
    destination.revalidate_after_cpi()?;
    require!(mint.supply() == before.checked_add(amount).ok_or(SupplyError::ArithmeticOverflow)?
        && destination.amount() == balance.checked_add(amount).ok_or(SupplyError::ArithmeticOverflow)?
        && mint.supply() <= total_after, SupplyError::Conservation);
    Ok(())
}

#[derive(Accounts)]
pub struct InitializeAirdropV3AccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(address=supply.currency,owner=MINING_PROGRAM_ID)]
    pub currency: Signer,
    #[account(seeds=[b"native-supply",currency.address().as_ref()],bump=supply.bump)]
    pub supply: Account<NativeSupply>,
    #[account(address=supply.mint,mint::authority=supply,mint::decimals=supply.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,
    #[account(init,payer=payer,seeds=[AIRDROP_SEED_V3,currency.address().as_ref()],bump)]
    pub airdrop: Account<NativeAirdropV3>,
    pub token_program: Interface<'static, TokenInterface>,
    pub system_program: Program<System>,
}

#[derive(Accounts)]
#[instruction(recipient_address: Address)]
pub struct ClaimAirdropV3AccountConstraints {
    #[account(unsafe(dup))]
    pub payer: Signer,
    // Only the fixed Mine's canonical currency signer can attest its seeded era.
    #[account(address=supply.currency,owner=MINING_PROGRAM_ID)]
    pub currency: Signer,
    #[account(seeds=[b"native-supply",currency.address().as_ref()],bump=supply.bump)]
    pub supply: Account<NativeSupply>,
    #[account(mut,seeds=[AIRDROP_SEED_V3,currency.address().as_ref()],bump=airdrop.bump,
        constraint=airdrop.currency==supply.currency @ SupplyError::WrongDomain,
        constraint=airdrop.supply==*supply.address() @ SupplyError::WrongDomain,
        constraint=airdrop.mint==supply.mint @ SupplyError::WrongDomain)]
    pub airdrop: Account<NativeAirdropV3>,
    #[account(init_if_needed,payer=payer,seeds=[AIRDROP_CLAIM_SEED_V3,airdrop.address().as_ref(),recipient_address.as_ref()],bump)]
    pub claim: Account<NativeAirdropClaimV3>,
    #[account(mut,address=supply.mint,mint::authority=supply,mint::decimals=supply.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,
    /// CHECK: exact leaf recipient; permissionless payer cannot redirect the token owner.
    #[account(unsafe(dup),address=recipient_address)]
    pub recipient: UncheckedAccount,
    #[account(init_if_needed,payer=payer,associated_token::mint=mint,associated_token::authority=recipient,associated_token::token_program=token_program)]
    pub destination: InterfaceAccount<TokenAccount>,
    pub token_program: Interface<'static, TokenInterface>,
    pub associated_token_program: Program<anchor_spl::associated_token::AssociatedToken>,
    pub system_program: Program<System>,
}
