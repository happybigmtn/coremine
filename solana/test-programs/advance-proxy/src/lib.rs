//! Adversarial local-SVM fixture; never part of native currency deployment.
use anchor_lang::{prelude::*, CpiContext, InstructionData};

declare_id!("3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA");

#[program]
pub mod coremine_advance_proxy {
    use super::*;
    pub fn record_commitment(
        context: &mut Context<ForwardRecordAccountConstraints>,
        value: [u8; 32],
    ) -> Result<()> {
        let accounts = &mut context.accounts;
        CpiContext::new(
            &coremine_program::ID,
            coremine_program::instructions::native::__cpi_accounts_recordcommitmentaccountconstraints::RecordCommitmentAccountConstraints {
                payer: accounts.payer.try_to_cpi_handle_mut()?,
                currency: accounts.currency.to_cpi_handle(),
                epoch: accounts.epoch.try_to_cpi_handle_mut()?,
                commitment: accounts.commitment.try_to_cpi_handle_mut()?,
                system_program: accounts.system_program.to_cpi_handle(),
                instructions: accounts.instructions.to_cpi_handle(),
            },
        ).invoke(&coremine_program::instruction::RecordCommitment { value }.data())
    }
    pub fn register_helper(
        context: &mut Context<ForwardRegisterHelperAccountConstraints>,
        helper: Address,
        expires: u64,
        max_claims: u64,
        sign_recipient: bool,
    ) -> Result<()> {
        let bump = [context.bumps.recipient];
        let seeds = [b"tip-recipient".as_ref(), bump.as_ref()];
        let accounts = &mut context.accounts;
        let cpi_accounts = coremine_program::instructions::helper::__cpi_accounts_registerhelperaccountconstraints::RegisterHelperAccountConstraints {
            recipient: accounts.recipient.try_to_cpi_handle_mut()?,
            currency: accounts.currency.to_cpi_handle(),
            record: accounts.record.try_to_cpi_handle_mut()?,
            system_program: accounts.system_program.to_cpi_handle(),
        };
        let data = coremine_program::instruction::RegisterHelper {
            helper,
            expires,
            max_claims,
        }
        .data();
        if sign_recipient {
            CpiContext::new_with_signer(&coremine_program::ID, cpi_accounts, &[&seeds[..]])
                .invoke(&data)
        } else {
            CpiContext::new(&coremine_program::ID, cpi_accounts).invoke(&data)
        }
    }
    /// The fixture signs only its genuine recipient PDA; it cannot sign a wallet.
    pub fn admit_native_tip(
        context: &mut Context<ForwardTipAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
    ) -> Result<()> {
        let bump = [context.bumps.recipient];
        let seeds = [b"tip-recipient".as_ref(), bump.as_ref()];
        let accounts = &mut context.accounts;
        CpiContext::new_with_signer(
            &coremine_program::ID,
            coremine_program::instructions::tip::__cpi_accounts_admitnativetipaccountconstraints::AdmitNativeTipAccountConstraints {
                payer: accounts.payer.try_to_cpi_handle_mut()?,
                currency: accounts.currency.to_cpi_handle(),
                epoch: accounts.epoch.try_to_cpi_handle_mut()?,
                verification: accounts.verification.to_cpi_handle(),
                commitment: accounts.commitment.to_cpi_handle(),
                claim: accounts.claim.try_to_cpi_handle_mut()?,
                tip_terms: accounts.tip_terms.try_to_cpi_handle_mut()?,
                recipient_authority: Some(accounts.recipient.to_cpi_handle()),
                system_program: accounts.system_program.to_cpi_handle(),
                instructions: accounts.instructions.to_cpi_handle(),
            }, &[&seeds[..]],
        ).invoke(&coremine_program::instruction::AdmitNativeTip { tip, payee }.data())
    }
    /// Forward a genuine transaction signer to distinguish on-curve refusal.
    pub fn forward_native_wallet_work(
        context: &mut Context<ForwardWalletWorkAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
    ) -> Result<()> {
        let a = &mut context.accounts;
        CpiContext::new(&coremine_program::ID,coremine_program::instructions::pda_prework::__cpi_accounts_authorizenativepdaworkaccountconstraints::AuthorizeNativePdaWorkAccountConstraints {
            payer:a.payer.try_to_cpi_handle_mut()?,currency:a.currency.to_cpi_handle(),epoch:a.epoch.to_cpi_handle(),
            recipient:a.recipient.to_cpi_handle(),receipt:a.receipt.try_to_cpi_handle_mut()?,
            system_program:a.system_program.to_cpi_handle(),instructions:a.instructions.to_cpi_handle(),
        }).invoke(&coremine_program::instruction::AuthorizeNativePdaWork{tip,payee}.data())
    }
    pub fn authorize_native_pda_work(
        context: &mut Context<ForwardPdaWorkAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
        sign_recipient: bool,
    ) -> Result<()> {
        let bump = [context.bumps.recipient];
        let seeds = [b"tip-recipient".as_ref(), bump.as_ref()];
        let a = &mut context.accounts;
        let accounts=coremine_program::instructions::pda_prework::__cpi_accounts_authorizenativepdaworkaccountconstraints::AuthorizeNativePdaWorkAccountConstraints {
            payer:a.payer.try_to_cpi_handle_mut()?,currency:a.currency.to_cpi_handle(),epoch:a.epoch.to_cpi_handle(),
            recipient:a.recipient.to_cpi_handle(),receipt:a.receipt.try_to_cpi_handle_mut()?,
            system_program:a.system_program.to_cpi_handle(),instructions:a.instructions.to_cpi_handle(),
        };
        let data = coremine_program::instruction::AuthorizeNativePdaWork { tip, payee }.data();
        if sign_recipient {
            CpiContext::new_with_signer(&coremine_program::ID, accounts, &[&seeds[..]])
                .invoke(&data)
        } else {
            CpiContext::new(&coremine_program::ID, accounts).invoke(&data)
        }
    }
    pub fn authorize_native_pda_root_tip(
        context: &mut Context<ForwardPdaRootConsentAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
        sign_recipient: bool,
        catch_error: bool,
    ) -> Result<()> {
        let bump = [context.bumps.recipient];
        let seeds = [b"tip-recipient".as_ref(), bump.as_ref()];
        let accounts = &mut context.accounts;
        let cpi_accounts = coremine_program::instructions::pda_root_tip::__cpi_accounts_authorizenativepdaroottipaccountconstraints::AuthorizeNativePdaRootTipAccountConstraints {
            payer: accounts.payer.try_to_cpi_handle_mut()?,
            currency: accounts.currency.to_cpi_handle(), epoch: accounts.epoch.to_cpi_handle(),
            verification: accounts.verification.to_cpi_handle(), membership: accounts.membership.to_cpi_handle(),
            claim: accounts.claim.to_cpi_handle(), tip_terms: accounts.tip_terms.to_cpi_handle(),
            consent: accounts.consent.try_to_cpi_handle_mut()?, recipient: accounts.recipient.to_cpi_handle(),
            system_program: accounts.system_program.to_cpi_handle(), instructions: accounts.instructions.to_cpi_handle(),
        };
        let data = coremine_program::instruction::AuthorizeNativePdaRootTip { tip, payee }.data();
        msg!("pda-controller-before-consent catch={}", catch_error);
        let result = if sign_recipient {
            CpiContext::new_with_signer(&coremine_program::ID, cpi_accounts, &[&seeds[..]])
                .invoke(&data)
        } else {
            CpiContext::new(&coremine_program::ID, cpi_accounts).invoke(&data)
        };
        msg!("pda-controller-after-consent returned={}", result.is_ok());
        if catch_error {
            let _ = result;
            Ok(())
        } else {
            result
        }
    }
    pub fn authorize_native_pda_tip(
        context: &mut Context<ForwardPdaConsentAccountConstraints>,
        tip: u64,
        payee: Option<Address>,
        sign_recipient: bool,
        catch_error: bool,
    ) -> Result<()> {
        let bump = [context.bumps.recipient];
        let seeds = [b"tip-recipient".as_ref(), bump.as_ref()];
        let accounts = &mut context.accounts;
        let cpi_accounts = coremine_program::instructions::pda_tip::__cpi_accounts_authorizenativepdatipaccountconstraints::AuthorizeNativePdaTipAccountConstraints {
            payer: accounts.payer.try_to_cpi_handle_mut()?,
            currency: accounts.currency.to_cpi_handle(), epoch: accounts.epoch.to_cpi_handle(),
            verification: accounts.verification.to_cpi_handle(), commitment: accounts.commitment.to_cpi_handle(),
            claim: accounts.claim.to_cpi_handle(), tip_terms: accounts.tip_terms.to_cpi_handle(),
            consent: accounts.consent.try_to_cpi_handle_mut()?, recipient: accounts.recipient.to_cpi_handle(),
            system_program: accounts.system_program.to_cpi_handle(), instructions: accounts.instructions.to_cpi_handle(),
        };
        let data = coremine_program::instruction::AuthorizeNativePdaTip { tip, payee }.data();
        msg!("pda-controller-before-consent catch={}", catch_error);
        let result = if sign_recipient {
            CpiContext::new_with_signer(&coremine_program::ID, cpi_accounts, &[&seeds[..]])
                .invoke(&data)
        } else {
            CpiContext::new(&coremine_program::ID, cpi_accounts).invoke(&data)
        };
        msg!("pda-controller-after-consent returned={}", result.is_ok());
        if catch_error {
            let _ = result;
            Ok(())
        } else {
            result
        }
    }
}

#[derive(Accounts)]
pub struct ForwardRegisterHelperAccountConstraints {
    /// CHECK: runtime invoke_signed authenticates this exact controller-owned PDA, which pays the helper rent.
    #[account(mut, seeds=[b"tip-recipient"], bump)]
    pub recipient: UncheckedAccount,
    pub currency: Account<coremine_program::NativeCurrency>,
    /// CHECK: the mining program validates and initializes its canonical helper PDA.
    #[account(mut)]
    pub record: UncheckedAccount,
    pub system_program: Program<System>,
    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}

#[derive(Accounts)]
pub struct ForwardRecordAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<coremine_program::NativeCurrency>,
    #[account(mut)]
    pub epoch: Account<coremine_program::NativeEpoch>,
    /// CHECK: the actual mining program performs initialization and PDA checks.
    #[account(mut)]
    pub commitment: UncheckedAccount,
    pub system_program: Program<System>,
    /// CHECK: passed through to the mining program's canonical sysvar constraint.
    pub instructions: UncheckedAccount,
    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}

#[derive(Accounts)]
pub struct ForwardTipAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    pub currency: Account<coremine_program::NativeCurrency>,

    #[account(mut)]
    pub epoch: Account<coremine_program::NativeEpoch>,

    pub verification: Account<coremine_program::NativeVerification>,

    pub commitment: Account<coremine_program::NativeCommitment>,

    /// CHECK: the actual Mine validates and initializes its own claim PDA.
    #[account(mut)]
    pub claim: UncheckedAccount,

    /// CHECK: the actual Mine validates and initializes its own immutable terms.
    #[account(mut)]
    pub tip_terms: UncheckedAccount,

    /// CHECK: runtime invoke_signed authenticates this exact fixture-owned PDA.
    #[account(seeds=[b"tip-recipient"],bump)]
    pub recipient: UncheckedAccount,

    pub system_program: Program<System>,

    /// CHECK: forwarded to the Mine's fixed canonical Instructions sysvar constraint.
    pub instructions: UncheckedAccount,

    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}

#[derive(Accounts)]
pub struct ForwardPdaConsentAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    pub currency: Account<coremine_program::NativeCurrency>,

    pub epoch: Account<coremine_program::NativeEpoch>,

    pub verification: Account<coremine_program::NativeVerification>,

    pub commitment: Account<coremine_program::NativeCommitment>,

    /// CHECK: the Mine validates its canonical future claim address.
    pub claim: UncheckedAccount,

    /// CHECK: the Mine validates its canonical future terms address.
    pub tip_terms: UncheckedAccount,

    /// CHECK: only the Mine initializes and binds its ephemeral consent PDA.
    #[account(mut)]
    pub consent: UncheckedAccount,

    /// CHECK: actual invoke_signed uses these exact controller-owned seeds.
    #[account(seeds=[b"tip-recipient"],bump)]
    pub recipient: UncheckedAccount,

    pub system_program: Program<System>,

    /// CHECK: the Mine validates the fixed Instructions address and sequence.
    pub instructions: UncheckedAccount,

    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}

#[derive(Accounts)]
pub struct ForwardPdaWorkAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<coremine_program::NativeCurrency>,
    pub epoch: Account<coremine_program::NativeEpoch>,
    /// CHECK: only this controller's exact PDA can be signed.
    #[account(seeds=[b"tip-recipient"],bump)]
    pub recipient: UncheckedAccount,
    /// CHECK: Mine initializes and validates its canonical immutable receipt.
    #[account(mut)]
    pub receipt: UncheckedAccount,
    pub system_program: Program<System>,
    /// CHECK: Mine checks the canonical runtime sysvar.
    pub instructions: UncheckedAccount,
    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}

#[derive(Accounts)]
pub struct ForwardWalletWorkAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<coremine_program::NativeCurrency>,
    pub epoch: Account<coremine_program::NativeEpoch>,
    pub recipient: Signer,
    /// CHECK: Mine initializes and validates the actual receipt.
    #[account(mut)]
    pub receipt: UncheckedAccount,
    pub system_program: Program<System>,
    /// CHECK: Mine validates the fixed runtime sysvar.
    pub instructions: UncheckedAccount,
    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}

#[derive(Accounts)]
pub struct ForwardPdaRootConsentAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    pub currency: Account<coremine_program::NativeCurrency>,

    pub epoch: Account<coremine_program::NativeEpoch>,

    pub verification: Account<coremine_program::NativeVerification>,

    pub membership: Account<coremine_program::NativeRootPath>,

    /// CHECK: the Mine validates its canonical future claim address.
    pub claim: UncheckedAccount,

    /// CHECK: the Mine validates its canonical future terms address.
    pub tip_terms: UncheckedAccount,

    /// CHECK: only the Mine initializes and binds its ephemeral consent PDA.
    #[account(mut)]
    pub consent: UncheckedAccount,

    /// CHECK: actual invoke_signed uses these exact controller-owned seeds.
    #[account(seeds=[b"tip-recipient"],bump)]
    pub recipient: UncheckedAccount,

    pub system_program: Program<System>,

    /// CHECK: the Mine validates the fixed Instructions address and sequence.
    pub instructions: UncheckedAccount,

    #[account(executable)]
    pub mining_program: Program<coremine_program::NativeMiningProgram>,
}
