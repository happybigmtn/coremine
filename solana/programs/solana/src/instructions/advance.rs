use super::{
    epoch_hash::{starting_hash, StartingHash},
    native::{
        __cpi_accounts_fixseedaccountconstraints::FixSeedAccountConstraints as FixSeedCpi,
        __cpi_accounts_startepochaccountconstraints::StartEpochAccountConstraints as StartEpochCpi,
    },
};
use crate::{state::native::*, MiningError};
use anchor_lang::{address, prelude::*, CpiContext, InstructionData};

enum Step {
    Nothing,
    FixSeed,
    StartEpoch,
    UnavailableHash,
    MalformedHistory,
}

#[event]
pub struct NativeAdvanceSkipped {
    pub currency: Address,
    pub epoch: u64,
    /// 1: missing/zero starting hash; 2: unreadable/malformed retained history.
    pub reason: u8,
}

fn plan(
    currency: &Account<NativeCurrency>,
    latest_epoch: Option<&Account<NativeEpoch>>,
    slot_hashes: &UncheckedAccount,
) -> Result<Step> {
    let clock = Clock::get()?;
    let time = u64::try_from(clock.unix_timestamp).map_err(|_| MiningError::ClockOutOfRange)?;
    if currency.latest_epoch == 0 {
        require!(latest_epoch.is_none(), MiningError::WrongDomain);
        return Ok(if time >= currency.earliest_start {
            Step::StartEpoch
        } else {
            Step::Nothing
        });
    }
    let latest = latest_epoch.ok_or(MiningError::WrongDomain)?;
    require!(
        latest.currency == *currency.address() && latest.number == currency.latest_epoch,
        MiningError::WrongDomain
    );
    if time >= latest.commit_deadline {
        return Ok(Step::StartEpoch);
    }
    if latest.seed != [0; 32] {
        return Ok(Step::Nothing);
    }
    Ok(
        match starting_hash(slot_hashes, latest.start_slot, clock.slot) {
            Ok(StartingHash::Pending) => Step::Nothing,
            Ok(StartingHash::Available(_)) => Step::FixSeed,
            Ok(StartingHash::Expired) => Step::StartEpoch,
            Ok(StartingHash::Unavailable) => Step::UnavailableHash,
            Err(_) => Step::MalformedHistory,
        },
    )
}

/// One step delegates mutation to the same start/seed handlers as explicit calls.
pub fn advance_epoch(context: &mut Context<AdvanceEpochAccountConstraints>) -> Result<()> {
    let accounts = &mut context.accounts;
    match plan(
        &accounts.currency,
        accounts.latest_epoch.as_ref(),
        &accounts.slot_hashes,
    )? {
        Step::Nothing => return Ok(()),
        step @ (Step::UnavailableHash | Step::MalformedHistory) => {
            let reason = if matches!(step, Step::MalformedHistory) {
                2
            } else {
                1
            };
            emit!(NativeAdvanceSkipped {
                currency: *accounts.currency.address(),
                epoch: accounts.currency.latest_epoch,
                reason
            });
            return Ok(());
        }
        Step::FixSeed => {
            let latest = accounts
                .latest_epoch
                .as_mut()
                .ok_or(MiningError::WrongDomain)?;
            CpiContext::new(
                &crate::ID,
                FixSeedCpi {
                    currency: accounts.currency.try_to_cpi_handle_mut()?,
                    epoch: latest.try_to_cpi_handle_mut()?,
                    slot_hashes: accounts.slot_hashes.to_cpi_handle(),
                },
            )
            .invoke(&crate::instruction::FixSeed {}.data())?;
        }
        Step::StartEpoch => {
            let number = accounts
                .currency
                .latest_epoch
                .checked_add(1)
                .ok_or(MiningError::IntegerOverflow)?;
            let previous = accounts
                .latest_epoch
                .as_ref()
                .map(ToCpiHandle::to_cpi_handle);
            // A last-seeded epoch may be the mutable latest epoch. Its typed
            // handle carries the framework's temporary CPI borrow relaxation.
            let last = if accounts.currency.last_seeded_epoch > 0
                && accounts.currency.last_seeded_epoch == accounts.currency.latest_epoch
            {
                accounts
                    .latest_epoch
                    .as_ref()
                    .map(ToCpiHandle::to_cpi_handle)
            } else {
                accounts
                    .last_seeded_epoch
                    .as_ref()
                    .map(ToCpiHandle::to_cpi_handle)
            };
            CpiContext::new(
                &crate::ID,
                StartEpochCpi {
                    payer: accounts.payer.try_to_cpi_handle_mut()?,
                    currency: accounts.currency.try_to_cpi_handle_mut()?,
                    epoch: accounts.next_epoch.try_to_cpi_handle_mut()?,
                    previous_epoch: previous,
                    last_seeded_epoch: last,
                    slot_hashes: accounts.slot_hashes.to_cpi_handle(),
                    system_program: accounts.system_program.to_cpi_handle(),
                },
            )
            .invoke(&crate::instruction::StartEpoch { number }.data())?;
        }
    }
    accounts.currency.revalidate_after_cpi()?;
    if let Some(latest) = accounts.latest_epoch.as_mut() {
        latest.revalidate_after_cpi()?;
    }
    Ok(())
}

#[derive(Accounts)]
pub struct AdvanceEpochAccountConstraints {
    #[account(mut)]
    pub payer: Signer,

    #[account(mut,seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,

    #[account(mut)]
    pub latest_epoch: Option<Account<NativeEpoch>>,

    /// CHECK: the delegated start handler validates the next epoch PDA before initialization.
    #[account(mut)]
    pub next_epoch: UncheckedAccount,

    /// Omit when it equals latest_epoch: its existing typed handle is reused.
    pub last_seeded_epoch: Option<Account<NativeEpoch>>,

    /// CHECK: only the canonical retained block hashes are accepted.
    #[account(address=address!("SysvarS1otHashes111111111111111111111111111"))]
    pub slot_hashes: UncheckedAccount,

    pub system_program: Program<System>,

    // Self-CPI needs this executable in the caller account list even when both
    // optional epochs are present (no program-ID sentinel then remains).
    #[account(executable)]
    pub mining_program: Program<NativeMiningProgram>,
}

/// A readonly equivalent of a no-op step; a due mutation must use advance_epoch.
pub fn check_epoch_advance(
    context: &mut Context<CheckEpochAdvanceAccountConstraints>,
) -> Result<()> {
    let accounts = &context.accounts;
    match plan(
        &accounts.currency,
        accounts.latest_epoch.as_ref(),
        &accounts.slot_hashes,
    )? {
        Step::FixSeed | Step::StartEpoch => Err(MiningError::EpochAdvanceRequired.into()),
        Step::Nothing => Ok(()),
        step => {
            emit!(NativeAdvanceSkipped {
                currency: *accounts.currency.address(),
                epoch: accounts.currency.latest_epoch,
                reason: if matches!(step, Step::MalformedHistory) {
                    2
                } else {
                    1
                },
            });
            Ok(())
        }
    }
}

#[derive(Accounts)]
pub struct CheckEpochAdvanceAccountConstraints {
    #[account(seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,

    pub latest_epoch: Option<Account<NativeEpoch>>,

    /// CHECK: only canonical retained block hashes are accepted.
    #[account(address=address!("SysvarS1otHashes111111111111111111111111111"))]
    pub slot_hashes: UncheckedAccount,
}

/// Prefix and action execute atomically against one Clock. Require the immediately
/// preceding authenticated instruction, not arbitrary earlier advance presence.
pub fn require_advance(currency: &Address, instructions: &UncheckedAccount) -> Result<()> {
    use anchor_lang::{pinocchio::sysvars::instructions::Instructions, Discriminator};
    let history = Instructions::try_from(instructions.as_ref())?;
    let current = history.get_instruction_relative(0)?;
    require!(
        current.get_program_id() == &crate::ID,
        MiningError::EpochAdvanceRequired
    );
    let previous = history
        .get_instruction_relative(-1)
        .map_err(|_| MiningError::EpochAdvanceRequired)?;
    require!(
        previous.get_program_id() == &crate::ID,
        MiningError::EpochAdvanceRequired
    );
    // Positions match the generated account layouts of the two prefix APIs.
    let position =
        if previous.get_instruction_data() == crate::instruction::AdvanceEpoch::DISCRIMINATOR {
            1
        } else if previous.get_instruction_data()
            == crate::instruction::CheckEpochAdvance::DISCRIMINATOR
        {
            0
        } else {
            return Err(MiningError::EpochAdvanceRequired.into());
        };
    require!(
        previous.get_instruction_account_at(position)?.key == *currency,
        MiningError::WrongDomain
    );
    Ok(())
}

/// The Anchor v2 program wrapper validates this fixed self-CPI target.
pub struct NativeMiningProgram;
impl anchor_lang::Id for NativeMiningProgram {
    fn id() -> Address {
        crate::ID
    }
}
