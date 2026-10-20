//! The shape of a Mine transaction around its epoch-advance prefix: the
//! relative positions every instruction-inspecting rule uses, the prefix checks
//! and the readonly check step. The rules that read the other positions live
//! with what they authorize: the Ed25519 consent at -2 and the PDA handoff at
//! +1/+2 in `admission`, the PDA pre-work receipt's controller in `pda_prework`.
//!
//! A Mine action executes top level, immediately after an `advance_epoch` or
//! `check_epoch_advance` step for the same currency, so the action and the
//! epoch step see one Clock. Positions are relative to the current instruction:
//!
//! | position | instruction                                                      |
//! |----------|------------------------------------------------------------------|
//! | -2       | Ed25519 recipient consent, or the controller of a PDA handoff     |
//! | -1       | the epoch-advance prefix                                          |
//! |  0       | the action                                                        |
//! | +1, +2   | after a PDA handoff: the readonly check, then the admission       |
use crate::MiningError;
use anchor_lang::{
    address,
    pinocchio::sysvars::instructions::{Instructions, IntrospectedInstruction},
    prelude::*,
    Discriminator,
};

/// The epoch-advance prefix, immediately before the action.
pub(crate) const PREFIX: i64 = -1;
/// The instruction before the prefix: Ed25519 consent or a PDA controller.
pub(crate) const BEFORE_PREFIX: i64 = -2;
/// After a PDA handoff (the controller's CPI): its readonly check step.
pub(crate) const HANDOFF_CHECK: i64 = 1;
/// After a PDA handoff: the admission it authorizes.
pub(crate) const HANDOFF_ADMISSION: i64 = 2;

/// The currency's position in `advance_epoch`'s accounts (after the payer).
pub(crate) const ADVANCE_CURRENCY: usize = 1;
/// The currency's position in `check_epoch_advance`'s accounts.
pub(crate) const CHECK_CURRENCY: usize = 0;
/// `check_epoch_advance`'s latest-epoch slot (the program ID when absent).
pub(crate) const CHECK_LATEST_EPOCH: usize = 1;
/// `check_epoch_advance`'s SlotHashes slot.
pub(crate) const CHECK_SLOT_HASHES: usize = 2;
/// `check_epoch_advance`'s account count.
pub(crate) const CHECK_ACCOUNTS: usize = 3;

pub(crate) const SLOT_HASHES: Address = address!("SysvarS1otHashes111111111111111111111111111");

/// Prefix and action execute atomically against one Clock. Require the
/// current instruction to be a top-level Mine instruction and the immediately
/// preceding one to be the currency's epoch step, not an arbitrary earlier one.
pub fn require_advance(currency: &Address, instructions: &UncheckedAccount) -> Result<()> {
    let history = Instructions::try_from(instructions.as_ref())?;
    let current = history.get_instruction_relative(0)?;
    require!(
        current.get_program_id() == &crate::ID,
        MiningError::EpochAdvanceRequired
    );
    previous_advance(&history, currency)
}

/// The immediately preceding instruction is the currency's epoch step. A PDA
/// handoff or receipt, which runs inside its controller's CPI, checks this
/// alone: the current top-level instruction is then the controller's.
pub(crate) fn previous_advance<T: core::ops::Deref<Target = [u8]>>(
    history: &Instructions<T>,
    currency: &Address,
) -> Result<()> {
    let previous = history
        .get_instruction_relative(PREFIX)
        .map_err(|_| MiningError::EpochAdvanceRequired)?;
    require!(
        previous.get_program_id() == &crate::ID,
        MiningError::EpochAdvanceRequired
    );
    let position =
        if previous.get_instruction_data() == crate::instruction::AdvanceEpoch::DISCRIMINATOR {
            ADVANCE_CURRENCY
        } else if previous.get_instruction_data()
            == crate::instruction::CheckEpochAdvance::DISCRIMINATOR
        {
            CHECK_CURRENCY
        } else {
            return Err(MiningError::EpochAdvanceRequired.into());
        };
    require!(
        previous.get_instruction_account_at(position)?.key == *currency,
        MiningError::WrongDomain
    );
    Ok(())
}

/// `instruction` is the Mine's readonly `check_epoch_advance` with its exact
/// three accounts for `currency`; returns its latest-epoch account, which the
/// caller compares with the currency's canonical latest epoch.
pub(crate) fn readonly_check(
    instruction: &IntrospectedInstruction<'_>,
    currency: &Address,
) -> Result<Option<Address>> {
    Ok((instruction.get_program_id() == &crate::ID
        && instruction.get_instruction_data()
            == crate::instruction::CheckEpochAdvance::DISCRIMINATOR
        && instruction.num_account_metas() == CHECK_ACCOUNTS
        && instruction.get_instruction_account_at(CHECK_CURRENCY)?.key == *currency
        && instruction.get_instruction_account_at(CHECK_SLOT_HASHES)?.key == SLOT_HASHES)
        .then(|| instruction.get_instruction_account_at(CHECK_LATEST_EPOCH))
        .transpose()?
        .map(|account| account.key))
}

/// The account `check_epoch_advance` and `advance_epoch` take for an absent
/// latest epoch: the program ID sentinel, or else the latest epoch's PDA.
pub(crate) fn latest_epoch_slot(currency: &Address, latest_epoch: u64) -> Address {
    if latest_epoch == 0 {
        crate::ID
    } else {
        Address::find_program_address(
            &[b"native-epoch", currency.as_ref(), &latest_epoch.to_le_bytes()],
            &crate::ID,
        )
        .0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchor_lang::ToAccountMetas;

    /// The position constants match the generated account layouts.
    #[test]
    fn prefix_positions_match_the_generated_account_layouts() {
        let [a, b, c, d, e, f, g, h] = core::array::from_fn(|n| Address::new_from_array([n as u8 + 1; 32]));
        let advance = crate::accounts::AdvanceEpochAccountConstraints {
            payer: a,
            currency: b,
            latest_epoch: Some(c),
            next_epoch: d,
            last_seeded_epoch: Some(e),
            slot_hashes: f,
            system_program: g,
            mining_program: h,
        }
        .to_account_metas(None);
        assert_eq!(advance[ADVANCE_CURRENCY].pubkey, b);
        let check = crate::accounts::CheckEpochAdvanceAccountConstraints {
            currency: a,
            latest_epoch: Some(b),
            slot_hashes: c,
        }
        .to_account_metas(None);
        assert_eq!(check.len(), CHECK_ACCOUNTS);
        assert_eq!(check[CHECK_CURRENCY].pubkey, a);
        assert_eq!(check[CHECK_LATEST_EPOCH].pubkey, b);
        assert_eq!(check[CHECK_SLOT_HASHES].pubkey, c);
        let absent = crate::accounts::CheckEpochAdvanceAccountConstraints {
            currency: a,
            latest_epoch: None,
            slot_hashes: c,
        }
        .to_account_metas(None);
        assert_eq!(absent[CHECK_LATEST_EPOCH].pubkey, crate::ID);
    }
}
