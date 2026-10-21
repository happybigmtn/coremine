use crate::{NativeSupply, SupplyError, SupplySchedule, MINING_PROGRAM_ID, MINT_SEED_V2};
use anchor_lang::{prelude::*, CpiContext};
use anchor_spl::{
    mint, token,
    token_interface::{self, Mint, TokenAccount, TokenInterface},
};

const LAST_ERA: u64 = 76;

fn sum_budgets(budget: u64, eras: u64) -> Result<u128> {
    let mut sum = 0u128;
    for era in 0..eras.min(LAST_ERA) {
        let shifted = budget
            .checked_shr(u32::try_from(era).map_err(|_| SupplyError::ArithmeticOverflow)?)
            .unwrap_or(0);
        sum = sum
            .checked_add(u128::from(shifted))
            .ok_or(SupplyError::ArithmeticOverflow)?;
    }
    Ok(sum)
}

fn lifetime(schedule: &SupplySchedule) -> Result<u64> {
    require!(
        schedule.epoch_budget > 0 && schedule.work_window > 0 && schedule.era_length > 0,
        SupplyError::InvalidSchedule
    );
    require!(
        schedule.work_window <= i64::MAX as u64 && schedule.earliest_start <= i64::MAX as u64,
        SupplyError::InvalidSchedule
    );
    let timestamp =
        u64::try_from(Clock::get()?.unix_timestamp).map_err(|_| SupplyError::InvalidSchedule)?;
    let first_window = schedule
        .earliest_start
        .max(timestamp)
        .checked_add(schedule.work_window)
        .ok_or(SupplyError::ArithmeticOverflow)?;
    require!(
        first_window <= i64::MAX as u64,
        SupplyError::InvalidSchedule
    );
    require!(
        10u64.checked_pow(u32::from(schedule.decimals)).is_some(),
        SupplyError::InvalidSchedule
    );
    let mined = sum_budgets(schedule.epoch_budget, LAST_ERA)?
        .checked_mul(u128::from(schedule.era_length))
        .ok_or(SupplyError::ArithmeticOverflow)?;
    let total = mined
        .checked_add(u128::from(schedule.airdrop_ceiling))
        .ok_or(SupplyError::ArithmeticOverflow)?;
    require!(total <= u128::from(u64::MAX), SupplyError::AboveCeiling);
    u64::try_from(mined).map_err(|_| SupplyError::AboveCeiling.into())
}

/// Token-side clock bound uses immutable snapshots, never a mine-supplied count.
pub fn mined_ceiling(supply: &NativeSupply, timestamp: u64) -> Result<u64> {
    if timestamp < supply.earliest_start {
        return Ok(0);
    }
    let windows = timestamp
        .checked_sub(supply.earliest_start)
        .ok_or(SupplyError::ArithmeticOverflow)?
        .checked_div(supply.work_window)
        .ok_or(SupplyError::InvalidSchedule)?;
    let eras = windows
        .checked_div(supply.era_length)
        .ok_or(SupplyError::InvalidSchedule)?;
    if eras >= LAST_ERA {
        return Ok(supply.mined_lifetime);
    }
    let whole = sum_budgets(supply.epoch_budget, eras)?
        .checked_mul(u128::from(supply.era_length))
        .ok_or(SupplyError::ArithmeticOverflow)?;
    let remainder = windows
        .checked_rem(supply.era_length)
        .ok_or(SupplyError::InvalidSchedule)?;
    let budget = supply
        .epoch_budget
        .checked_shr(u32::try_from(eras).map_err(|_| SupplyError::ArithmeticOverflow)?)
        .unwrap_or(0);
    let total = whole
        .checked_add(
            u128::from(remainder)
                .checked_mul(u128::from(budget))
                .ok_or(SupplyError::ArithmeticOverflow)?,
        )
        .ok_or(SupplyError::ArithmeticOverflow)?;
    u64::try_from(total).map_err(|_| SupplyError::AboveCeiling.into())
}

pub fn initialize_supply_v2(
    context: &mut Context<InitializeSupplyV2AccountConstraints>,
    schedule: SupplySchedule,
) -> Result<()> {
    let mined_lifetime = lifetime(&schedule)?;
    let timestamp =
        u64::try_from(Clock::get()?.unix_timestamp).map_err(|_| SupplyError::InvalidSchedule)?;
    let supply = &mut context.accounts.supply;
    supply.currency = *context.accounts.currency.address();
    supply.mint = *context.accounts.mint.address();
    supply.epoch_budget = schedule.epoch_budget;
    supply.work_window = schedule.work_window;
    supply.era_length = schedule.era_length;
    // The clock ceiling counts windows from when the currency can first mine: never before it
    // exists. An earliest start already past would otherwise open the whole mined lifetime at
    // once to a faulty or upgraded mine (review finding G-1).
    supply.earliest_start = schedule.earliest_start.max(timestamp);
    supply.airdrop_ceiling = schedule.airdrop_ceiling;
    supply.mined_lifetime = mined_lifetime;
    supply.decimals = schedule.decimals;
    supply.bump = context.bumps.supply;
    Ok(())
}

pub fn mint_mined(context: &mut Context<MintMinedAccountConstraints>, amount: u64) -> Result<()> {
    let supply = &mut context.accounts.supply;
    let timestamp =
        u64::try_from(Clock::get()?.unix_timestamp).map_err(|_| SupplyError::InvalidSchedule)?;
    let ceiling = mined_ceiling(supply, timestamp)?;
    require!(ceiling > 0, SupplyError::BeforeFirstWindow);
    let after = supply
        .mined_total
        .checked_add(amount)
        .ok_or(SupplyError::AboveCeiling)?;
    require!(
        after <= ceiling && after <= supply.mined_lifetime,
        SupplyError::AboveCeiling
    );
    let supply_before = context.accounts.mint.supply();
    let destination_before = context.accounts.destination.amount();
    supply.mined_total = after;
    let bump = [supply.bump];
    let seeds = [
        b"native-supply".as_ref(),
        supply.currency.as_ref(),
        bump.as_ref(),
    ];
    token_interface::mint_to_checked(
        CpiContext::new_with_signer(
            context.accounts.token_program.address(),
            token_interface::MintToChecked {
                mint: context.accounts.mint.try_to_cpi_handle_mut()?,
                to: context.accounts.destination.try_to_cpi_handle_mut()?,
                authority: supply.to_cpi_handle(),
            },
            &[&seeds[..]],
        ),
        amount,
        supply.decimals,
    )?;
    context.accounts.mint.revalidate_after_cpi()?;
    context.accounts.destination.revalidate_after_cpi()?;
    require!(
        context.accounts.mint.supply()
            == supply_before
                .checked_add(amount)
                .ok_or(SupplyError::ArithmeticOverflow)?
            && context.accounts.destination.amount()
                == destination_before
                    .checked_add(amount)
                    .ok_or(SupplyError::ArithmeticOverflow)?,
        SupplyError::Conservation
    );
    Ok(())
}

#[derive(Accounts)]
#[instruction(founder: Address, identity: [u8;32], genesis: [u8;32], schedule: SupplySchedule)]
pub struct InitializeSupplyV2AccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    // Ownership alone permits externally signed accounts. Canonical PDA seeds
    // additionally require this fixed Mine program to sign for its own currency.
    #[account(owner=MINING_PROGRAM_ID,seeds=[b"native-currency",founder.as_ref(),&identity],bump,seeds::program=MINING_PROGRAM_ID)]
    pub currency: Signer,

    #[account(init,payer=payer,seeds=[b"native-supply",currency.address().as_ref()],bump)]
    pub supply: Account<NativeSupply>,

    // The Gate derives/signs initialization of its mint; callers supply no mint key.
    // The version, Gate program, currency and immutable genesis identify this mint.
    #[account(init,payer=payer,seeds=[MINT_SEED_V2,currency.address().as_ref(),&genesis],bump,mint::authority=supply,mint::decimals=schedule.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,

    pub token_program: Interface<'static, TokenInterface>,

    pub system_program: Program<System>,
}

#[derive(Accounts)]
pub struct MintMinedAccountConstraints {
    #[account(address=supply.currency,owner=MINING_PROGRAM_ID)]
    pub currency: Signer,

    #[account(mut,seeds=[b"native-supply",currency.address().as_ref()],bump=supply.bump)]
    pub supply: Account<NativeSupply>,

    #[account(mut,address=supply.mint,mint::authority=supply,mint::decimals=supply.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,

    #[account(mut,token::mint=mint,token::token_program=token_program)]
    pub destination: InterfaceAccount<TokenAccount>,

    pub token_program: Interface<'static, TokenInterface>,
}
