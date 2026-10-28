pub use anchor_lang::{
    bytemuck, prelude::Address, programs::System, Discriminator, Id, InstructionData,
    ToAccountMetas,
};
pub use anchor_v2_testing::{
    litesvm::LiteSVM, Keypair, Message, Signer, VersionedMessage, VersionedTransaction,
};
pub use serde_json::{json, Value};

pub fn parameters(identity: [u8; 32]) -> solana::CurrencyParameters {
    let vector: Value = serde_json::from_str(include_str!(
        "../../../../../docs/specs/perp-mining-vectors/vectors.json"
    ))
    .unwrap();
    let mut modulus = [0u8; 256];
    modulus.copy_from_slice(
        &hex::decode(
            vector["modulus"]["N"]
                .as_str()
                .unwrap()
                .trim_start_matches("0x"),
        )
        .unwrap(),
    );
    let mut name = [0u8; 64];
    name[..17].copy_from_slice(b"PRRP Solana Local");
    let mut symbol = [0u8; 16];
    symbol[..5].copy_from_slice(b"PRRPS");
    solana::CurrencyParameters {
        identity,
        genesis: [7; 32],
        name,
        symbol,
        modulus,
        decimals: 6,
        epoch_budget: 41_666_666_666,
        era_length: 3500,
        squarings: 1000,
        work_window: 10,
        proof_window: 14,
        earliest_start: 0,
        airdrop_ceiling: 15_350_877_192_982,
    }
}
pub fn mint_address(currency: Address, genesis: &[u8; 32]) -> Address {
    Address::find_program_address(
        &[
            coremine_token_gate::MINT_SEED_V2,
            currency.as_ref(),
            genesis,
        ],
        &coremine_token_gate::ID,
    )
    .0
}
pub fn supply_address(currency: Address) -> Address {
    Address::find_program_address(
        &[b"native-supply", currency.as_ref()],
        &coremine_token_gate::ID,
    )
    .0
}
pub fn currency_address(payer: &Keypair, parameters: &solana::CurrencyParameters) -> Address {
    Address::find_program_address(
        &[
            b"native-currency",
            payer.pubkey().as_ref(),
            &parameters.identity,
        ],
        &solana::id(),
    )
    .0
}
pub fn create(
    payer: &Keypair,
    mint: &Address,
    parameters: solana::CurrencyParameters,
) -> anchor_lang::solana_program::instruction::Instruction {
    create_for_token(payer, mint, parameters, anchor_spl::token::Token::id())
}
pub fn create_for_token(
    payer: &Keypair,
    mint: &Address,
    parameters: solana::CurrencyParameters,
    token_program: Address,
) -> anchor_lang::solana_program::instruction::Instruction {
    anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::CreateCurrencyV2 {
            parameters: parameters.clone(),
        }
        .data(),
        solana::accounts::CreateCurrencyV2AccountConstraints {
            payer: payer.pubkey(),
            currency: currency_address(payer, &parameters),
            mint: *mint,
            supply: supply_address(currency_address(payer, &parameters)),
            token_gate_program: coremine_token_gate::ID,
            token_program,
            system_program: System::id(),
        }
        .to_account_metas(None),
    )
}

pub use anchor_lang::solana_program::instruction::Instruction;
pub use solana_clock::Clock;
pub use solana_slot_hashes::SlotHashes;

pub fn ix(data: impl InstructionData, accounts: impl ToAccountMetas) -> Instruction {
    Instruction::new_with_bytes(solana::id(), &data.data(), accounts.to_account_metas(None))
}
pub fn automatic_prefix(
    svm: &LiteSVM,
    payer: &Keypair,
    instruction: &Instruction,
) -> Option<Instruction> {
    let index = [
        (solana::instruction::RecordCommitment::DISCRIMINATOR, 1),
        (solana::instruction::BeginNativeProof::DISCRIMINATOR, 1),
        (solana::instruction::WriteNativeProof::DISCRIMINATOR, 3),
        (solana::instruction::AdvanceNativeProof::DISCRIMINATOR, 0),
        (
            solana::instruction::AdvanceNativeProofBatch::DISCRIMINATOR,
            0,
        ),
        (solana::instruction::AdmitNativeProof::DISCRIMINATOR, 1),
        (solana::instruction::CollectNativeClaim::DISCRIMINATOR, 1),
        (solana::instruction::AdmitNativeTip::DISCRIMINATOR, 1),
        (solana::instruction::CollectNativeTip::DISCRIMINATOR, 1),
        (solana::instruction::CloseNativeTip::DISCRIMINATOR, 2),
        (solana::instruction::CloseNativeProof::DISCRIMINATOR, 3),
        (solana::instruction::CloseNativeClaim::DISCRIMINATOR, 3),
        (solana::instruction::CloseNativeCommitment::DISCRIMINATOR, 3),
        (solana::instruction::CloseNativeEpoch::DISCRIMINATOR, 0),
    ]
    .into_iter()
    .find(|(discriminator, _)| instruction.data.starts_with(discriminator))?
    .1;
    let currency = instruction.accounts[index].pubkey;
    let config: solana::NativeCurrency = state(svm, currency);
    let latest = (config.latest_epoch > 0).then(|| epoch_address(currency, config.latest_epoch));
    let last =
        (config.last_seeded_epoch > 0).then(|| epoch_address(currency, config.last_seeded_epoch));
    Some(advance_epoch_instruction(
        payer,
        currency,
        latest,
        config.latest_epoch.checked_add(1).unwrap(),
        last,
    ))
}
pub fn transaction(
    svm: &LiteSVM,
    payer: &Keypair,
    extra: Option<&Keypair>,
    instruction: Instruction,
) -> VersionedTransaction {
    let budget = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
        1_400_000,
    );
    let prefix = automatic_prefix(svm, payer, &instruction);
    let mut instructions = vec![budget];
    if let Some(prefix) = prefix {
        instructions.push(prefix);
    }
    instructions.push(instruction);
    let message = Message::new_with_blockhash(
        &instructions,
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    let mut signers = vec![payer];
    if let Some(extra) = extra {
        signers.push(extra);
    }
    VersionedTransaction::try_new(VersionedMessage::Legacy(message), &signers).unwrap()
}
pub fn send(
    svm: &mut LiteSVM,
    payer: &Keypair,
    extra: Option<&Keypair>,
    instruction: Instruction,
) -> u64 {
    // Each submitted transaction has a fresh recent blockhash. Arithmetic resume
    // additionally checks an onchain sequence rather than relying on signatures.
    svm.expire_blockhash();
    let instruction = with_helper_record(svm, payer, instruction);
    let stage = [
        (
            solana::instruction::CreateCurrencyV2::DISCRIMINATOR,
            "create_currency_v2",
        ),
        (
            solana::instruction::StartEpoch::DISCRIMINATOR,
            "start_epoch",
        ),
        (
            solana::instruction::AdvanceEpoch::DISCRIMINATOR,
            "advance_epoch",
        ),
        (solana::instruction::FixSeed::DISCRIMINATOR, "fix_seed"),
        (
            solana::instruction::RecordCommitment::DISCRIMINATOR,
            "record_commitment",
        ),
        (
            solana::instruction::BeginNativeProof::DISCRIMINATOR,
            "begin_native_proof",
        ),
        (
            solana::instruction::WriteNativeProof::DISCRIMINATOR,
            "write_native_proof",
        ),
        (
            solana::instruction::AdvanceNativeProof::DISCRIMINATOR,
            "advance_native_proof",
        ),
        (
            solana::instruction::AdmitNativeProof::DISCRIMINATOR,
            "admit_native_proof",
        ),
        (
            solana::instruction::AdmitNativeTip::DISCRIMINATOR,
            "admit_native_tip",
        ),
        (
            solana::instruction::CollectNativeTip::DISCRIMINATOR,
            "collect_native_tip",
        ),
        (
            solana::instruction::CloseNativeTip::DISCRIMINATOR,
            "close_native_tip",
        ),
        (
            solana::instruction::CollectNativeClaim::DISCRIMINATOR,
            "collect_native_claim",
        ),
        (
            solana::instruction::CloseNativeProof::DISCRIMINATOR,
            "close_native_proof",
        ),
        (
            solana::instruction::CloseNativeClaim::DISCRIMINATOR,
            "close_native_claim",
        ),
        (
            solana::instruction::CloseNativeCommitment::DISCRIMINATOR,
            "close_native_commitment",
        ),
        (
            solana::instruction::CloseNativeEpoch::DISCRIMINATOR,
            "close_native_epoch",
        ),
    ]
    .into_iter()
    .find(|(discriminator, _)| instruction.data.starts_with(discriminator))
    .map(|(_, stage)| stage)
    .unwrap_or("foreign_instruction");
    if automatic_prefix(svm, payer, &instruction).is_some() {
        let message = Message::new_with_blockhash(
            &[instruction.clone()],
            Some(&payer.pubkey()),
            &svm.latest_blockhash(),
        );
        let mut signers = vec![payer];
        if let Some(extra) = extra {
            signers.push(extra);
        }
        let raw =
            VersionedTransaction::try_new(VersionedMessage::Legacy(message), &signers).unwrap();
        let failure = svm.simulate_transaction(raw).unwrap_err();
        assert!(
            format!("{:?}", failure.err).contains("Custom(6017)"),
            "raw {stage} bypass: {failure:?}"
        );
        println!("{}", json!({"native_raw_bypass_refused":stage}));
    }
    let tx = transaction(svm, payer, extra, instruction);
    let bytes = wincode::serialize(&tx).unwrap().len();
    assert!(bytes <= 1232, "packet {bytes}");
    let writes: Vec<String> = if let VersionedMessage::Legacy(m) = &tx.message {
        m.account_keys
            .iter()
            .enumerate()
            .filter(|(i, _)| m.is_maybe_writable(*i, None))
            .map(|(_, a)| a.to_string())
            .collect()
    } else {
        unreachable!()
    };
    let measured = svm.send_transaction(tx).unwrap();
    println!(
        "{}",
        json!({"native_transaction":{"stage":stage,"compute_units":measured.compute_units_consumed,"packet_bytes":bytes,"loaded_account_bytes":measured.loaded_accounts_data_size,"fee_lamports":measured.fee,"writable_accounts":writes}})
    );
    measured.compute_units_consumed
}
/// Sends like [`send`] (no raw-bypass probe) and returns the program logs.
pub fn send_logs(svm: &mut LiteSVM, payer: &Keypair, instruction: Instruction) -> Vec<String> {
    svm.expire_blockhash();
    let tx = transaction(svm, payer, None, instruction);
    svm.send_transaction(tx).unwrap().logs
}
/// The `NativeTipCollected` events in `logs`, as
/// (recipient, recipient_paid, tip_paid, paid_to).
pub fn tip_collected_events(logs: &[String]) -> Vec<(Address, u64, u64, Address)> {
    use anchor_lang::Discriminator;
    logs.iter()
        .filter_map(|l| l.strip_prefix("Program data: "))
        .filter_map(|v| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, v).ok())
        .filter(|v| v.starts_with(solana::NativeTipCollected::DISCRIMINATOR))
        .map(|v| {
            let d = &v[solana::NativeTipCollected::DISCRIMINATOR.len()..];
            let addr = |o: usize| Address::from(<[u8; 32]>::try_from(&d[o..o + 32]).unwrap());
            let word = |o: usize| u64::from_le_bytes(d[o..o + 8].try_into().unwrap());
            // currency 0, epoch 32, recipient 64, recipient_paid 96, tip_paid 104, paid_to 112, collector 144
            (addr(64), word(96), word(104), addr(112))
        })
        .collect()
}
pub fn refuses(svm: &mut LiteSVM, payer: &Keypair, instruction: Instruction, code: u32) {
    svm.expire_blockhash();
    let instruction = with_helper_record(svm, payer, instruction);
    let tx = transaction(svm, payer, None, instruction);
    let failure = svm.send_transaction(tx).unwrap_err();
    println!(
        "{}",
        json!({"native_refusal":{"expected_custom_code":code,"error":format!("{:?}",failure.err),"compute_units":failure.meta.compute_units_consumed,"fee_lamports":failure.meta.fee}})
    );
    assert!(
        format!("{:?}", failure.err).contains(&format!("Custom({code})")),
        "{failure:?}"
    );
}
pub fn state<T: bytemuck::Pod>(svm: &LiteSVM, address: Address) -> T {
    *bytemuck::from_bytes(&svm.get_account(&address).unwrap().data[8..])
}
pub fn time(svm: &mut LiteSVM, timestamp: i64, slot: u64) {
    let mut clock: Clock = svm.get_sysvar();
    clock.unix_timestamp = timestamp;
    clock.slot = slot;
    svm.set_sysvar(&clock);
}
pub fn epoch_address(currency: Address, number: u64) -> Address {
    Address::find_program_address(
        &[b"native-epoch", currency.as_ref(), &number.to_le_bytes()],
        &solana::id(),
    )
    .0
}
pub fn claim_address(epoch: Address, recipient: Address) -> Address {
    Address::find_program_address(
        &[b"native-claim", epoch.as_ref(), recipient.as_ref()],
        &solana::id(),
    )
    .0
}
pub fn start(
    svm: &mut LiteSVM,
    payer: &Keypair,
    currency: Address,
    number: u64,
    previous: Option<Address>,
    last: Option<Address>,
) -> Address {
    let epoch = epoch_address(currency, number);
    send(
        svm,
        payer,
        None,
        ix(
            solana::instruction::StartEpoch { number },
            solana::accounts::StartEpochAccountConstraints {
                payer: payer.pubkey(),
                currency,
                epoch,
                previous_epoch: previous,
                last_seeded_epoch: last,
                slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                system_program: System::id(),
            },
        ),
    );
    epoch
}
pub fn seed(svm: &mut LiteSVM, payer: &Keypair, currency: Address, epoch: Address) {
    let e: solana::NativeEpoch = state(svm, epoch);
    time(svm, e.start_time as i64 + 1, e.start_slot + 1);
    let hashes = SlotHashes::new(&[(e.start_slot, [19u8; 32].into())]);
    svm.set_sysvar(&hashes);
    send(
        svm,
        payer,
        None,
        ix(
            solana::instruction::FixSeed {},
            solana::accounts::FixSeedAccountConstraints {
                currency,
                epoch,
                slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
            },
        ),
    );
}
pub struct Proof {
    pub data: Vec<u8>,
    pub hint: u16,
    pub commitment: [u8; 32],
    pub transcript: [u8; 32],
    pub address: Address,
    pub recipient: Address,
}
pub fn proof(
    svm: &LiteSVM,
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    recipient: Address,
) -> Proof {
    let c: solana::NativeCurrency = state(svm, currency);
    let e: solana::NativeEpoch = state(svm, epoch);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let statement = json!({"genesis":hex::encode(c.genesis),"program":hex::encode(solana::id()),"currency":hex::encode(currency),"modulus":hex::encode(c.modulus),"squarings":c.squarings,"epoch":e.number,"seed":hex::encode(e.seed),"recipient":hex::encode(recipient)});
    let path = std::env::temp_dir().join(format!(
        "coremine-native-{}-{}-{}-{}.json",
        std::process::id(),
        currency,
        epoch,
        recipient
    ));
    std::fs::write(&path, statement.to_string()).unwrap();
    let result = std::process::Command::new(root.join(".venv/bin/python"))
        .current_dir(&root)
        .args(["-B", "-m", "coremine.solana_reference"])
        .arg(&path)
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let generated: Value = serde_json::from_slice(&result.stdout).unwrap();
    let data = hex::decode(
        generated["proof_data"]
            .as_str()
            .unwrap()
            .trim_start_matches("0x"),
    )
    .unwrap();
    let hint = generated["hint"].as_u64().unwrap() as u16;
    let commitment = hex::decode(
        generated["commitment"]
            .as_str()
            .unwrap()
            .trim_start_matches("0x"),
    )
    .unwrap()
    .try_into()
    .unwrap();
    let transcript =
        solana::instructions::native::native_transcript(&currency, &epoch, &recipient, hint, &data);
    let address = Address::find_program_address(
        &[
            b"native-proof",
            currency.as_ref(),
            epoch.as_ref(),
            payer.pubkey().as_ref(),
            &transcript,
        ],
        &solana::id(),
    )
    .0;
    Proof {
        data,
        hint,
        commitment,
        transcript,
        address,
        recipient,
    }
}
pub fn commitment(
    svm: &mut LiteSVM,
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
) -> Address {
    let commitment = Address::find_program_address(
        &[b"native-commit", epoch.as_ref(), &p.commitment],
        &solana::id(),
    )
    .0;
    send(
        svm,
        payer,
        None,
        ix(
            solana::instruction::RecordCommitment {
                value: p.commitment,
            },
            solana::accounts::RecordCommitmentAccountConstraints {
                instructions: solana_sdk_ids::sysvar::instructions::id(),
                payer: payer.pubkey(),
                currency,
                epoch,
                commitment,
                system_program: System::id(),
            },
        ),
    );
    commitment
}
pub fn begin(payer: &Keypair, currency: Address, epoch: Address, p: &Proof) -> Instruction {
    begin_with(payer, currency, epoch, p, None)
}
/// `begin` naming the recipient's helper record, when the payer is not the recipient.
pub fn begin_with(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    helper: Option<Address>,
) -> Instruction {
    ix(
        solana::instruction::BeginNativeProof {
            transcript: p.transcript,
            recipient: p.recipient,
            hint: p.hint,
        },
        solana::accounts::BeginNativeProofAccountConstraints {
            helper,
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            payer: payer.pubkey(),
            currency,
            epoch,
            verification: p.address,
            system_program: System::id(),
        },
    )
}
pub fn upload(svm: &mut LiteSVM, payer: &Keypair, currency: Address, epoch: Address, p: &Proof) {
    upload_with(svm, payer, currency, epoch, p, None);
}
pub fn upload_with(
    svm: &mut LiteSVM,
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    helper: Option<Address>,
) {
    send(
        svm,
        payer,
        None,
        begin_with(payer, currency, epoch, p, helper),
    );
    let account = svm.get_account(&p.address).unwrap();
    println!(
        "{}",
        json!({"native_progress_account":{"address":p.address.to_string(),"bytes":account.data.len(),"rent_lamports":account.lamports}})
    );
    for (index, chunk) in p.data.chunks(256).enumerate() {
        send(
            svm,
            payer,
            None,
            ix(
                solana::instruction::WriteNativeProof {
                    expected_offset: 256 * index as u64,
                    chunk: chunk.to_vec(),
                },
                solana::accounts::WriteNativeProofAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    authority: payer.pubkey(),
                    verification: p.address,
                },
            ),
        );
    }
}
pub fn advance(
    currency: Address,
    epoch: Address,
    p: &Proof,
    expected_sequence: u64,
) -> Instruction {
    ix(
        solana::instruction::AdvanceNativeProof { expected_sequence },
        solana::accounts::AdvanceNativeProofAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            currency,
            epoch,
            verification: p.address,
        },
    )
}
pub fn admit(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    commitment: Address,
) -> Instruction {
    admit_with(payer, currency, epoch, p, commitment, None)
}
/// `admit` naming the recipient's helper record, when the payer is not the recipient.
pub fn admit_with(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    commitment: Address,
    helper: Option<Address>,
) -> Instruction {
    ix(
        solana::instruction::AdmitNativeProof {},
        solana::accounts::AdmitNativeProofAccountConstraints {
            helper,
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            payer: payer.pubkey(),
            currency,
            epoch,
            verification: p.address,
            commitment,
            claim: claim_address(epoch, p.recipient),
            system_program: System::id(),
        },
    )
}
pub fn destination_for_token(mint: Address, recipient: Address, token_program: Address) -> Address {
    Address::find_program_address(
        &[recipient.as_ref(), token_program.as_ref(), mint.as_ref()],
        &anchor_spl::associated_token::AssociatedToken::id(),
    )
    .0
}
pub fn collect_for_token(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    mint: Address,
    recipient: Address,
    token_program: Address,
) -> Instruction {
    ix(
        solana::instruction::CollectNativeClaim {},
        solana::accounts::CollectNativeClaimAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            payer: payer.pubkey(),
            currency,
            epoch,
            claim: claim_address(epoch, recipient),
            supply: supply_address(currency),
            token_gate_program: coremine_token_gate::ID,
            mint,
            recipient,
            destination: destination_for_token(mint, recipient, token_program),
            token_program,
            associated_token_program: anchor_spl::associated_token::AssociatedToken::id(),
            system_program: System::id(),
        },
    )
}

pub fn write_chunk(
    payer: &Keypair,
    currency: Address,
    p: &Proof,
    expected_offset: u64,
    chunk: &[u8],
) -> Instruction {
    ix(
        solana::instruction::WriteNativeProof {
            expected_offset,
            chunk: chunk.to_vec(),
        },
        solana::accounts::WriteNativeProofAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            currency,
            authority: payer.pubkey(),
            verification: p.address,
        },
    )
}
pub fn fix_seed_instruction(currency: Address, epoch: Address) -> Instruction {
    ix(
        solana::instruction::FixSeed {},
        solana::accounts::FixSeedAccountConstraints {
            currency,
            epoch,
            slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
        },
    )
}

pub fn advance_epoch_instruction(
    payer: &Keypair,
    currency: Address,
    latest: Option<Address>,
    next_number: u64,
    last_seeded: Option<Address>,
) -> Instruction {
    ix(
        solana::instruction::AdvanceEpoch {},
        solana::accounts::AdvanceEpochAccountConstraints {
            payer: payer.pubkey(),
            currency,
            latest_epoch: latest,
            next_epoch: epoch_address(currency, next_number),
            last_seeded_epoch: if last_seeded == latest {
                None
            } else {
                last_seeded
            },
            slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
            system_program: System::id(),
            mining_program: solana::id(),
        },
    )
}

pub fn raw_native_transaction(
    svm: &mut LiteSVM,
    payer: &Keypair,
    mut instructions: Vec<Instruction>,
) -> VersionedTransaction {
    svm.expire_blockhash();
    instructions.insert(
        0,
        solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
            1_400_000,
        ),
    );
    let message = Message::new_with_blockhash(
        &instructions,
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    VersionedTransaction::try_new(VersionedMessage::Legacy(message), &[payer]).unwrap()
}
pub fn record_value(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    value: [u8; 32],
) -> Instruction {
    ix(
        solana::instruction::RecordCommitment { value },
        solana::accounts::RecordCommitmentAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            commitment: Address::find_program_address(
                &[b"native-commit", epoch.as_ref(), &value],
                &solana::id(),
            )
            .0,
            system_program: System::id(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    )
}
pub fn raw_refuses(svm: &mut LiteSVM, payer: &Keypair, instructions: Vec<Instruction>, code: u32) {
    let transaction = raw_native_transaction(svm, payer, instructions);
    let failure = svm.send_transaction(transaction).unwrap_err();
    println!(
        "{}",
        json!({"native_atomic_refusal":{"expected":code,"error":format!("{:?}",failure.err),"units":failure.meta.compute_units_consumed}})
    );
    assert!(
        format!("{:?}", failure.err).contains(&format!("Custom({code})")),
        "{failure:?}"
    );
}
pub fn check_instruction(currency: Address, latest: Option<Address>) -> Instruction {
    ix(
        solana::instruction::CheckEpochAdvance {},
        solana::accounts::CheckEpochAdvanceAccountConstraints {
            currency,
            latest_epoch: latest,
            slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
        },
    )
}

pub fn tip_commitment_for_test(
    svm: &LiteSVM,
    currency: Address,
    epoch: Address,
    p: &Proof,
    tip: u64,
    payee: Option<Address>,
) -> [u8; 32] {
    let config: solana::NativeCurrency = state(svm, currency);
    let current: solana::NativeEpoch = state(svm, epoch);
    let mut word = [0u8; 32];
    word[24..].copy_from_slice(&current.number.to_be_bytes());
    let mut y = p.data[512..768].to_vec();
    y.reverse();
    let fingerprint = solana_keccak_hasher::hashv(&[
        b"Coremine-solana-work-v1",
        &config.genesis,
        solana::id().as_ref(),
        currency.as_ref(),
        &word,
        p.recipient.as_ref(),
        &y,
    ])
    .to_bytes();
    word[24..].copy_from_slice(&tip.to_be_bytes());
    solana_keccak_hasher::hashv(&[
        b"Coremine-solana-tip-v1",
        &fingerprint,
        &word,
        &[u8::from(payee.is_some())],
        payee.unwrap_or_default().as_ref(),
    ])
    .to_bytes()
}

pub fn tip_terms_address(claim: Address) -> Address {
    Address::find_program_address(&[solana::TIP_SEED, claim.as_ref()], &solana::id()).0
}
pub fn admit_tip(
    payer: &Keypair,
    authority: Option<Address>,
    currency: Address,
    epoch: Address,
    p: &Proof,
    commitment: Address,
    tip: u64,
    payee: Option<Address>,
) -> Instruction {
    let claim = claim_address(epoch, p.recipient);
    ix(
        solana::instruction::AdmitNativeTip { tip, payee },
        solana::accounts::AdmitNativeTipAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            verification: p.address,
            commitment,
            claim,
            tip_terms: tip_terms_address(claim),
            recipient_authority: authority,
            system_program: System::id(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    )
}
pub fn tip_ata(payer: &Keypair, owner: Address, mint: Address, token: Address) -> Instruction {
    use anchor_lang::solana_program::instruction::AccountMeta;
    Instruction {
        program_id: anchor_spl::associated_token::AssociatedToken::id(),
        data: vec![1],
        accounts: vec![
            AccountMeta::new(payer.pubkey(), true),
            AccountMeta::new(destination_for_token(mint, owner, token), false),
            AccountMeta::new_readonly(owner, false),
            AccountMeta::new_readonly(mint, false),
            AccountMeta::new_readonly(System::id(), false),
            AccountMeta::new_readonly(token, false),
        ],
    }
}
pub fn collect_tip(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    mint: Address,
    recipient: Address,
    paid_to: Address,
    token: Address,
) -> Instruction {
    let claim = claim_address(epoch, recipient);
    ix(
        solana::instruction::CollectNativeTip {},
        solana::accounts::CollectNativeTipAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            claim,
            tip_terms: tip_terms_address(claim),
            supply: supply_address(currency),
            token_gate_program: coremine_token_gate::ID,
            mint,
            destination: destination_for_token(mint, recipient, token),
            payee_destination: (paid_to != recipient)
                .then(|| destination_for_token(mint, paid_to, token)),
            token_program: token,
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    )
}
pub fn token_amount(svm: &LiteSVM, address: Address) -> u64 {
    u64::from_le_bytes(
        svm.get_account(&address).unwrap().data[64..72]
            .try_into()
            .unwrap(),
    )
}

pub fn consent_instruction(recipient: &Keypair, digest: &[u8; 32]) -> Instruction {
    solana_ed25519_program::new_ed25519_instruction_with_signature(
        digest,
        recipient.sign_message(digest).as_array(),
        recipient.pubkey().as_array(),
    )
}
pub fn detached_tip_transaction(
    svm: &LiteSVM,
    payer: &Keypair,
    consents: Vec<Instruction>,
    instruction: Instruction,
) -> VersionedTransaction {
    let mut instructions = vec![
        solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
            1_400_000,
        ),
    ];
    instructions.extend(consents);
    instructions.push(automatic_prefix(svm, payer, &instruction).unwrap());
    instructions.push(instruction);
    VersionedTransaction::try_new(
        VersionedMessage::Legacy(Message::new_with_blockhash(
            &instructions,
            Some(&payer.pubkey()),
            &svm.latest_blockhash(),
        )),
        &[payer],
    )
    .unwrap()
}

pub fn pda_tip_consent_address(claim: Address) -> Address {
    Address::find_program_address(
        &[solana::PDA_TIP_CONSENT_SEED, claim.as_ref()],
        &solana::id(),
    )
    .0
}
pub fn pda_tip_authorize(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    commitment: Address,
    tip: u64,
    payee: Option<Address>,
    sign_recipient: bool,
    catch_error: bool,
) -> Instruction {
    let claim = claim_address(epoch, p.recipient);
    let mut instruction = ix(
        solana::instruction::AuthorizeNativePdaTip { tip, payee },
        solana::accounts::AuthorizeNativePdaTipAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            verification: p.address,
            commitment,
            claim,
            tip_terms: tip_terms_address(claim),
            consent: pda_tip_consent_address(claim),
            recipient: p.recipient,
            system_program: System::id(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    );
    instruction.program_id = ADVANCE_PROXY;
    // The owned controller uses the same generated tip/payee wire followed by
    // two actual wincode bool arguments; only its CPI recipient is a signer.
    instruction
        .data
        .extend([u8::from(sign_recipient), u8::from(catch_error)]);
    for account in &mut instruction.accounts {
        if account.pubkey == p.recipient {
            account.is_signer = false;
        }
    }
    instruction.accounts.push(
        anchor_lang::solana_program::instruction::AccountMeta::new_readonly(solana::id(), false),
    );
    instruction
}
pub fn pda_tip_admit(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    commitment: Address,
    tip: u64,
    payee: Option<Address>,
) -> Instruction {
    let claim = claim_address(epoch, p.recipient);
    ix(
        solana::instruction::AdmitNativePdaTip { tip, payee },
        solana::accounts::AdmitNativePdaTipAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            verification: p.address,
            commitment,
            claim,
            tip_terms: tip_terms_address(claim),
            consent: pda_tip_consent_address(claim),
            system_program: System::id(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    )
}
pub fn pda_tip_bundle(
    svm: &LiteSVM,
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    commitment: Address,
    tip: u64,
    payee: Option<Address>,
    sign: bool,
    catch_error: bool,
) -> Vec<Instruction> {
    let config: solana::NativeCurrency = state(svm, currency);
    let current: solana::NativeEpoch = state(svm, epoch_address(currency, config.latest_epoch));
    let clock: Clock = svm.get_sysvar();
    let expected_latest = if clock.unix_timestamp >= current.commit_deadline as i64 {
        config.latest_epoch.checked_add(1).unwrap()
    } else {
        config.latest_epoch
    };
    vec![
        automatic_prefix(
            svm,
            payer,
            &admit_tip(payer, None, currency, epoch, p, commitment, tip, payee),
        )
        .unwrap(),
        pda_tip_authorize(
            payer,
            currency,
            epoch,
            p,
            commitment,
            tip,
            payee,
            sign,
            catch_error,
        ),
        check_instruction(currency, Some(epoch_address(currency, expected_latest))),
        pda_tip_admit(payer, currency, epoch, p, commitment, tip, payee),
    ]
}
pub fn pda_tip_transaction(
    svm: &LiteSVM,
    payer: &Keypair,
    instructions: Vec<Instruction>,
) -> VersionedTransaction {
    let mut all = vec![
        solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
            1_400_000,
        ),
    ];
    all.extend(instructions);
    VersionedTransaction::try_new(
        VersionedMessage::Legacy(Message::new_with_blockhash(
            &all,
            Some(&payer.pubkey()),
            &svm.latest_blockhash(),
        )),
        &[payer],
    )
    .unwrap()
}
pub fn result_is_prework_approval(svm: &LiteSVM, epoch: Address, recipient: Address) -> bool {
    svm.get_account(&pda_tip_consent_address(claim_address(epoch, recipient)))
        .is_some()
}

pub fn pda_work_receipt(currency: Address, epoch: Address, recipient: Address) -> Address {
    Address::find_program_address(
        &[
            solana::PDA_WORK_CONSENT_SEED,
            currency.as_ref(),
            epoch.as_ref(),
            recipient.as_ref(),
        ],
        &solana::id(),
    )
    .0
}
pub fn pda_work_call(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    recipient: Address,
    tip: u64,
    payee: Option<Address>,
    sign: bool,
) -> Instruction {
    let mut call = ix(
        solana::instruction::AuthorizeNativePdaWork { tip, payee },
        solana::accounts::AuthorizeNativePdaWorkAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            recipient,
            receipt: pda_work_receipt(currency, epoch, recipient),
            system_program: System::id(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    );
    call.program_id = ADVANCE_PROXY;
    call.data.push(u8::from(sign));
    for account in &mut call.accounts {
        if account.pubkey == recipient {
            account.is_signer = false;
        }
    }
    call.accounts.push(
        anchor_lang::solana_program::instruction::AccountMeta::new_readonly(solana::id(), false),
    );
    call
}

/// The fixed address tests install the advance proxy controller at.
pub const ADVANCE_PROXY: Address = Address::new_from_array([37; 32]);

pub fn helper_address(currency: Address, recipient: Address, helper: Address) -> Address {
    Address::find_program_address(
        &[
            b"native-helper",
            currency.as_ref(),
            recipient.as_ref(),
            helper.as_ref(),
        ],
        &solana::id(),
    )
    .0
}
pub fn register_helper_instruction(
    recipient: &Keypair,
    currency: Address,
    helper: Address,
    expires: u64,
    max_claims: u64,
) -> Instruction {
    ix(
        solana::instruction::RegisterHelper {
            helper,
            expires,
            max_claims,
        },
        solana::accounts::RegisterHelperAccountConstraints {
            recipient: recipient.pubkey(),
            currency,
            record: helper_address(currency, recipient.pubkey(), helper),
            system_program: System::id(),
        },
    )
}
pub fn register_pda_helper_instruction(
    currency: Address,
    recipient: Address,
    helper: Address,
    expires: u64,
    max_claims: u64,
    sign_recipient: bool,
) -> Instruction {
    let mut call = ix(
        solana::instruction::RegisterHelper {
            helper,
            expires,
            max_claims,
        },
        solana::accounts::RegisterHelperAccountConstraints {
            recipient,
            currency,
            record: helper_address(currency, recipient, helper),
            system_program: System::id(),
        },
    );
    call.program_id = ADVANCE_PROXY;
    call.data =
        anchor_lang::solana_program::hash::hash(b"global:register_helper").to_bytes()[..8].to_vec();
    call.data.extend(
        solana::instruction::RegisterHelper {
            helper,
            expires,
            max_claims,
        }
        .data()[8..]
            .iter(),
    );
    call.data.push(u8::from(sign_recipient));
    for account in &mut call.accounts {
        if account.pubkey == recipient {
            account.is_signer = false;
        }
    }
    call.accounts.push(
        anchor_lang::solana_program::instruction::AccountMeta::new_readonly(solana::id(), false),
    );
    call
}

pub fn revoke_helper_instruction(recipient: Address, record: Address) -> Instruction {
    ix(
        solana::instruction::RevokeHelper {},
        solana::accounts::RevokeHelperAccountConstraints { recipient, record },
    )
}

/// One batched verifier step of `work` rounds or exponent bits.
pub fn advance_batch(
    currency: Address,
    epoch: Address,
    p: &Proof,
    expected_sequence: u64,
    work: u64,
) -> Instruction {
    ix(
        solana::instruction::AdvanceNativeProofBatch {
            expected_sequence,
            work,
        },
        solana::accounts::AdvanceNativeProofAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            currency,
            epoch,
            verification: p.address,
        },
    )
}

thread_local! {
    /// When set, `send` and `refuses` do not provide a missing helper record, so a
    /// test sees exactly the account list it built.
    static STRICT_HELPER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Opts the current test out of the legacy convenience below.
pub fn strict_helper() {
    STRICT_HELPER.with(|flag| flag.set(true));
}
/// Supplies a missing helper for legacy synthetic wallet scenarios. The known PDA controller
/// instead authorizes the sponsor through a real signed CPI and rent-funded account creation.
pub fn with_helper_record(
    svm: &mut LiteSVM,
    payer: &Keypair,
    mut instruction: Instruction,
) -> Instruction {
    if STRICT_HELPER.with(|flag| flag.get()) {
        return instruction;
    }
    // (instruction, the helper's position in its account list, the verification's)
    let (helper_at, recipient) = if instruction
        .data
        .starts_with(solana::instruction::BeginNativeProof::DISCRIMINATOR)
    {
        // transcript (32), recipient (32), hint (2) follow the discriminator.
        let at = solana::instruction::BeginNativeProof::DISCRIMINATOR.len();
        (
            4,
            Address::try_from(&instruction.data[at + 32..at + 64]).unwrap(),
        )
    } else if instruction
        .data
        .starts_with(solana::instruction::AdmitNativeProof::DISCRIMINATOR)
        || instruction
            .data
            .starts_with(solana::instruction::AdmitNativeRootProof::DISCRIMINATOR)
    {
        let verification = instruction.accounts[3].pubkey;
        let Some(account) = svm.get_account(&verification) else {
            return instruction;
        };
        let state: solana::NativeVerification = *bytemuck::from_bytes(&account.data[8..]);
        (6, state.recipient)
    } else {
        return instruction;
    };
    if instruction.accounts[helper_at].pubkey != solana::id() || recipient == payer.pubkey() {
        return instruction;
    }
    let currency = instruction.accounts[1].pubkey;
    let record = helper_address(currency, recipient, payer.pubkey());
    if svm.get_account(&record).is_none() {
        if recipient.is_on_curve() {
            install_helper_record(svm, currency, recipient, payer.pubkey());
        } else {
            assert_eq!(
                recipient,
                Address::find_program_address(&[b"tip-recipient"], &ADVANCE_PROXY).0,
                "only the genuine test controller can register its PDA recipient"
            );
            let register = register_pda_helper_instruction(
                currency,
                recipient,
                payer.pubkey(),
                u64::try_from(svm.get_sysvar::<Clock>().unix_timestamp)
                    .expect("fixture time must be nonnegative")
                    .checked_add(3600)
                    .expect("fixture helper expiry overflow"),
                u64::MAX / 4,
                true,
            );
            svm.send_transaction(transaction(svm, payer, None, register))
                .unwrap();
        }
    }
    instruction.accounts[helper_at].pubkey = record;
    instruction.accounts[helper_at].is_writable = helper_at == 4;
    instruction
}

/// Write a generous helper record for (`currency`, `recipient`, `helper`) as if the
/// recipient had signed `register_helper`, unless one exists; returns its address.
/// Test-only shortcut for bridges that drive full client flows with a relayer.
pub fn install_helper_record(
    svm: &mut LiteSVM,
    currency: Address,
    recipient: Address,
    helper: Address,
) -> Address {
    let record = helper_address(currency, recipient, helper);
    if svm.get_account(&record).is_none() {
        let mut state: solana::NativeHelper = bytemuck::Zeroable::zeroed();
        state.currency = currency;
        state.recipient = recipient;
        state.helper = helper;
        state.expires = u64::MAX / 2;
        state.max_claims = u64::MAX / 2;
        state.bump = Address::find_program_address(
            &[
                b"native-helper",
                currency.as_ref(),
                recipient.as_ref(),
                helper.as_ref(),
            ],
            &solana::id(),
        )
        .1;
        let mut data = solana::NativeHelper::DISCRIMINATOR.to_vec();
        data.extend_from_slice(bytemuck::bytes_of(&state));
        let mut account = svm.get_account(&helper).unwrap_or_default();
        account.owner = solana::id();
        account.lamports = svm.minimum_balance_for_rent_exemption(data.len());
        account.data = data;
        svm.set_account(record, account).unwrap();
    }
    record
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state = [
        0x6a09e667u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    let mut padded = bytes.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_length.to_be_bytes());
    for block in padded.chunks_exact(64) {
        let mut words = [0u32; 64];
        for (index, word) in words[..16].iter_mut().enumerate() {
            *word = u32::from_be_bytes(block[index * 4..index * 4 + 4].try_into().unwrap());
        }
        for index in 16..64 {
            let s0 = words[index - 15].rotate_right(7)
                ^ words[index - 15].rotate_right(18)
                ^ (words[index - 15] >> 3);
            let s1 = words[index - 2].rotate_right(17)
                ^ words[index - 2].rotate_right(19)
                ^ (words[index - 2] >> 10);
            words[index] = words[index - 16]
                .wrapping_add(s0)
                .wrapping_add(words[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for index in 0..64 {
            let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let temp1 = h
                .wrapping_add(sum1)
                .wrapping_add(choice)
                .wrapping_add(K[index])
                .wrapping_add(words[index]);
            let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = sum0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }
    state
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
