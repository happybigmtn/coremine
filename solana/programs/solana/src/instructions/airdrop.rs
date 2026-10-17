use crate::{CurrencyParameters, NativeCurrency, MiningError};
use anchor_lang::{prelude::*, AnchorAccount, CpiContext, InstructionData};
use anchor_spl::{mint, token_interface::{Mint, TokenInterface}};
use coremine_token_gate as gate;
use super::advance::NativeMiningProgram;
use super::native::__cpi_accounts_createcurrencyv2accountconstraints::CreateCurrencyV2AccountConstraints as CreateCurrencyV2Cpi;
use gate::airdrop::{
    __cpi_accounts_initializeairdropv3accountconstraints::InitializeAirdropV3AccountConstraints as InitializeAirdropCpi,
    __cpi_accounts_claimairdropv3accountconstraints::ClaimAirdropV3AccountConstraints as ClaimAirdropCpi,
};

// New-currency-only composition: failure of either CPI rolls back the entire creation.
// There is deliberately no attach-root or migration entry for an existing v2 currency.
pub fn create_currency_v3(
    context: &mut Context<CreateCurrencyV3AccountConstraints>,
    parameters: CurrencyParameters, airdrop_root: [u8; 32],
) -> Result<()> {
    CpiContext::new(&crate::ID, CreateCurrencyV2Cpi {
        payer: context.accounts.payer.try_to_cpi_handle_mut()?,
        currency: context.accounts.currency.try_to_cpi_handle_mut()?,
        mint: context.accounts.mint.try_to_cpi_handle_mut()?,
        supply: context.accounts.supply.try_to_cpi_handle_mut()?,
        token_gate_program: context.accounts.token_gate_program.to_cpi_handle(),
        token_program: context.accounts.token_program.to_cpi_handle(),
        system_program: context.accounts.system_program.to_cpi_handle(),
    }).invoke(&crate::instruction::CreateCurrencyV2 { parameters }.data())?;
    let currency = Account::<NativeCurrency>::load(*context.accounts.currency.account())?;
    let bump = [currency.bump];
    let seeds = [b"native-currency".as_ref(), currency.founder.as_ref(), currency.identity.as_ref(), bump.as_ref()];
    CpiContext::new_with_signer(&gate::ID, InitializeAirdropCpi {
        payer: context.accounts.payer.try_to_cpi_handle_mut()?,
        currency: currency.to_cpi_handle(),
        supply: context.accounts.supply.to_cpi_handle(),
        mint: context.accounts.mint.to_cpi_handle(),
        airdrop: context.accounts.airdrop.try_to_cpi_handle_mut()?,
        token_program: context.accounts.token_program.to_cpi_handle(),
        system_program: context.accounts.system_program.to_cpi_handle(),
    }, &[&seeds[..]]).invoke(&gate::instruction::InitializeAirdropV3 {
        genesis: currency.genesis, root: airdrop_root,
    }.data())?;
    let airdrop = Account::<gate::NativeAirdropV3>::load(*context.accounts.airdrop.account())?;
    require!(airdrop.currency == *currency.address() && airdrop.mint == currency.mint
        && airdrop.supply == currency.supply && airdrop.genesis == currency.genesis
        && airdrop.root == airdrop_root && airdrop.ceiling == currency.airdrop_ceiling
        && airdrop.decimals == currency.decimals && airdrop.airdropped_total == 0,
        MiningError::TokenConservation);
    Ok(())
}

// A readonly Mine-era query plus Gate mutation mirrors CoreToken.claimAirdrop:
// it neither starts nor fixes an epoch. Mining progress cannot be changed by this call.
pub fn claim_native_airdrop(
    context: &mut Context<ClaimNativeAirdropAccountConstraints>,
    recipient_address: Address, amount: u64, position: u64, path: Vec<[u8; 32]>,
) -> Result<()> {
    let currency = &context.accounts.currency;
    let now = u64::try_from(Clock::get()?.unix_timestamp).map_err(|_| gate::SupplyError::AirdropClosed)?;
    require!(now >= currency.earliest_start && currency.seeded_count <= currency.era_length,
        gate::SupplyError::AirdropClosed);
    require!(context.accounts.airdrop.genesis == currency.genesis
        && context.accounts.airdrop.ceiling == currency.airdrop_ceiling
        && context.accounts.airdrop.decimals == currency.decimals,
        MiningError::WrongDomain);
    let bump = [currency.bump];
    let seeds = [b"native-currency".as_ref(), currency.founder.as_ref(), currency.identity.as_ref(), bump.as_ref()];
    CpiContext::new_with_signer(&gate::ID, ClaimAirdropCpi {
        payer: context.accounts.payer.try_to_cpi_handle_mut()?,
        currency: currency.to_cpi_handle(), supply: context.accounts.supply.to_cpi_handle(),
        airdrop: context.accounts.airdrop.try_to_cpi_handle_mut()?,
        claim: context.accounts.claim.try_to_cpi_handle_mut()?,
        mint: context.accounts.mint.try_to_cpi_handle_mut()?,
        recipient: context.accounts.recipient.try_to_cpi_handle_mut()?,
        destination: context.accounts.destination.try_to_cpi_handle_mut()?,
        token_program: context.accounts.token_program.to_cpi_handle(),
        associated_token_program: context.accounts.associated_token_program.to_cpi_handle(),
        system_program: context.accounts.system_program.to_cpi_handle(),
    }, &[&seeds[..]]).invoke(&gate::instruction::ClaimAirdropV3 {
        recipient_address, amount, position, path,
    }.data())?;
    context.accounts.airdrop.revalidate_after_cpi()?;
    context.accounts.mint.revalidate_after_cpi()?;
    Ok(())
}

#[derive(Accounts)]
pub struct CreateCurrencyV3AccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    /// CHECK: the unchanged create_currency_v2 self-CPI initializes its canonical PDA.
    #[account(mut)]
    pub currency: UncheckedAccount,
    /// CHECK: the existing v2 Gate CPI initializes its versioned mint PDA.
    #[account(mut)]
    pub mint: UncheckedAccount,
    /// CHECK: existing v2 supply initialization validates its canonical PDA.
    #[account(mut)]
    pub supply: UncheckedAccount,
    /// CHECK: fixed Gate initializes the new v3 PDA; loaded/validated after CPI.
    #[account(mut)]
    pub airdrop: UncheckedAccount,
    pub token_gate_program: Program<gate::TokenGateProgram>,
    pub token_program: Interface<'static, TokenInterface>,
    pub system_program: Program<System>,
    #[account(executable)]
    pub mining_program: Program<NativeMiningProgram>,
}

#[derive(Accounts)]
#[instruction(recipient_address: Address)]
pub struct ClaimNativeAirdropAccountConstraints {
    #[account(unsafe(dup))]
    pub payer: Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(address=currency.supply)]
    pub supply: Account<gate::NativeSupply>,
    #[account(mut,address=airdrop_address(currency.address()),
        constraint=airdrop.currency==*currency.address() @ MiningError::WrongDomain,
        constraint=airdrop.mint==currency.mint @ MiningError::WrongDomain,
        constraint=airdrop.supply==currency.supply @ MiningError::WrongDomain)]
    pub airdrop: Account<gate::NativeAirdropV3>,
    /// CHECK: the Gate initializes/validates the permanent recipient-bound receipt PDA.
    #[account(mut)]
    pub claim: UncheckedAccount,
    #[account(mut,address=currency.mint,mint::authority=supply,mint::decimals=currency.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,
    /// CHECK: exact leaf recipient; payer may relay without the recipient's signature.
    #[account(unsafe(dup),address=recipient_address)]
    pub recipient: UncheckedAccount,
    /// CHECK: the Gate creates/validates the exact recipient ATA for the selected token program.
    #[account(mut)]
    pub destination: UncheckedAccount,
    pub token_gate_program: Program<gate::TokenGateProgram>,
    pub token_program: Interface<'static, TokenInterface>,
    pub associated_token_program: Program<anchor_spl::associated_token::AssociatedToken>,
    pub system_program: Program<System>,
}

pub fn airdrop_address(currency: &Address) -> Address {
    Address::find_program_address(&[gate::AIRDROP_SEED_V3, currency.as_ref()], &gate::ID).0
}

pub fn claim_native_airdrop_staged(
    context:&mut Context<ClaimNativeAirdropStagedAccountConstraints>,
)->Result<()> {
    use gate::staged_airdrop::__cpi_accounts_claimstagedairdropv3accountconstraints::ClaimStagedAirdropV3AccountConstraints as StagedClaimCpi;
    let currency=&context.accounts.currency;
    let now=u64::try_from(Clock::get()?.unix_timestamp).map_err(|_|gate::SupplyError::AirdropClosed)?;
    require!(now>=currency.earliest_start && currency.seeded_count<=currency.era_length,
        gate::SupplyError::AirdropClosed);
    require!(context.accounts.airdrop.genesis==currency.genesis
        && context.accounts.airdrop.ceiling==currency.airdrop_ceiling
        && context.accounts.airdrop.decimals==currency.decimals,MiningError::WrongDomain);
    let bump=[currency.bump];
    let seeds=[b"native-currency".as_ref(),currency.founder.as_ref(),currency.identity.as_ref(),bump.as_ref()];
    CpiContext::new_with_signer(&gate::ID,StagedClaimCpi {
        payer:context.accounts.payer.try_to_cpi_handle_mut()?,currency:currency.to_cpi_handle(),
        supply:context.accounts.supply.to_cpi_handle(),airdrop:context.accounts.airdrop.try_to_cpi_handle_mut()?,
        proof:context.accounts.proof.to_cpi_handle(),claim:context.accounts.claim.try_to_cpi_handle_mut()?,
        mint:context.accounts.mint.try_to_cpi_handle_mut()?,recipient:context.accounts.recipient.try_to_cpi_handle_mut()?,
        destination:context.accounts.destination.try_to_cpi_handle_mut()?,
        token_program:context.accounts.token_program.to_cpi_handle(),
        associated_token_program:context.accounts.associated_token_program.to_cpi_handle(),
        system_program:context.accounts.system_program.to_cpi_handle(),
    },&[&seeds[..]]).invoke(&gate::instruction::ClaimStagedAirdropV3{}.data())?;
    context.accounts.airdrop.revalidate_after_cpi()?;
    context.accounts.mint.revalidate_after_cpi()?;
    Ok(())
}

#[derive(Accounts)]
pub struct ClaimNativeAirdropStagedAccountConstraints {
    #[account(unsafe(dup))]
    pub payer:Signer,
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency:Account<NativeCurrency>,
    #[account(address=currency.supply)]
    pub supply:Account<gate::NativeSupply>,
    #[account(mut,address=airdrop_address(currency.address()),
        constraint=airdrop.currency==*currency.address() @ MiningError::WrongDomain,
        constraint=airdrop.mint==currency.mint @ MiningError::WrongDomain,
        constraint=airdrop.supply==currency.supply @ MiningError::WrongDomain)]
    pub airdrop:Account<gate::NativeAirdropV3>,
    #[account(constraint=proof.airdrop==*airdrop.address() @ MiningError::WrongDomain,
        constraint=proof.currency==*currency.address() @ MiningError::WrongDomain,
        constraint=proof.mint==currency.mint @ MiningError::WrongDomain)]
    pub proof:Account<gate::NativeAirdropProofV3>,
    /// CHECK: the fixed Gate validates the permanent recipient receipt during issuance.
    #[account(mut)]
    pub claim:UncheckedAccount,
    #[account(mut,address=currency.mint,mint::authority=supply,mint::decimals=currency.decimals,mint::token_program=token_program)]
    pub mint:InterfaceAccount<Mint>,
    /// CHECK: exact immutable buffered recipient; alias opt-in matches the payer and Gate slots.
    #[account(unsafe(dup),address=proof.recipient)]
    pub recipient:UncheckedAccount,
    /// CHECK: Gate validates/initializes the selected-token recipient ATA.
    #[account(mut)]
    pub destination:UncheckedAccount,
    pub token_gate_program:Program<gate::TokenGateProgram>,
    pub token_program:Interface<'static,TokenInterface>,
    pub associated_token_program:Program<anchor_spl::associated_token::AssociatedToken>,
    pub system_program:Program<System>,
}
