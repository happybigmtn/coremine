//! Model of the helper-PDA binding (`programs/solana/src/instructions/helper.rs`
//! and the `Authority` match in `admission.rs::admit`).
//!
//! Abstractions (FV-STATUS.md "Trust base"):
//! * Addresses are `u32`: the code only ever compares them for equality.
//! * `create_program_address(seeds, bump)` is modelled as an injective packing of
//!   `(currency, recipient, helper, bump)`: the proofs assume SHA-256 PDA
//!   derivation has no collisions between different seed tuples. The off-curve
//!   test (which can only make derivation fail, i.e. reject more) is ignored.
//! * An account passed as `Option<Account<NativeHelper>>` can hold ARBITRARY
//!   field values in the rejection proofs (stronger than reality, where only
//!   `register_helper` writes them).
//! * `consumed_handoff` and the Ed25519 precompile check are booleans.
use crate::{require, MiningError, Result};

pub type Address = u32;
pub const DEFAULT_ADDRESS: Address = 0;
/// `helper.rs::MAXIMUM_HELPER_SECONDS`: 30 days.
pub const MAXIMUM_HELPER_SECONDS: u64 = 30 * 24 * 60 * 60;

/// `NativeHelper` plus the account's own address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub address: u128,
    pub currency: Address,
    pub recipient: Address,
    pub helper: Address,
    pub expires: u64,
    pub max_claims: u64,
    pub used: u64,
    pub bump: u8,
}

/// `Address::create_program_address([b"native-helper", currency, recipient,
/// payer, bump], program_id)`, as an injective packing.
pub fn create_program_address(currency: Address, recipient: Address, helper: Address, bump: u8) -> Option<u128> {
    Some(((currency as u128) << 72) | ((recipient as u128) << 40) | ((helper as u128) << 8) | bump as u128)
}

/// `instructions::native::now`.
pub fn now(unix_timestamp: i64) -> Result<u64> {
    u64::try_from(unix_timestamp).map_err(|_| MiningError::ClockOutOfRange)
}

// MIRRORS helper.rs::check_helper
pub fn check_helper(
    record: Option<&Record>,
    currency: &Address,
    payer: &Address,
    recipient: &Address,
    unix_timestamp: i64,
) -> Result<()> {
    if payer == recipient {
        return Ok(());
    }
    let record = record.ok_or(MiningError::HelperNotAuthorized)?;
    require!(
        record.currency == *currency
            && record.recipient == *recipient
            && record.helper == *payer
            && create_program_address(*currency, *recipient, *payer, record.bump)
                .is_some_and(|address| address == record.address),
        MiningError::HelperNotAuthorized
    );
    require!(record.expires > now(unix_timestamp)?, MiningError::HelperExpired);
    Ok(())
}

// MIRRORS helper.rs::require_helper
pub fn require_helper(
    record: Option<&mut Record>,
    currency: &Address,
    payer: &Address,
    recipient: &Address,
    unix_timestamp: i64,
) -> Result<()> {
    check_helper(record.as_deref(), currency, payer, recipient, unix_timestamp)?;
    if payer == recipient {
        return Ok(());
    }
    let record = record.ok_or(MiningError::HelperNotAuthorized)?;
    require!(record.used < record.max_claims, MiningError::HelperQuotaExhausted);
    record.used = record
        .used
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    Ok(())
}

/// `begin_native_proof`'s authorization: `recipient != default`, then
/// `require_helper`.
// MIRRORS native.rs::begin_native_proof (authorization part)
pub fn begin_authorization(
    record: Option<&mut Record>,
    currency: &Address,
    payer: &Address,
    recipient: &Address,
    unix_timestamp: i64,
) -> Result<()> {
    require!(*recipient != DEFAULT_ADDRESS, MiningError::WrongDomain);
    require_helper(record, currency, payer, recipient, unix_timestamp)
}

/// `admission.rs::Authority`, with the consent proofs as booleans.
#[derive(Clone, Copy, Debug)]
pub enum Authority<'a> {
    /// No tip.
    Gift { helper: Option<&'a Record> },
    /// A tip authorized by the recipient key.
    Key { co_signer: Option<Address>, precompile_authorized: bool },
    /// A program recipient's consumed handoff.
    Pda { consumed_handoff_ok: bool },
}

/// The authority match of `admit`.
// MIRRORS admission.rs::admit (authority match)
pub fn admit_authorization(
    authority: Authority<'_>,
    currency: &Address,
    payer: &Address,
    proof_recipient: &Address,
    unix_timestamp: i64,
) -> Result<()> {
    match authority {
        Authority::Gift { helper } => {
            check_helper(helper, currency, payer, proof_recipient, unix_timestamp)?;
        }
        Authority::Key { co_signer, precompile_authorized } => {
            require!(
                payer == proof_recipient
                    || co_signer.is_some_and(|signer| signer == *proof_recipient)
                    || precompile_authorized,
                MiningError::TipNotAuthorized
            );
        }
        Authority::Pda { consumed_handoff_ok } => {
            require!(consumed_handoff_ok, MiningError::HelperNotAuthorized);
        }
    }
    Ok(())
}

/// The program-owned account at one helper address (`None` once closed).
#[derive(Clone, Copy, Debug)]
pub struct Store {
    pub slot: Option<Record>,
}
impl Store {
    pub fn load(&self, address: u128) -> Option<Record> {
        self.slot.filter(|record| record.address == address)
    }
}

// MIRRORS helper.rs::register_helper
pub fn register_helper(
    store: &mut Store,
    recipient: Address,
    currency: Address,
    helper: Address,
    expires: u64,
    max_claims: u64,
    unix_timestamp: i64,
    bump: u8,
) -> Result<()> {
    require!(helper != recipient && helper != DEFAULT_ADDRESS, MiningError::WrongDomain);
    let time = now(unix_timestamp)?;
    require!(
        expires > time
            && expires
                .checked_sub(time)
                .is_some_and(|span| span <= MAXIMUM_HELPER_SECONDS)
            && max_claims > 0,
        MiningError::HelperTermsInvalid
    );
    let address = create_program_address(currency, recipient, helper, bump).ok_or(MiningError::Constraint)?;
    // `init_if_needed`: an existing record at this address is overwritten.
    store.slot = Some(Record { address, currency, recipient, helper, expires, max_claims, used: 0, bump });
    Ok(())
}

/// `RevokeHelperAccountConstraints`: `recipient: Signer` with
/// `address = record.recipient`, the record's own seeds and bump, `close =
/// recipient`.
// MIRRORS helper.rs::RevokeHelperAccountConstraints
pub fn revoke_helper(store: &mut Store, signer: Address, record_address: u128) -> Result<()> {
    let record = store.load(record_address).ok_or(MiningError::Constraint)?;
    require!(signer == record.recipient, MiningError::Constraint);
    require!(
        create_program_address(record.currency, record.recipient, record.helper, record.bump)
            == Some(record.address),
        MiningError::Constraint
    );
    store.slot = None;
    Ok(())
}
