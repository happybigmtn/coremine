//! Alternate intentionally faulty mine, installed only in a separate local bank.
//! It requests minting without proofs to test independent token-side refusal.
//! It must never be deployed with, or counted as proof acceptance by, the mine.
use anchor_lang::{prelude::*, CpiContext, InstructionData};
use anchor_spl::token_interface::{self, Mint, TokenAccount, TokenInterface};
use gate::instructions::{
    __cpi_accounts_initializesupplyv2accountconstraints::InitializeSupplyV2AccountConstraints as InitializeSupplyCpi,
    __cpi_accounts_mintminedaccountconstraints::MintMinedAccountConstraints as MintMinedCpi,
};

declare_id!("268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm");

#[account]
pub struct FaultyCurrency {
    pub founder: Address,
    pub identity: [u8; 32],
    pub bump: u8,
    pub padding: [u8; 7],
}

#[program]
pub mod coremine_faulty_mine {
    use super::*;
    pub fn initialize_currency(
        context: &mut Context<InitializeCurrencyAccountConstraints>,
        identity: [u8; 32],
        genesis: [u8; 32],
        schedule: gate::SupplySchedule,
    ) -> Result<()> {
        let accounts = &mut context.accounts;
        let founder = *accounts.payer.address();
        accounts.currency.founder = founder;
        accounts.currency.identity = identity;
        accounts.currency.bump = context.bumps.currency;
        let bump = [context.bumps.currency];
        let seeds = [
            b"native-currency".as_ref(),
            founder.as_ref(),
            identity.as_ref(),
            bump.as_ref(),
        ];
        CpiContext::new_with_signer(
            &gate::ID,
            InitializeSupplyCpi {
                payer: accounts.payer.try_to_cpi_handle_mut()?,
                currency: accounts.currency.to_cpi_handle(),
                supply: accounts.supply.try_to_cpi_handle_mut()?,
                mint: accounts.mint.try_to_cpi_handle_mut()?,
                token_program: accounts.token_program.to_cpi_handle(),
                system_program: accounts.system_program.to_cpi_handle(),
            },
            &[&seeds[..]],
        )
        .invoke(
            &gate::instruction::InitializeSupplyV2 {
                founder,
                identity,
                genesis,
                schedule,
            }
            .data(),
        )
    }

    pub fn mint_without_work(
        context: &mut Context<MintWithoutWorkAccountConstraints>,
        amount: u64,
    ) -> Result<()> {
        let accounts = &mut context.accounts;
        let founder = accounts.currency.founder;
        let identity = accounts.currency.identity;
        let bump = [accounts.currency.bump];
        let seeds = [
            b"native-currency".as_ref(),
            founder.as_ref(),
            identity.as_ref(),
            bump.as_ref(),
        ];
        CpiContext::new_with_signer(
            &gate::ID,
            MintMinedCpi {
                currency: accounts.currency.to_cpi_handle(),
                supply: accounts.supply.try_to_cpi_handle_mut()?,
                mint: accounts.mint.try_to_cpi_handle_mut()?,
                destination: accounts.destination.try_to_cpi_handle_mut()?,
                token_program: accounts.token_program.to_cpi_handle(),
            },
            &[&seeds[..]],
        )
        .invoke(&gate::instruction::MintMined { amount }.data())
    }
    /// Deliberately bypass the gate and ask the token program directly.
    pub fn mint_directly_without_gate(
        context: &mut Context<MintWithoutWorkAccountConstraints>,
        amount: u64,
    ) -> Result<()> {
        let accounts = &mut context.accounts;
        let founder = accounts.currency.founder;
        let identity = accounts.currency.identity;
        let bump = [accounts.currency.bump];
        let seeds = [
            b"native-currency".as_ref(),
            founder.as_ref(),
            identity.as_ref(),
            bump.as_ref(),
        ];
        token_interface::mint_to_checked(
            CpiContext::new_with_signer(
                accounts.token_program.address(),
                token_interface::MintToChecked {
                    mint: accounts.mint.try_to_cpi_handle_mut()?,
                    to: accounts.destination.try_to_cpi_handle_mut()?,
                    authority: accounts.currency.to_cpi_handle(),
                },
                &[&seeds[..]],
            ),
            amount,
            accounts.supply.decimals,
        )
    }
}

#[derive(Accounts)]
#[instruction(identity: [u8;32])]
pub struct InitializeCurrencyAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(init_if_needed,payer=payer,seeds=[b"native-currency",payer.address().as_ref(),&identity],bump)]
    pub currency: Account<FaultyCurrency>,
    /// CHECK: the actual token gate initializes and validates its PDA.
    #[account(mut)]
    pub supply: UncheckedAccount,
    /// CHECK: the fixed Gate derives and initializes its versioned mint PDA.
    #[account(mut)]
    pub mint: UncheckedAccount,
    pub token_program: Interface<'static, TokenInterface>,
    pub system_program: Program<System>,
    #[account(executable)]
    pub gate_program: Program<gate::TokenGateProgram>,
}

#[derive(Accounts)]
pub struct MintWithoutWorkAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<FaultyCurrency>,
    #[account(mut)]
    pub supply: Account<gate::NativeSupply>,
    #[account(mut)]
    pub mint: InterfaceAccount<Mint>,
    #[account(init_if_needed,payer=payer,associated_token::mint=mint,associated_token::authority=payer,associated_token::token_program=token_program)]
    pub destination: InterfaceAccount<TokenAccount>,
    pub token_program: Interface<'static, TokenInterface>,
    pub associated_token_program: Program<anchor_spl::associated_token::AssociatedToken>,
    pub system_program: Program<System>,
    #[account(executable)]
    pub gate_program: Program<gate::TokenGateProgram>,
}
