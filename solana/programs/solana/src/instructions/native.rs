use super::epoch_hash::{starting_hash, StartingHash};
use crate::{
    state::native::*,
    verifier::{self, layout},
    MiningError,
};
use anchor_lang::{address, prelude::*, AnchorAccount, CpiContext, InstructionData};
use anchor_spl::{
    mint,
    token_interface::{Mint, TokenAccount, TokenInterface},
};
use coremine_token_gate as gate;
use crypto_bigint::U2048;
use gate::instructions::{
    __cpi_accounts_initializesupplyv2accountconstraints::InitializeSupplyV2AccountConstraints as InitializeSupplyCpi,
    __cpi_accounts_mintminedaccountconstraints::MintMinedAccountConstraints as MintMinedCpi,
};

const LAST_ERA: u64 = 76;
const NATIVE_MAX: u64 = i64::MAX as u64;

pub(crate) fn now() -> Result<u64> {
    u64::try_from(Clock::get()?.unix_timestamp).map_err(|_| MiningError::ClockOutOfRange.into())
}
fn deadline(start: u64, work: u64, proof: u64) -> Result<(u64, u64)> {
    let commit = start
        .checked_add(work)
        .ok_or(MiningError::IntegerOverflow)?;
    let end = commit
        .checked_add(proof)
        .ok_or(MiningError::IntegerOverflow)?;
    require!(end <= NATIVE_MAX, MiningError::ClockOutOfRange);
    Ok((commit, end))
}
pub(crate) fn word(number: u64) -> [u8; 32] {
    let mut result = [0u8; 32];
    result[24..].copy_from_slice(&number.to_be_bytes());
    result
}
fn nonempty_text(bytes: &[u8]) -> Result<()> {
    let end = bytes
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(bytes.len());
    require!(
        end > 0 && bytes[end..].iter().all(|value| *value == 0),
        MiningError::InvalidConfiguration
    );
    require!(
        core::str::from_utf8(&bytes[..end]).is_ok(),
        MiningError::InvalidConfiguration
    );
    Ok(())
}
fn lifetime(parameters: &CurrencyParameters) -> Result<u64> {
    require!(
        parameters.epoch_budget > 0 && parameters.era_length > 0,
        MiningError::InvalidConfiguration
    );
    require!(
        parameters.squarings > 0
            && parameters.squarings <= NATIVE_MAX
            && parameters.work_window > 0
            && parameters.proof_window > 0
            && parameters.work_window <= NATIVE_MAX
            && parameters.proof_window <= NATIVE_MAX,
        MiningError::InvalidConfiguration
    );
    require!(
        parameters.modulus[0] & 128 != 0 && parameters.modulus[255] & 1 == 1,
        MiningError::InvalidConfiguration
    );
    require!(
        10u64.checked_pow(u32::from(parameters.decimals)).is_some(),
        MiningError::InvalidConfiguration
    );
    nonempty_text(&parameters.name)?;
    nonempty_text(&parameters.symbol)?;
    deadline(
        parameters.earliest_start.max(now()?),
        parameters.work_window,
        parameters.proof_window,
    )?;
    let mut sum = 0u128;
    for era in 0..LAST_ERA {
        let budget = parameters
            .epoch_budget
            .checked_shr(u32::try_from(era).map_err(|_| MiningError::IntegerOverflow)?)
            .unwrap_or(0);
        sum = sum
            .checked_add(u128::from(budget))
            .ok_or(MiningError::IntegerOverflow)?;
    }
    let mined = sum
        .checked_mul(u128::from(parameters.era_length))
        .ok_or(MiningError::IntegerOverflow)?;
    let combined = mined
        .checked_add(u128::from(parameters.airdrop_ceiling))
        .ok_or(MiningError::IntegerOverflow)?;
    require!(
        combined <= u128::from(u64::MAX),
        MiningError::SupplyExceeded
    );
    u64::try_from(mined).map_err(|_| MiningError::SupplyExceeded.into())
}

pub fn create_currency_v2(
    context: &mut Context<CreateCurrencyV2AccountConstraints>,
    parameters: CurrencyParameters,
) -> Result<()> {
    let mined_lifetime = lifetime(&parameters)?;
    let currency = &mut context.accounts.currency;
    currency.founder = *context.accounts.payer.address();
    currency.identity = parameters.identity;
    currency.genesis = parameters.genesis;
    currency.name = parameters.name;
    currency.symbol = parameters.symbol;
    currency.modulus = parameters.modulus;
    currency.mint = *context.accounts.mint.address();
    currency.supply = *context.accounts.supply.address();
    currency.epoch_budget = parameters.epoch_budget;
    currency.era_length = parameters.era_length;
    currency.squarings = parameters.squarings;
    currency.work_window = parameters.work_window;
    currency.proof_window = parameters.proof_window;
    currency.earliest_start = parameters.earliest_start;
    currency.airdrop_ceiling = parameters.airdrop_ceiling;
    currency.mined_lifetime = mined_lifetime;
    currency.bump = context.bumps.currency;
    currency.decimals = parameters.decimals;
    let founder = currency.founder;
    let identity = currency.identity;
    let bump = [currency.bump];
    let authority_seeds = [
        b"native-currency".as_ref(),
        founder.as_ref(),
        identity.as_ref(),
        bump.as_ref(),
    ];
    CpiContext::new_with_signer(
        &gate::ID,
        InitializeSupplyCpi {
            payer: context.accounts.payer.try_to_cpi_handle_mut()?,
            currency: currency.to_cpi_handle(),
            supply: context.accounts.supply.try_to_cpi_handle_mut()?,
            mint: context.accounts.mint.try_to_cpi_handle_mut()?,
            token_program: context.accounts.token_program.to_cpi_handle(),
            system_program: context.accounts.system_program.to_cpi_handle(),
        },
        &[&authority_seeds[..]],
    )
    .invoke(
        &gate::instruction::InitializeSupplyV2 {
            founder,
            identity,
            genesis: parameters.genesis,
            schedule: gate::SupplySchedule {
                epoch_budget: parameters.epoch_budget,
                work_window: parameters.work_window,
                era_length: parameters.era_length,
                earliest_start: parameters.earliest_start,
                airdrop_ceiling: parameters.airdrop_ceiling,
                decimals: parameters.decimals,
            },
        }
        .data(),
    )?;
    let supply = Account::<gate::NativeSupply>::load(*context.accounts.supply.account())?;
    let mint = InterfaceAccount::<Mint>::load(*context.accounts.mint.account())?;
    require!(
        supply.currency == *currency.address()
            && supply.mint == currency.mint
            && supply.epoch_budget == currency.epoch_budget
            && supply.work_window == currency.work_window
            && supply.era_length == currency.era_length
            && supply.earliest_start == currency.earliest_start
            && supply.airdrop_ceiling == currency.airdrop_ceiling
            && supply.mined_lifetime == mined_lifetime
            && supply.decimals == currency.decimals
            && supply.mined_total == 0
            && mint.supply() == 0,
        MiningError::TokenConservation
    );
    Ok(())
}

#[derive(Accounts)]
#[instruction(parameters: CurrencyParameters)]
pub struct CreateCurrencyV2AccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(init, payer=payer, seeds=[b"native-currency",payer.address().as_ref(),&parameters.identity],bump)]
    pub currency: Account<NativeCurrency>,
    // The Gate enforces its versioned currency/genesis mint PDA during CPI.
    /// CHECK: initialized/validated by the fixed Gate, then loaded as Mint above.
    #[account(mut)]
    pub mint: UncheckedAccount,
    /// CHECK: the gate CPI initializes and validates its fixed currency-bound PDA;
    /// the handler then loads and checks the actual typed state.
    #[account(mut)]
    pub supply: UncheckedAccount,
    pub token_gate_program: Program<gate::TokenGateProgram>,
    pub token_program: Interface<'static, TokenInterface>,
    pub system_program: Program<System>,
}

fn tagged(
    currency: &NativeCurrency,
    address: &Address,
    label: &[u8],
    fields: &[&[u8]],
) -> [u8; 32] {
    let mut parts = vec![
        label,
        currency.genesis.as_ref(),
        crate::ID.as_ref(),
        address.as_ref(),
    ];
    parts.extend_from_slice(fields);
    solana_keccak_hasher::hashv(&parts).to_bytes()
}
fn initial_digest(currency: &NativeCurrency, address: &Address, number: u64) -> [u8; 32] {
    tagged(
        currency,
        address,
        b"Coremine-solana-digest-v1",
        &[&word(number)],
    )
}
pub(crate) fn proof_window(epoch: &NativeEpoch) -> Result<()> {
    let time = now()?;
    require!(
        epoch.seed != [0; 32] && time >= epoch.commit_deadline && time < epoch.proof_deadline,
        MiningError::WrongWindow
    );
    Ok(())
}

pub fn start_epoch(context: &mut Context<StartEpochAccountConstraints>, number: u64) -> Result<()> {
    let currency_address = *context.accounts.currency.address();
    let currency = &mut context.accounts.currency;
    let time = now()?;
    require!(time >= currency.earliest_start, MiningError::WrongWindow);
    require!(
        number
            == currency
                .latest_epoch
                .checked_add(1)
                .ok_or(MiningError::IntegerOverflow)?,
        MiningError::WrongDomain
    );
    if currency.latest_epoch > 0 {
        let previous = context
            .accounts
            .previous_epoch
            .as_ref()
            .ok_or(MiningError::WrongDomain)?;
        require!(
            previous.currency == currency_address && previous.number == currency.latest_epoch,
            MiningError::WrongDomain
        );
        let hash_expired = time < previous.commit_deadline
            && previous.seed == [0; 32]
            && matches!(
                starting_hash(
                    &context.accounts.slot_hashes,
                    previous.start_slot,
                    Clock::get()?.slot
                )?,
                StartingHash::Expired
            );
        require!(
            time >= previous.commit_deadline || hash_expired,
            MiningError::WrongWindow
        );
    } else {
        require!(
            context.accounts.previous_epoch.is_none(),
            MiningError::WrongDomain
        );
    }
    let (previous_seed, previous_digest) = if currency.last_seeded_epoch > 0 {
        let last = context
            .accounts
            .last_seeded_epoch
            .as_ref()
            .ok_or(MiningError::WrongDomain)?;
        require!(
            last.currency == currency_address
                && last.number == currency.last_seeded_epoch
                && last.seed != [0; 32],
            MiningError::WrongDomain
        );
        (last.seed, last.digest)
    } else {
        require!(
            context.accounts.last_seeded_epoch.is_none(),
            MiningError::WrongDomain
        );
        ([0; 32], initial_digest(currency, &currency_address, 0))
    };
    let (commit_deadline, proof_deadline) =
        deadline(time, currency.work_window, currency.proof_window)?;
    let place = currency
        .seeded_count
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    let era = place
        .checked_sub(1)
        .ok_or(MiningError::IntegerOverflow)?
        .checked_div(currency.era_length)
        .ok_or(MiningError::InvalidConfiguration)?;
    let budget = if era < LAST_ERA {
        currency
            .epoch_budget
            .checked_shr(u32::try_from(era).map_err(|_| MiningError::IntegerOverflow)?)
            .unwrap_or(0)
    } else {
        0
    };
    let epoch = &mut context.accounts.epoch;
    epoch.currency = currency_address;
    epoch.number = number;
    epoch.start_slot = Clock::get()?.slot;
    epoch.start_time = time;
    epoch.commit_deadline = commit_deadline;
    epoch.proof_deadline = proof_deadline;
    epoch.budget = budget;
    epoch.digest = initial_digest(currency, &currency_address, number);
    epoch.previous_seed = previous_seed;
    epoch.previous_digest = previous_digest;
    epoch.rent_recipient = *context.accounts.payer.address();
    epoch.bump = context.bumps.epoch;
    currency.latest_epoch = number;
    Ok(())
}

pub fn fix_seed(context: &mut Context<FixSeedAccountConstraints>) -> Result<()> {
    let currency_address = *context.accounts.currency.address();
    let currency = &mut context.accounts.currency;
    let epoch = &mut context.accounts.epoch;
    require!(epoch.currency == currency_address, MiningError::WrongDomain);
    if epoch.seed != [0; 32] {
        return Ok(());
    }
    require!(
        epoch.number == currency.latest_epoch,
        MiningError::WrongDomain
    );
    require!(
        now()? < epoch.commit_deadline && Clock::get()?.slot > epoch.start_slot,
        MiningError::WrongWindow
    );
    let hash = match starting_hash(
        &context.accounts.slot_hashes,
        epoch.start_slot,
        Clock::get()?.slot,
    )? {
        StartingHash::Available(hash) => hash,
        _ => return Err(MiningError::SeedUnavailable.into()),
    };
    epoch.seed = tagged(
        currency,
        &currency_address,
        b"Coremine-solana-seed-v1",
        &[
            &word(epoch.number),
            &epoch.previous_seed,
            &epoch.previous_digest,
            &hash,
        ],
    );
    currency.seeded_count = currency
        .seeded_count
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    currency.last_seeded_epoch = epoch.number;
    Ok(())
}

pub fn record_commitment(
    context: &mut Context<RecordCommitmentAccountConstraints>,
    value: [u8; 32],
) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let epoch_address = *context.accounts.epoch.address();
    let epoch = &mut context.accounts.epoch;
    require!(
        epoch.currency == *context.accounts.currency.address(),
        MiningError::WrongDomain
    );
    require!(
        epoch.seed != [0; 32] && now()? < epoch.commit_deadline,
        MiningError::WrongWindow
    );
    let commitment = &mut context.accounts.commitment;
    if commitment.registered == 1 {
        require!(
            commitment.epoch == epoch_address && commitment.value == value,
            MiningError::WrongDomain
        );
        return Ok(());
    }
    commitment.currency = *context.accounts.currency.address();
    commitment.epoch = epoch_address;
    commitment.value = value;
    commitment.registered = 1;
    commitment.expires = epoch.proof_deadline;
    commitment.rent_recipient = *context.accounts.payer.address();
    commitment.bump = context.bumps.commitment;
    epoch.digest = solana_keccak_hasher::hashv(&[&epoch.digest, &[0], &value]).to_bytes();
    Ok(())
}

#[derive(Accounts)]
#[instruction(number: u64)]
pub struct StartEpochAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    #[account(mut,seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(init,payer=payer,seeds=[b"native-epoch",currency.address().as_ref(),&number.to_le_bytes()],bump)]
    pub epoch: Account<NativeEpoch>,
    pub previous_epoch: Option<Account<NativeEpoch>>,
    pub last_seeded_epoch: Option<Account<NativeEpoch>>,
    /// CHECK: canonical retained block hashes establish early seed expiry.
    #[account(address=address!("SysvarS1otHashes111111111111111111111111111"))]
    pub slot_hashes: UncheckedAccount,
    pub system_program: Program<System>,
}
#[derive(Accounts)]
pub struct FixSeedAccountConstraints {
    #[account(mut,seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    /// CHECK: canonical SlotHashes sysvar identity is enforced; bytes are bounded and parsed above.
    #[account(address=address!("SysvarS1otHashes111111111111111111111111111"))]
    pub slot_hashes: UncheckedAccount,
}
#[derive(Accounts)]
#[instruction(value: [u8;32])]
pub struct RecordCommitmentAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(init_if_needed,payer=payer,seeds=[b"native-commit",epoch.address().as_ref(),&value],bump)]
    pub commitment: Account<NativeCommitment>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}

pub fn native_transcript(
    currency: &Address,
    epoch: &Address,
    recipient: &Address,
    hint: u16,
    data: &[u8],
) -> [u8; 32] {
    solana_keccak_hasher::hashv(&[
        b"Coremine-solana-proof-v1",
        crate::ID.as_ref(),
        currency.as_ref(),
        epoch.as_ref(),
        recipient.as_ref(),
        &hint.to_be_bytes(),
        data,
    ])
    .to_bytes()
}
fn validate_native_binding(
    state: &NativeVerification,
    currency: &NativeCurrency,
    epoch: &NativeEpoch,
    currency_address: &Address,
    epoch_address: &Address,
) -> Result<()> {
    require!(
        state.currency == *currency_address
            && state.epoch == *epoch_address
            && epoch.currency == *currency_address
            && state.number == epoch.number
            && state.seed == epoch.seed,
        MiningError::WrongDomain
    );
    let data = &state.core.data;
    require!(
        data[layout::native::GENESIS] == currency.genesis
            && data[layout::native::CURRENCY] == currency_address.as_ref()[..]
            && data[layout::native::RECIPIENT] == state.recipient.as_ref()[..],
        MiningError::WrongDomain
    );
    require!(
        data[layout::MODULUS].iter().rev().eq(currency.modulus.iter()),
        MiningError::WrongDomain
    );
    require!(
        verifier::squarings(data) == currency.squarings,
        MiningError::WrongDomain
    );
    require!(
        native_transcript(
            currency_address,
            epoch_address,
            &state.recipient,
            state.hint,
            data
        ) == state.core.transcript,
        MiningError::WrongDomain
    );
    let modulus_id = solana_keccak_hasher::hash(&currency.modulus);
    let number = word(epoch.number);
    let work = word(currency.squarings);
    let common = [
        modulus_id.as_ref(),
        number.as_ref(),
        epoch.seed.as_ref(),
        work.as_ref(),
        state.recipient.as_ref(),
    ];
    let hash = tagged(
        currency,
        currency_address,
        b"Coremine-solana-base-v1",
        &common,
    );
    let base = verifier::base_from_hash(&data[layout::MODULUS], &hash)?;
    require!(
        base > U2048::ONE && base == U2048::from_le_slice(&data[layout::BASE]),
        MiningError::WrongDomain
    );
    let mut g = data[layout::BASE].to_vec();
    g.reverse();
    let mut y = data[layout::RESULT].to_vec();
    y.reverse();
    let hint = state.hint.to_be_bytes();
    let mut fields = common.to_vec();
    fields.extend([g.as_slice(), y.as_slice(), hint.as_ref()]);
    let mut candidate = tagged(
        currency,
        currency_address,
        b"Coremine-solana-prime-v1",
        &fields,
    );
    candidate[0] |= 128;
    candidate[31] |= 3;
    candidate.reverse();
    require!(data[layout::PRIME] == candidate, MiningError::InvalidPrime);
    Ok(())
}

pub fn begin_native_proof(
    context: &mut Context<BeginNativeProofAccountConstraints>,
    transcript: [u8; 32],
    recipient: Address,
    hint: u16,
) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        context.accounts.epoch.currency == *context.accounts.currency.address(),
        MiningError::WrongDomain
    );
    require!(recipient != Address::default(), MiningError::WrongDomain);
    proof_window(&context.accounts.epoch)?;
    let state = &mut context.accounts.verification;
    state.core.authority = *context.accounts.payer.address();
    state.core.transcript = transcript;
    state.currency = *context.accounts.currency.address();
    state.epoch = *context.accounts.epoch.address();
    state.recipient = recipient;
    state.seed = context.accounts.epoch.seed;
    state.number = context.accounts.epoch.number;
    state.expires = context.accounts.epoch.proof_deadline;
    state.rent_recipient = *context.accounts.payer.address();
    state.hint = hint;
    state.bump = context.bumps.verification;
    Ok(())
}
/// Appends `chunk` at `expected_offset`, which must equal the bytes already
/// written: a chunk retried after a lost reply is refused instead of being
/// appended a second time.
pub fn write_native_proof(
    context: &mut Context<WriteNativeProofAccountConstraints>,
    expected_offset: u64,
    chunk: Vec<u8>,
) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let state = &mut context.accounts.verification;
    require!(now()? < state.expires, MiningError::WrongWindow);
    require!(
        state.core.phase == verifier::phase::BIND && state.core.verified == 0,
        MiningError::AlreadyVerified
    );
    require!(
        state.core.length == expected_offset,
        MiningError::InvalidLength
    );
    let start = usize::try_from(state.core.length).map_err(|_| MiningError::InvalidLength)?;
    let end = start
        .checked_add(chunk.len())
        .ok_or(MiningError::InvalidLength)?;
    require!(
        !chunk.is_empty() && end <= state.core.data.len(),
        MiningError::InvalidLength
    );
    state.core.data[start..end].copy_from_slice(&chunk);
    state.core.length = u64::try_from(end).map_err(|_| MiningError::InvalidLength)?;
    Ok(())
}
pub fn advance_native_proof(
    context: &mut Context<AdvanceNativeProofAccountConstraints>,
    expected_sequence: u64,
) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    proof_window(&context.accounts.epoch)?;
    let currency_address = *context.accounts.currency.address();
    let epoch_address = *context.accounts.epoch.address();
    let state = &mut context.accounts.verification;
    require!(
        state.currency == currency_address
            && state.epoch == epoch_address
            && state.sequence == expected_sequence,
        MiningError::WrongDomain
    );
    require!(state.core.verified == 0, MiningError::AlreadyVerified);
    if state.core.phase == verifier::phase::BIND {
        verifier::begin(&mut state.core)?;
        validate_native_binding(
            state,
            &context.accounts.currency,
            &context.accounts.epoch,
            &currency_address,
            &epoch_address,
        )?;
    } else {
        verifier::advance(&mut state.core)?;
    }
    state.sequence = state
        .sequence
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    Ok(())
}
pub(crate) fn verified_work(
    currency: &NativeCurrency,
    epoch: &NativeEpoch,
    state: &NativeVerification,
    currency_address: &Address,
    epoch_address: &Address,
) -> Result<[u8; 32]> {
    proof_window(epoch)?;
    require!(
        state.currency == *currency_address
            && state.epoch == *epoch_address
            && state.seed == epoch.seed
            && state.number == epoch.number
            && state.core.verified == 1
            && state.core.phase == verifier::phase::VERIFIED,
        MiningError::InvalidProof
    );
    let mut result = state.core.data[layout::RESULT].to_vec();
    result.reverse();
    Ok(tagged(
        currency,
        currency_address,
        b"Coremine-solana-work-v1",
        &[&word(state.number), state.recipient.as_ref(), &result],
    ))
}
pub(crate) fn register_claim(
    currency_address: Address,
    epoch: &mut Account<NativeEpoch>,
    state: &NativeVerification,
    claim: &mut Account<NativeClaim>,
    payer: Address,
    bump: u8,
    admitted: u64,
) -> Result<()> {
    require!(claim.admitted == 0, MiningError::DuplicateClaim);
    epoch.count = epoch
        .count
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    claim.currency = currency_address;
    claim.epoch = *epoch.address();
    claim.recipient = state.recipient;
    claim.rent_recipient = payer;
    claim.expires = epoch.proof_deadline;
    claim.admitted = admitted;
    claim.bump = bump;
    Ok(())
}

pub fn admit_native_proof(context: &mut Context<AdmitNativeProofAccountConstraints>) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let currency_address = *context.accounts.currency.address();
    let epoch_address = *context.accounts.epoch.address();
    let state = &context.accounts.verification;
    let fingerprint = verified_work(
        &context.accounts.currency,
        &context.accounts.epoch,
        state,
        &currency_address,
        &epoch_address,
    )?;
    let value = solana_keccak_hasher::hashv(&[&fingerprint, &word(0), &[0u8; 32]]).to_bytes();
    require!(
        context.accounts.commitment.epoch == epoch_address
            && context.accounts.commitment.registered == 1
            && context.accounts.commitment.value == value,
        MiningError::CommitmentMissing
    );
    register_claim(
        currency_address,
        &mut context.accounts.epoch,
        state,
        &mut context.accounts.claim,
        *context.accounts.payer.address(),
        context.bumps.claim,
        1,
    )
}

pub(crate) fn mined_ceiling(currency: &NativeCurrency, time: u64) -> Result<u64> {
    if time < currency.earliest_start {
        return Ok(0);
    }
    let windows = time
        .checked_sub(currency.earliest_start)
        .ok_or(MiningError::IntegerOverflow)?
        .checked_div(currency.work_window)
        .ok_or(MiningError::InvalidConfiguration)?;
    let eras = windows
        .checked_div(currency.era_length)
        .ok_or(MiningError::InvalidConfiguration)?;
    let remainder = windows
        .checked_rem(currency.era_length)
        .ok_or(MiningError::InvalidConfiguration)?;
    let mut total = 0u128;
    for era in 0..eras.min(LAST_ERA) {
        let budget = currency
            .epoch_budget
            .checked_shr(u32::try_from(era).map_err(|_| MiningError::IntegerOverflow)?)
            .unwrap_or(0);
        total = total
            .checked_add(
                u128::from(budget)
                    .checked_mul(u128::from(currency.era_length))
                    .ok_or(MiningError::IntegerOverflow)?,
            )
            .ok_or(MiningError::IntegerOverflow)?;
    }
    if eras < LAST_ERA {
        let budget = currency
            .epoch_budget
            .checked_shr(u32::try_from(eras).map_err(|_| MiningError::IntegerOverflow)?)
            .unwrap_or(0);
        total = total
            .checked_add(
                u128::from(budget)
                    .checked_mul(u128::from(remainder))
                    .ok_or(MiningError::IntegerOverflow)?,
            )
            .ok_or(MiningError::IntegerOverflow)?;
    }
    u64::try_from(total).map_err(|_| MiningError::SupplyExceeded.into())
}
pub fn collect_native_claim(
    context: &mut Context<CollectNativeClaimAccountConstraints>,
) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let currency = &mut context.accounts.currency;
    let epoch = &mut context.accounts.epoch;
    let claim = &mut context.accounts.claim;
    require!(
        epoch.currency == *currency.address()
            && claim.currency == *currency.address()
            && claim.epoch == *epoch.address()
            && claim.admitted == 1,
        MiningError::WrongDomain
    );
    require!(
        now()? >= epoch.proof_deadline && epoch.seed != [0; 32],
        MiningError::NotFinal
    );
    require!(claim.collected == 0, MiningError::DuplicateClaim);
    let reward = epoch
        .budget
        .checked_div(epoch.count)
        .ok_or(MiningError::InvalidConfiguration)?;
    let supply_before = context.accounts.mint.supply();
    let recipient_before = context.accounts.destination.amount();
    let after = currency
        .mined_total
        .checked_add(reward)
        .ok_or(MiningError::SupplyExceeded)?;
    require!(
        after <= mined_ceiling(currency, now()?)? && after <= currency.mined_lifetime,
        MiningError::SupplyExceeded
    );
    currency.mined_total = after;
    claim.collected = 1;
    epoch.collected_count = epoch
        .collected_count
        .checked_add(1)
        .ok_or(MiningError::IntegerOverflow)?;
    if reward > 0 {
        let founder = currency.founder;
        let identity = currency.identity;
        let bump = [currency.bump];
        let authority_seeds = [
            b"native-currency".as_ref(),
            founder.as_ref(),
            identity.as_ref(),
            bump.as_ref(),
        ];
        CpiContext::new_with_signer(
            &gate::ID,
            MintMinedCpi {
                currency: currency.to_cpi_handle(),
                supply: context.accounts.supply.try_to_cpi_handle_mut()?,
                mint: context.accounts.mint.try_to_cpi_handle_mut()?,
                destination: context.accounts.destination.try_to_cpi_handle_mut()?,
                token_program: context.accounts.token_program.to_cpi_handle(),
            },
            &[&authority_seeds[..]],
        )
        .invoke(&gate::instruction::MintMined { amount: reward }.data())?;
        context.accounts.supply.revalidate_after_cpi()?;
    }
    context.accounts.mint.revalidate_after_cpi()?;
    context.accounts.destination.revalidate_after_cpi()?;
    require!(
        context.accounts.supply.mined_total == currency.mined_total
            && context.accounts.mint.supply().checked_sub(supply_before) == Some(reward)
            && context
                .accounts
                .destination
                .amount()
                .checked_sub(recipient_before)
                == Some(reward),
        MiningError::TokenConservation
    );
    Ok(())
}

#[derive(Accounts)]
#[instruction(transcript: [u8;32],recipient: Address,hint: u16)]
pub struct BeginNativeProofAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<NativeCurrency>,
    #[account(seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(init,payer=payer,seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),payer.address().as_ref(),&transcript],bump)]
    pub verification: Account<NativeVerification>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct WriteNativeProofAccountConstraints {
    #[account(address=verification.core.authority)]
    pub authority: Signer,
    #[account(mut,seeds=[b"native-proof",verification.currency.as_ref(),verification.epoch.as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
    #[account(address=verification.currency)]
    pub currency: Account<NativeCurrency>,
}
#[derive(Accounts)]
pub struct AdvanceNativeProofAccountConstraints {
    pub currency: Account<NativeCurrency>,
    #[account(seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(mut,seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct AdmitNativeProofAccountConstraints {
    #[account(mut)]
    pub payer: Signer,
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(seeds=[b"native-proof",currency.address().as_ref(),epoch.address().as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    #[account(seeds=[b"native-commit",epoch.address().as_ref(),&commitment.value],bump=commitment.bump)]
    pub commitment: Account<NativeCommitment>,
    #[account(init_if_needed,payer=payer,seeds=[b"native-claim",epoch.address().as_ref(),verification.recipient.as_ref()],bump)]
    pub claim: Account<NativeClaim>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
#[derive(Accounts)]
pub struct CollectNativeClaimAccountConstraints {
    // Payer may be the recipient. These two slots hold no deserialized data;
    // explicit aliasing cannot create duplicate mutable token/state wrappers.
    #[account(unsafe(dup))]
    pub payer: Signer,
    #[account(mut,seeds=[b"native-currency",currency.founder.as_ref(),&currency.identity],bump=currency.bump)]
    pub currency: Account<NativeCurrency>,
    #[account(mut,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    #[account(mut,seeds=[b"native-claim",epoch.address().as_ref(),claim.recipient.as_ref()],bump=claim.bump)]
    pub claim: Account<NativeClaim>,
    #[account(mut,address=currency.supply)]
    pub supply: Account<gate::NativeSupply>,
    pub token_gate_program: Program<gate::TokenGateProgram>,
    #[account(mut,address=currency.mint,mint::authority=supply,mint::decimals=currency.decimals,mint::token_program=token_program)]
    pub mint: InterfaceAccount<Mint>,
    /// CHECK: full32-byte immutable claim recipient determines the token owner.
    #[account(unsafe(dup),address=claim.recipient)]
    pub recipient: UncheckedAccount,
    #[account(init_if_needed,payer=payer,associated_token::mint=mint,associated_token::authority=recipient,associated_token::token_program=token_program)]
    pub destination: InterfaceAccount<TokenAccount>,
    pub token_program: Interface<'static, TokenInterface>,
    pub associated_token_program: Program<anchor_spl::associated_token::AssociatedToken>,
    pub system_program: Program<System>,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}

pub fn close_native_proof(context: &mut Context<CloseNativeProofAccountConstraints>) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    // The single refund Signer slot is the fixed original payer. This permits
    // owner cancellation/recovery without aliasing signer and refund wrappers.
    Ok(())
}

pub fn close_native_claim(context: &mut Context<CloseNativeClaimAccountConstraints>) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        (context.accounts.claim.admitted == 1 || context.accounts.claim.admitted == 2)
            && context.accounts.claim.collected == 1
            && now()? >= context.accounts.claim.expires,
        MiningError::NotFinal
    );
    Ok(())
}
pub fn close_native_commitment(
    context: &mut Context<CloseNativeCommitmentAccountConstraints>,
) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    require!(
        context.accounts.commitment.registered == 1
            && now()? >= context.accounts.commitment.expires,
        MiningError::NotFinal
    );
    Ok(())
}
pub fn close_native_epoch(context: &mut Context<CloseNativeEpochAccountConstraints>) -> Result<()> {
    super::advance::require_advance(
        context.accounts.currency.address(),
        &context.accounts.instructions,
    )?;
    let epoch = &context.accounts.epoch;
    let currency = &context.accounts.currency;
    require!(
        epoch.currency == *currency.address()
            && epoch.number != currency.latest_epoch
            && epoch.number != currency.last_seeded_epoch
            && now()? >= epoch.proof_deadline
            && epoch.collected_count == epoch.count,
        MiningError::NotFinal
    );
    Ok(())
}
#[derive(Accounts)]
pub struct CloseNativeProofAccountConstraints {
    #[account(mut,close=refund,seeds=[b"native-proof",verification.currency.as_ref(),verification.epoch.as_ref(),verification.core.authority.as_ref(),&verification.core.transcript],bump=verification.bump)]
    pub verification: Account<NativeVerification>,
    #[account(mut,address=verification.rent_recipient)]
    pub refund: Signer,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
    #[account(address=verification.currency)]
    pub currency: Account<NativeCurrency>,
}

#[derive(Accounts)]
pub struct CloseNativeClaimAccountConstraints {
    #[account(mut,close=refund,seeds=[b"native-claim",claim.epoch.as_ref(),claim.recipient.as_ref()],bump=claim.bump)]
    pub claim: Account<NativeClaim>,
    /// CHECK: fixed original rent recipient; this account receives lamports only.
    #[account(mut,address=claim.rent_recipient)]
    pub refund: UncheckedAccount,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
    #[account(address=claim.currency)]
    pub currency: Account<NativeCurrency>,
}
#[derive(Accounts)]
pub struct CloseNativeCommitmentAccountConstraints {
    #[account(mut,close=refund,seeds=[b"native-commit",commitment.epoch.as_ref(),&commitment.value],bump=commitment.bump)]
    pub commitment: Account<NativeCommitment>,
    /// CHECK: fixed original rent recipient; this account receives lamports only.
    #[account(mut,address=commitment.rent_recipient)]
    pub refund: UncheckedAccount,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
    #[account(address=commitment.currency)]
    pub currency: Account<NativeCurrency>,
}
#[derive(Accounts)]
pub struct CloseNativeEpochAccountConstraints {
    pub currency: Account<NativeCurrency>,
    #[account(mut,close=refund,seeds=[b"native-epoch",currency.address().as_ref(),&epoch.number.to_le_bytes()],bump=epoch.bump)]
    pub epoch: Account<NativeEpoch>,
    /// CHECK: fixed original rent recipient; this account receives lamports only.
    #[account(mut,address=epoch.rent_recipient)]
    pub refund: UncheckedAccount,
    /// CHECK: canonical runtime instructions authenticate the adjacent epoch step.
    #[account(address=address!("Sysvar1nstructions1111111111111111111111111"))]
    pub instructions: UncheckedAccount,
}
