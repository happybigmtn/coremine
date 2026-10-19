// Native currency instructions execute real SPL Token CPIs in pinned SVM.
use anchor_lang::{
    bytemuck, prelude::Address, programs::System, Discriminator, Id, InstructionData,
    ToAccountMetas,
};
use anchor_v2_testing::{
    litesvm::LiteSVM, Keypair, Message, Signer, VersionedMessage, VersionedTransaction,
};
use serde_json::{json, Value};

fn parameters(identity: [u8; 32]) -> solana::CurrencyParameters {
    let vector: Value = serde_json::from_str(include_str!(
        "../../../../docs/specs/perp-mining-vectors/vectors.json"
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
fn mint_address(currency: Address, genesis: &[u8; 32]) -> Address {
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
fn supply_address(currency: Address) -> Address {
    Address::find_program_address(
        &[b"native-supply", currency.as_ref()],
        &coremine_token_gate::ID,
    )
    .0
}
fn currency_address(payer: &Keypair, parameters: &solana::CurrencyParameters) -> Address {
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
fn create(
    payer: &Keypair,
    mint: &Address,
    parameters: solana::CurrencyParameters,
) -> anchor_lang::solana_program::instruction::Instruction {
    create_for_token(payer, mint, parameters, anchor_spl::token::Token::id())
}
fn create_for_token(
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

#[test]
fn native_currency_creates_real_spl_mint_with_independent_u64_supply_units() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 2_000_000_000).unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        let parameters = parameters([1; 32]);
        let currency = currency_address(&payer, &parameters);
        let mint = mint_address(currency, &parameters.genesis);
        let mut other_genesis = parameters.genesis;
        other_genesis[31] ^= 1;
        let wrong_mint = mint_address(currency, &other_genesis);
        let wrong_creation =
            create_for_token(&payer, &wrong_mint, parameters.clone(), token_program);
        let wrong_transaction = transaction(&svm, &payer, None, wrong_creation);
        let failure = svm.send_transaction(wrong_transaction).unwrap_err();
        assert!(
            format!("{:?}", failure.err).contains("InvalidSeeds"),
            "{failure:?}"
        );
        for address in [currency, supply_address(currency), wrong_mint, mint] {
            assert!(svm.get_account(&address).is_none());
        }
        println!(
            "{}",
            json!({"v2_wrong_genesis_mint_refused":{
            "token_program":token_program.to_string(), "error":format!("{:?}",failure.err),
            "compute_units":failure.meta.compute_units_consumed, "no_partial_state":true}})
        );
        let instruction = create_for_token(&payer, &mint, parameters, token_program);
        let mint_meta = instruction
            .accounts
            .iter()
            .find(|meta| meta.pubkey == mint)
            .unwrap();
        assert!(
            !mint_meta.is_signer,
            "Gate must derive/sign the mint initialization"
        );
        let message = Message::new_with_blockhash(
            &[instruction],
            Some(&payer.pubkey()),
            &svm.latest_blockhash(),
        );
        let transaction =
            VersionedTransaction::try_new(VersionedMessage::Legacy(message), &[&payer]).unwrap();
        let packet = wincode::serialize(&transaction).unwrap().len();
        assert!(packet <= 1232);
        let measured = svm.send_transaction(transaction).unwrap();
        let account = svm.get_account(&currency).unwrap();
        let state: &solana::NativeCurrency = bytemuck::from_bytes(&account.data[8..]);
        assert_eq!(state.mint, mint);
        assert_eq!(state.supply, supply_address(currency));
        let gate_state: coremine_token_gate::NativeSupply = self::state(&svm, state.supply);
        assert_eq!(gate_state.currency, currency);
        assert_eq!(gate_state.mint, mint);
        assert_eq!(gate_state.mined_lifetime, state.mined_lifetime);
        assert_eq!(gate_state.mined_total, 0);
        assert_eq!(state.founder, payer.pubkey());
        assert_eq!(state.mined_lifetime, 291_666_666_602_500);
        assert_eq!(state.mined_total, 0);
        assert_eq!(state.decimals, 6);
        assert_eq!(state.airdrop_ceiling, 15_350_877_192_982);
        let mint_state = svm.get_account(&mint).unwrap();
        assert_eq!(mint_state.owner, token_program);
        assert_eq!(&mint_state.data[4..36], supply_address(currency).as_ref());
        assert_eq!(
            u64::from_le_bytes(mint_state.data[36..44].try_into().unwrap()),
            0
        );
        assert_eq!(mint_state.data[44], 6);
        assert_eq!(mint_state.data[45], 1);
        assert_eq!(&mint_state.data[46..50], &[0u8; 4]);
        println!(
            "{}",
            json!({"native_currency_initialized":{"currency":currency.to_string(),"mint":mint.to_string(),
        "decimals":6,"independent_supply":true,"mined_lifetime_minor":state.mined_lifetime,
        "airdrop_reserved_minor":state.airdrop_ceiling,"packet_bytes":packet,"compute_units":measured.compute_units_consumed,
        "currency_rent_lamports":account.lamports,"mint_rent_lamports":mint_state.lamports,
        "supply_gate":state.supply.to_string(),"gate_bytes":svm.get_account(&state.supply).unwrap().data.len(),"gate_rent_lamports":svm.get_account(&state.supply).unwrap().lamports}})
        );
    }
}

#[test]
fn unsafe_combined_native_supply_rolls_back_currency_and_mint_creation() {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 2_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    let mut parameters = parameters([2; 32]);
    parameters.airdrop_ceiling = u64::MAX;
    let currency = currency_address(&payer, &parameters);
    let mint = mint_address(currency, &parameters.genesis);
    let before = svm.get_account(&payer.pubkey()).unwrap().lamports;
    let instruction = create(&payer, &mint, parameters);
    let message = Message::new_with_blockhash(
        &[instruction],
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    let transaction =
        VersionedTransaction::try_new(VersionedMessage::Legacy(message), &[&payer]).unwrap();
    let error = svm.send_transaction(transaction).unwrap_err();
    assert!(
        format!("{:?}", error.err).contains("Custom(6013)"),
        "{error:?}"
    );
    assert!(svm.get_account(&currency).is_none());
    assert!(svm.get_account(&mint).is_none());
    assert_eq!(
        before - svm.get_account(&payer.pubkey()).unwrap().lamports,
        error.meta.fee
    );
}

use anchor_lang::solana_program::instruction::Instruction;
use solana_clock::Clock;
use solana_slot_hashes::SlotHashes;

fn ix(data: impl InstructionData, accounts: impl ToAccountMetas) -> Instruction {
    Instruction::new_with_bytes(solana::id(), &data.data(), accounts.to_account_metas(None))
}
fn automatic_prefix(
    svm: &LiteSVM,
    payer: &Keypair,
    instruction: &Instruction,
) -> Option<Instruction> {
    let index = [
        (solana::instruction::RecordCommitment::DISCRIMINATOR, 1),
        (solana::instruction::BeginNativeProof::DISCRIMINATOR, 1),
        (solana::instruction::WriteNativeProof::DISCRIMINATOR, 3),
        (solana::instruction::AdvanceNativeProof::DISCRIMINATOR, 0),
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
fn transaction(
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
fn send(
    svm: &mut LiteSVM,
    payer: &Keypair,
    extra: Option<&Keypair>,
    instruction: Instruction,
) -> u64 {
    // Each submitted transaction has a fresh recent blockhash. Arithmetic resume
    // additionally checks an onchain sequence rather than relying on signatures.
    svm.expire_blockhash();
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
fn refuses(svm: &mut LiteSVM, payer: &Keypair, instruction: Instruction, code: u32) {
    svm.expire_blockhash();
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
fn state<T: bytemuck::Pod>(svm: &LiteSVM, address: Address) -> T {
    *bytemuck::from_bytes(&svm.get_account(&address).unwrap().data[8..])
}
fn time(svm: &mut LiteSVM, timestamp: i64, slot: u64) {
    let mut clock: Clock = svm.get_sysvar();
    clock.unix_timestamp = timestamp;
    clock.slot = slot;
    svm.set_sysvar(&clock);
}
fn epoch_address(currency: Address, number: u64) -> Address {
    Address::find_program_address(
        &[b"native-epoch", currency.as_ref(), &number.to_le_bytes()],
        &solana::id(),
    )
    .0
}
fn claim_address(epoch: Address, recipient: Address) -> Address {
    Address::find_program_address(
        &[b"native-claim", epoch.as_ref(), recipient.as_ref()],
        &solana::id(),
    )
    .0
}
fn start(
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
fn seed(svm: &mut LiteSVM, payer: &Keypair, currency: Address, epoch: Address) {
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
struct Proof {
    data: Vec<u8>,
    hint: u16,
    commitment: [u8; 32],
    transcript: [u8; 32],
    address: Address,
    recipient: Address,
}
fn proof(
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
fn commitment(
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
fn begin(payer: &Keypair, currency: Address, epoch: Address, p: &Proof) -> Instruction {
    ix(
        solana::instruction::BeginNativeProof {
            transcript: p.transcript,
            recipient: p.recipient,
            hint: p.hint,
        },
        solana::accounts::BeginNativeProofAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            payer: payer.pubkey(),
            currency,
            epoch,
            verification: p.address,
            system_program: System::id(),
        },
    )
}
fn upload(svm: &mut LiteSVM, payer: &Keypair, currency: Address, epoch: Address, p: &Proof) {
    send(svm, payer, None, begin(payer, currency, epoch, p));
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
fn advance(currency: Address, epoch: Address, p: &Proof, expected_sequence: u64) -> Instruction {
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
fn admit(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    commitment: Address,
) -> Instruction {
    ix(
        solana::instruction::AdmitNativeProof {},
        solana::accounts::AdmitNativeProofAccountConstraints {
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
fn destination_for_token(mint: Address, recipient: Address, token_program: Address) -> Address {
    Address::find_program_address(
        &[recipient.as_ref(), token_program.as_ref(), mint.as_ref()],
        &anchor_spl::associated_token::AssociatedToken::id(),
    )
    .0
}
fn collect_for_token(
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
#[test]
fn native_commit_prove_admit_collect_two_claims_recovers_rent_without_reopening_claims() {
    native_token_lifecycle(anchor_spl::token::Token::id());
}
#[test]
fn native_token_extensions_collects_real_rewards_and_recovers_rent() {
    native_token_lifecycle(anchor_spl::token_2022::Token2022::id());
}
fn native_token_lifecycle(token_program: Address) {
    native_token_lifecycle_with_legacy_creation(token_program, false);
}
#[test]
fn legacy_gate_stored_mint_continues_full_lifecycle_after_v2_program_load() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        native_token_lifecycle_with_legacy_creation(token_program, true);
    }
}
fn native_token_lifecycle_with_legacy_creation(token_program: Address, legacy: bool) {
    native_token_lifecycle_with_airdrop(token_program, legacy, false);
}
#[test]
fn native_airdrop_and_genuine_mining_preserve_separate_combined_counters() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        native_token_lifecycle_with_airdrop(token_program, false, true);
    }
}
fn native_token_lifecycle_with_airdrop(
    token_program: Address,
    legacy: bool,
    airdrop_enabled: bool,
) {
    let mut svm = LiteSVM::new();
    let founder = Keypair::new();
    let second = Keypair::new();
    for payer in [&founder, &second] {
        svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    }
    svm.add_program(
        coremine_token_gate::ID,
        if legacy {
            include_bytes!("../../../target/legacy-ba87/coremine_token_gate.so").as_slice()
        } else {
            include_bytes!("../../../target/deploy/coremine_token_gate.so").as_slice()
        },
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        if legacy {
            include_bytes!("../../../target/legacy-ba87/solana.so").as_slice()
        } else {
            include_bytes!("../../../target/deploy/solana.so").as_slice()
        },
    )
    .unwrap();
    time(&mut svm, 100, 10);
    let mut params = parameters([3; 32]);
    params.epoch_budget = 5;
    params.era_length = 2;
    params.airdrop_ceiling = if airdrop_enabled { 3 } else { 0 };
    params.earliest_start = 100;
    let currency = currency_address(&founder, &params);
    let legacy_mint = legacy.then(Keypair::new);
    let mint = legacy_mint
        .as_ref()
        .map(Signer::pubkey)
        .unwrap_or_else(|| mint_address(currency, &params.genesis));
    let genesis = params.genesis;
    let mut creation = create_for_token(&founder, &mint, params, token_program);
    if let Some(legacy_mint) = legacy_mint.as_ref() {
        // Use the retained actual generated v1 ABI, not a fabricated state image.
        let old_idl: Value =
            serde_json::from_str(include_str!("../../../target/legacy-ba87/coremine.json"))
                .unwrap();
        let entry = old_idl["instructions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == "create_currency")
            .unwrap();
        let discriminator: Vec<u8> = entry["discriminator"]
            .as_array()
            .unwrap()
            .iter()
            .map(|byte| u8::try_from(byte.as_u64().unwrap()).unwrap())
            .collect();
        creation.data[..discriminator.len()].copy_from_slice(&discriminator);
        creation
            .accounts
            .iter_mut()
            .find(|meta| meta.pubkey == mint)
            .unwrap()
            .is_signer = true;
        let old_creation = transaction(&svm, &founder, Some(legacy_mint), creation);
        let packet_bytes = wincode::serialize(&old_creation).unwrap().len();
        let measured = svm.send_transaction(old_creation).unwrap();
        assert_ne!(mint, mint_address(currency, &genesis));
        let snapshots: Vec<_> = [currency, supply_address(currency), mint]
            .into_iter()
            .map(|address| (address, svm.get_account(&address).unwrap()))
            .collect();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        for (address, before) in snapshots {
            let after = svm.get_account(&address).unwrap();
            assert_eq!(after.data, before.data);
            assert_eq!(after.owner, before.owner);
            assert_eq!(after.lamports, before.lamports);
        }
        println!(
            "{}",
            json!({"legacy_v1_created_then_v2_loaded":{
            "token_program":token_program.to_string(), "currency":currency.to_string(),
            "stored_mint":mint.to_string(), "state_bytes_unchanged":true,
            "initialization_compute_units":measured.compute_units_consumed,
            "initialization_fee_lamports":measured.fee, "packet_bytes":packet_bytes}})
        );
    } else if airdrop_enabled {
        let parameters = parameters([3; 32]);
        let parameters = solana::CurrencyParameters {
            epoch_budget: 5,
            era_length: 2,
            airdrop_ceiling: 3,
            earliest_start: 100,
            ..parameters
        };
        let root = coremine_token_gate::leaf_v3(
            &parameters.genesis,
            &currency,
            &mint,
            &founder.pubkey(),
            3,
            parameters.decimals,
        );
        let create = ix(
            solana::instruction::CreateCurrencyV3 {
                parameters,
                airdrop_root: root,
            },
            solana::accounts::CreateCurrencyV3AccountConstraints {
                payer: founder.pubkey(),
                currency,
                mint,
                supply: supply_address(currency),
                airdrop: solana::instructions::airdrop::airdrop_address(&currency),
                token_gate_program: coremine_token_gate::ID,
                token_program,
                system_program: System::id(),
                mining_program: solana::id(),
            },
        );
        // New v3 creation is not mining progression and needs no epoch prefix.
        let tx = transaction(&svm, &founder, None, create);
        svm.send_transaction(tx).unwrap();
    } else {
        send(&mut svm, &founder, None, creation);
    }
    let epoch = start(&mut svm, &founder, currency, 1, None, None);
    seed(&mut svm, &founder, currency, epoch);
    let a = proof(&svm, &founder, currency, epoch, founder.pubkey());
    let b = proof(&svm, &second, currency, epoch, second.pubkey());
    let ca = commitment(&mut svm, &founder, currency, epoch, &a);
    let cb = commitment(&mut svm, &second, currency, epoch, &b);
    refuses(
        &mut svm,
        &founder,
        begin(&founder, currency, epoch, &a),
        6008,
    );
    let e: solana::NativeEpoch = state(&svm, epoch);
    time(&mut svm, e.commit_deadline as i64, 12);
    upload(&mut svm, &founder, currency, epoch, &a);
    upload(&mut svm, &second, currency, epoch, &b);
    // Independent progress accounts and distinct fee payers interleave. Each
    // arithmetic transaction reads the epoch; admission alone changes count.
    let mut sequence = 0;
    loop {
        let sa: solana::NativeVerification = state(&svm, a.address);
        if sa.core.verified == 1 {
            break;
        }
        send(
            &mut svm,
            &founder,
            None,
            advance(currency, epoch, &a, sequence),
        );
        send(
            &mut svm,
            &second,
            None,
            advance(currency, epoch, &b, sequence),
        );
        sequence += 1;
        assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
    }
    assert_eq!(sequence, 89);
    assert_eq!(
        state::<solana::NativeVerification>(&svm, b.address)
            .core
            .verified,
        1
    );
    refuses(
        &mut svm,
        &founder,
        advance(currency, epoch, &a, sequence - 1),
        6007,
    );
    send(
        &mut svm,
        &founder,
        None,
        admit(&founder, currency, epoch, &a, ca),
    );
    send(
        &mut svm,
        &second,
        None,
        admit(&second, currency, epoch, &b, cb),
    );
    refuses(
        &mut svm,
        &founder,
        admit(&founder, currency, epoch, &a, ca),
        6011,
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 2);
    refuses(
        &mut svm,
        &founder,
        ix(
            solana::instruction::CloseNativeClaim {},
            solana::accounts::CloseNativeClaimAccountConstraints {
                instructions: solana_sdk_ids::sysvar::instructions::id(),
                currency,
                claim: claim_address(epoch, a.recipient),
                refund: founder.pubkey(),
            },
        ),
        6012,
    );
    // The same valid proof can be completed by another fee payer, but the
    // currency claim registry remains keyed only by epoch and recipient.
    let replay = rebound(
        &a,
        &second,
        currency,
        epoch,
        a.recipient,
        a.hint,
        a.data.clone(),
    );
    upload(&mut svm, &second, currency, epoch, &replay);
    for sequence in 0..89 {
        send(
            &mut svm,
            &second,
            None,
            advance(currency, epoch, &replay, sequence),
        );
    }
    refuses(
        &mut svm,
        &second,
        admit(&second, currency, epoch, &replay, ca),
        6011,
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 2);
    send(
        &mut svm,
        &second,
        None,
        ix(
            solana::instruction::CloseNativeProof {},
            solana::accounts::CloseNativeProofAccountConstraints {
                instructions: solana_sdk_ids::sysvar::instructions::id(),
                currency,
                verification: replay.address,
                refund: second.pubkey(),
            },
        ),
    );
    assert!(svm.get_account(&replay.address).is_none());
    refuses(
        &mut svm,
        &founder,
        collect_for_token(
            &founder,
            currency,
            epoch,
            mint,
            founder.pubkey(),
            token_program,
        ),
        6012,
    );
    assert!(svm
        .get_account(&destination_for_token(
            mint,
            founder.pubkey(),
            token_program
        ))
        .is_none());
    time(&mut svm, e.proof_deadline as i64, 13);
    let wrong_program = if token_program == anchor_spl::token::Token::id() {
        anchor_spl::token_2022::Token2022::id()
    } else {
        anchor_spl::token::Token::id()
    };
    let wrong_collection = collect_for_token(
        &founder,
        currency,
        epoch,
        mint,
        founder.pubkey(),
        wrong_program,
    );
    svm.expire_blockhash();
    let wrong_transaction = transaction(&svm, &founder, None, wrong_collection);
    let failure = svm.send_transaction(wrong_transaction).unwrap_err();
    assert!(
        format!("{:?}", failure.err).contains("IncorrectProgramId"),
        "{failure:?}"
    );
    println!(
        "{}",
        json!({"wrong_token_program_refused":{"mint_program":token_program.to_string(),"supplied_program":wrong_program.to_string(),"error":format!("{:?}",failure.err),"compute_units":failure.meta.compute_units_consumed}})
    );
    assert_eq!(
        state::<solana::NativeClaim>(&svm, claim_address(epoch, a.recipient)).collected,
        0
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        0
    );
    assert!(svm
        .get_account(&destination_for_token(
            mint,
            founder.pubkey(),
            wrong_program
        ))
        .is_none());
    // Start the next epoch, then make its retained hash unreadable. Valid older
    // collections must continue while that latest epoch's seed cannot be fixed.
    let config: solana::NativeCurrency = state(&svm, currency);
    let latest = epoch_address(currency, config.latest_epoch);
    let last = epoch_address(currency, config.last_seeded_epoch);
    send(
        &mut svm,
        &founder,
        None,
        advance_epoch_instruction(
            &founder,
            currency,
            Some(latest),
            config.latest_epoch + 1,
            Some(last),
        ),
    );
    let config: solana::NativeCurrency = state(&svm, currency);
    let current: solana::NativeEpoch = state(&svm, epoch_address(currency, config.latest_epoch));
    time(&mut svm, e.proof_deadline as i64, current.start_slot + 1);
    let hashes_id = solana_sdk_ids::sysvar::slot_hashes::id();
    let mut malformed = svm.get_account(&hashes_id).unwrap();
    // The pinned SVM refuses byte-invalid sysvars before program execution.
    // A decoded oversized foreign history instead exercises the mining parser's
    // real malformed-history branch (its retained-history limit is 512).
    malformed.data = wincode::serialize(&SlotHashes::new(
        &(0..513)
            .map(|slot| (slot, [19u8; 32].into()))
            .collect::<Vec<_>>(),
    ))
    .unwrap();
    svm.set_account(hashes_id, malformed).unwrap();
    // The token-account rent payer and transaction fee sponsor may differ.
    send(
        &mut svm,
        &second,
        Some(&founder),
        collect_for_token(
            &founder,
            currency,
            epoch,
            mint,
            founder.pubkey(),
            token_program,
        ),
    );
    svm.set_sysvar(&SlotHashes::new(&[(current.start_slot, [0u8; 32].into())]));
    send(
        &mut svm,
        &second,
        None,
        collect_for_token(
            &second,
            currency,
            epoch,
            mint,
            second.pubkey(),
            token_program,
        ),
    );
    let mint_account = svm.get_account(&mint).unwrap();
    assert_eq!(mint_account.owner, token_program);
    let mint_data = mint_account.data;
    let supply = u64::from_le_bytes(mint_data[36..44].try_into().unwrap());
    assert_eq!(supply, 4);
    assert_eq!(
        state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency)).mined_total,
        4
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        4
    );
    for recipient in [founder.pubkey(), second.pubkey()] {
        let destination_account = svm
            .get_account(&destination_for_token(mint, recipient, token_program))
            .unwrap();
        assert_eq!(destination_account.owner, token_program);
        let data = destination_account.data;
        assert_eq!(&data[..32], mint.as_ref());
        assert_eq!(&data[32..64], recipient.as_ref());
        assert_eq!(u64::from_le_bytes(data[64..72].try_into().unwrap()), 2);
    }
    refuses(
        &mut svm,
        &founder,
        collect_for_token(
            &founder,
            currency,
            epoch,
            mint,
            founder.pubkey(),
            token_program,
        ),
        6011,
    );
    for (payer, p, commit) in [(&founder, &a, ca), (&second, &b, cb)] {
        let claim = claim_address(epoch, p.recipient);
        for (kind, address) in [
            ("progress", p.address),
            ("claim", claim),
            ("commitment", commit),
        ] {
            let account = svm.get_account(&address).unwrap();
            println!(
                "{}",
                json!({"native_closed_account":{"kind":kind,"address":address.to_string(),"bytes":account.data.len(),"refunded_lamports":account.lamports}})
            );
        }
        let rent = svm.get_account(&p.address).unwrap().lamports
            + svm.get_account(&claim).unwrap().lamports
            + svm.get_account(&commit).unwrap().lamports;
        let before = svm.get_account(&payer.pubkey()).unwrap().lamports;
        send(
            &mut svm,
            payer,
            None,
            ix(
                solana::instruction::CloseNativeClaim {},
                solana::accounts::CloseNativeClaimAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    claim,
                    refund: payer.pubkey(),
                },
            ),
        );
        // Even with a genuine completed progress account still present, the
        // closed registry cannot be recreated after its proof window expired.
        refuses(
            &mut svm,
            payer,
            admit(payer, currency, epoch, p, commit),
            6008,
        );
        assert!(svm.get_account(&claim).is_none());
        assert_eq!(
            state::<solana::NativeVerification>(&svm, p.address)
                .core
                .verified,
            1
        );
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).mined_total,
            4
        );
        send(
            &mut svm,
            payer,
            None,
            ix(
                solana::instruction::CloseNativeProof {},
                solana::accounts::CloseNativeProofAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    verification: p.address,
                    refund: payer.pubkey(),
                },
            ),
        );
        send(
            &mut svm,
            payer,
            None,
            ix(
                solana::instruction::CloseNativeCommitment {},
                solana::accounts::CloseNativeCommitmentAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    commitment: commit,
                    refund: payer.pubkey(),
                },
            ),
        );
        assert!(svm.get_account(&p.address).is_none());
        assert!(svm.get_account(&claim).is_none());
        assert!(svm.get_account(&commit).is_none());
        assert_eq!(
            svm.get_account(&payer.pubkey()).unwrap().lamports,
            before + rent - 20_000
        );
        refuses(&mut svm, payer, begin(payer, currency, epoch, p), 6008);
        assert!(svm.get_account(&p.address).is_none());
        assert!(svm.get_account(&claim).is_none());
    }
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        4
    );
    // Admission/collection now already carry advancement. Preserve the original
    // snapshot/rent assertions against the actual latest epoch they created.
    let config: solana::NativeCurrency = state(&svm, currency);
    let next = epoch_address(currency, config.latest_epoch);
    assert!(config.latest_epoch >= 2);
    seed(&mut svm, &founder, currency, next);
    let rent = svm.get_account(&epoch).unwrap().lamports;
    let before = svm.get_account(&founder.pubkey()).unwrap().lamports;
    send(
        &mut svm,
        &founder,
        None,
        ix(
            solana::instruction::CloseNativeEpoch {},
            solana::accounts::CloseNativeEpochAccountConstraints {
                instructions: solana_sdk_ids::sysvar::instructions::id(),
                currency,
                epoch,
                refund: founder.pubkey(),
            },
        ),
    );
    assert!(svm.get_account(&epoch).is_none());
    assert_eq!(
        svm.get_account(&founder.pubkey()).unwrap().lamports,
        before + rent - 5000
    );
    assert_eq!(
        state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency)).mined_total,
        4
    );
    println!(
        "{}",
        json!({"native_lifecycle":{"token_program":token_program.to_string(),"claims":2,"minted_minor":4,"epoch_budget_minor":5,"unminted_dust_minor":1,"verification_transactions_each":sequence,"independent_progress_interleaving":true,"network_throughput_measured":false,"epoch_rent_recovered":rent}})
    );
    if airdrop_enabled {
        let airdrop = solana::instructions::airdrop::airdrop_address(&currency);
        let recipient_address = founder.pubkey();
        let receipt = Address::find_program_address(
            &[
                coremine_token_gate::AIRDROP_CLAIM_SEED_V3,
                airdrop.as_ref(),
                recipient_address.as_ref(),
            ],
            &coremine_token_gate::ID,
        )
        .0;
        let claim = ix(
            solana::instruction::ClaimNativeAirdrop {
                recipient_address,
                amount: 3,
                position: 0,
                path: vec![],
            },
            solana::accounts::ClaimNativeAirdropAccountConstraints {
                payer: second.pubkey(),
                currency,
                supply: supply_address(currency),
                airdrop,
                claim: receipt,
                mint,
                destination: destination_for_token(mint, recipient_address, token_program),
                token_gate_program: coremine_token_gate::ID,
                token_program,
                system_program: System::id(),
            },
        );
        let tx = transaction(&svm, &second, None, claim);
        svm.send_transaction(tx).unwrap();
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).mined_total,
            4
        );
        assert_eq!(
            state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency)).mined_total,
            4
        );
        assert_eq!(
            state::<coremine_token_gate::NativeAirdropV3>(&svm, airdrop).airdropped_total,
            3
        );
        assert_eq!(
            u64::from_le_bytes(
                svm.get_account(&mint).unwrap().data[36..44]
                    .try_into()
                    .unwrap()
            ),
            7
        );
        let tokens = svm
            .get_account(&destination_for_token(
                mint,
                recipient_address,
                token_program,
            ))
            .unwrap();
        assert_eq!(
            u64::from_le_bytes(tokens.data[64..72].try_into().unwrap()),
            5
        );
    }
}

fn rebound(
    original: &Proof,
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    recipient: Address,
    hint: u16,
    data: Vec<u8>,
) -> Proof {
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
        commitment: original.commitment,
        transcript,
        address,
        recipient,
    }
}

#[test]
fn native_configured_domain_and_equation_mutations_cannot_register_claims() {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    time(&mut svm, 200, 20);
    let mut params = parameters([4; 32]);
    params.earliest_start = 200;
    let currency = currency_address(&payer, &params);
    let mint = mint_address(currency, &params.genesis);
    send(&mut svm, &payer, None, create(&payer, &mint, params));
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let good = proof(&svm, &payer, currency, epoch, payer.pubkey());
    let commit = commitment(&mut svm, &payer, currency, epoch, &good);
    let e: solana::NativeEpoch = state(&svm, epoch);
    time(&mut svm, e.commit_deadline as i64, 22);
    // Mutations remain structurally valid and hash-bound, so the configured
    // domain checks, rather than the upload hash alone, must reject them.
    for (offset, code) in [
        (0, 6007),
        (256, 6007),
        (1056, 6007),
        (1072, 6007),
        (1104, 6007),
        (1136, 6007),
    ] {
        let mut data = good.data.clone();
        data[offset] ^= 2;
        let bad = rebound(
            &good,
            &payer,
            currency,
            epoch,
            good.recipient,
            good.hint,
            data,
        );
        upload(&mut svm, &payer, currency, epoch, &bad);
        refuses(&mut svm, &payer, advance(currency, epoch, &bad, 0), code);
        assert_eq!(
            state::<solana::NativeVerification>(&svm, bad.address).sequence,
            0
        );
        send(
            &mut svm,
            &payer,
            None,
            ix(
                solana::instruction::CloseNativeProof {},
                solana::accounts::CloseNativeProofAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    verification: bad.address,
                    refund: payer.pubkey(),
                },
            ),
        );
    }
    let bad = rebound(
        &good,
        &payer,
        currency,
        epoch,
        good.recipient,
        good.hint.wrapping_add(1),
        good.data.clone(),
    );
    upload(&mut svm, &payer, currency, epoch, &bad);
    refuses(&mut svm, &payer, advance(currency, epoch, &bad, 0), 6003);
    // A quotient-equation mutation preserves the genuine passing prime and
    // all64 witness checks, but fails the final RSA equation in the SBF program.
    let mut data = good.data.clone();
    data[768] ^= 2;
    let bad = rebound(
        &good,
        &payer,
        currency,
        epoch,
        good.recipient,
        good.hint,
        data,
    );
    upload(&mut svm, &payer, currency, epoch, &bad);
    for sequence in 0..88 {
        send(
            &mut svm,
            &payer,
            None,
            advance(currency, epoch, &bad, sequence),
        );
    }
    assert_eq!(
        state::<solana::NativeVerification>(&svm, bad.address)
            .core
            .next_round,
        64
    );
    refuses(&mut svm, &payer, advance(currency, epoch, &bad, 88), 6004);
    refuses(
        &mut svm,
        &payer,
        admit(&payer, currency, epoch, &bad, commit),
        6004,
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
    assert!(svm
        .get_account(&claim_address(epoch, good.recipient))
        .is_none());
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        0
    );
}

#[test]
fn native_configuration_refuses_invalid_time_work_decimal_and_integer_domains_atomically() {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    time(&mut svm, 300, 30);
    for case in 0..8 {
        let mut p = parameters([10 + case; 32]);
        let code = match case {
            0 => {
                p.epoch_budget = 0;
                6006
            }
            1 => {
                p.era_length = 0;
                6006
            }
            2 => {
                p.squarings = 0;
                6006
            }
            3 => {
                p.work_window = 0;
                6006
            }
            4 => {
                p.decimals = 20;
                6006
            }
            5 => {
                p.modulus[255] &= 254;
                6006
            }
            6 => {
                p.earliest_start = i64::MAX as u64;
                6015
            }
            _ => {
                p.epoch_budget = u64::MAX;
                6013
            }
        };
        let currency = currency_address(&payer, &p);
        let mint = mint_address(currency, &p.genesis);
        svm.expire_blockhash();
        let tx = transaction(&svm, &payer, None, create(&payer, &mint, p));
        let failure = svm.send_transaction(tx).unwrap_err();
        println!(
            "{}",
            json!({"native_refusal":{"expected_custom_code":code,"error":format!("{:?}",failure.err),"compute_units":failure.meta.compute_units_consumed,"fee_lamports":failure.meta.fee}})
        );
        assert!(
            format!("{:?}", failure.err).contains(&format!("Custom({code})")),
            "case {case}: {failure:?}"
        );
        assert!(svm.get_account(&currency).is_none());
        assert!(svm.get_account(&mint).is_none());
    }
}

fn write_chunk(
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
#[test]
fn native_proof_upload_retried_chunk_cannot_append_twice() {
    // A chunk whose reply was lost is sent again in a new transaction. The
    // retry must not append the same bytes a second time.
    let (mut svm, payer, currency) = epoch_fixture([57; 32]);
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let p = proof(&svm, &payer, currency, epoch, payer.pubkey());
    commitment(&mut svm, &payer, currency, epoch, &p);
    let e: solana::NativeEpoch = state(&svm, epoch);
    time(&mut svm, e.commit_deadline as i64, 12);
    send(&mut svm, &payer, None, begin(&payer, currency, epoch, &p));
    send(&mut svm, &payer, None, write_chunk(&payer, currency, &p, 0, &p.data[..256]));
    refuses(&mut svm, &payer, write_chunk(&payer, currency, &p, 0, &p.data[..256]), 6000);
    let stored: solana::NativeVerification = state(&svm, p.address);
    assert_eq!(stored.core.length, 256, "a retried chunk is not appended twice");
    assert_eq!(&stored.core.data[..256], &p.data[..256]);
    // A chunk for a later offset than the bytes written so far is refused too.
    refuses(&mut svm, &payer, write_chunk(&payer, currency, &p, 512, &p.data[512..768]), 6000);
    // The upload continues at the stored offset and completes exactly once.
    for offset in (256..p.data.len()).step_by(256) {
        let end = (offset + 256).min(p.data.len());
        send(&mut svm, &payer, None, write_chunk(&payer, currency, &p, offset as u64, &p.data[offset..end]));
    }
    let stored: solana::NativeVerification = state(&svm, p.address);
    assert_eq!(stored.core.length as usize, p.data.len());
    assert_eq!(&stored.core.data[..], &p.data[..]);
}
fn epoch_fixture(identity: [u8; 32]) -> (LiteSVM, Keypair, Address) {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    time(&mut svm, 100, 10);
    let mut parameters = parameters(identity);
    parameters.work_window = 1000;
    let currency = currency_address(&payer, &parameters);
    let mint = mint_address(currency, &parameters.genesis);
    send(&mut svm, &payer, None, create(&payer, &mint, parameters));
    (svm, payer, currency)
}
fn fix_seed_instruction(currency: Address, epoch: Address) -> Instruction {
    ix(
        solana::instruction::FixSeed {},
        solana::accounts::FixSeedAccountConstraints {
            currency,
            epoch,
            slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
        },
    )
}
#[test]
fn native_epoch_repeated_seed_is_idempotent_even_after_a_later_epoch_starts() {
    let (mut svm, payer, currency) = epoch_fixture([51; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, first);
    let original: solana::NativeEpoch = state(&svm, first);
    send(
        &mut svm,
        &payer,
        None,
        fix_seed_instruction(currency, first),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert_eq!(
        state::<solana::NativeEpoch>(&svm, first).seed,
        original.seed
    );
    time(&mut svm, original.commit_deadline as i64, 20);
    let second = start(&mut svm, &payer, currency, 2, Some(first), Some(first));
    send(
        &mut svm,
        &payer,
        None,
        fix_seed_instruction(currency, first),
    );
    let current: solana::NativeCurrency = state(&svm, currency);
    assert_eq!(current.latest_epoch, 2);
    assert_eq!(current.seeded_count, 1);
    assert_eq!(current.last_seeded_epoch, 1);
    assert_eq!(
        state::<solana::NativeEpoch>(&svm, first).seed,
        original.seed
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, second).seed, [0; 32]);
}
#[test]
fn native_epoch_early_void_uses_actual_retained_history_and_preserves_emission_place() {
    let (mut svm, payer, currency) = epoch_fixture([52; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    let original: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, 101, 600);
    let history = (11..=522)
        .map(|slot| (slot, [19u8; 32].into()))
        .collect::<Vec<_>>();
    svm.set_sysvar(&SlotHashes::new(&history));
    let second = start(&mut svm, &payer, currency, 2, Some(first), None);
    let current: solana::NativeCurrency = state(&svm, currency);
    let next: solana::NativeEpoch = state(&svm, second);
    assert!(next.start_time < original.commit_deadline);
    assert_eq!(current.seeded_count, 0);
    assert_eq!(current.last_seeded_epoch, 0);
    assert_eq!(next.budget, original.budget);
    assert_eq!(next.previous_seed, [0; 32]);
    seed(&mut svm, &payer, currency, second);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).last_seeded_epoch,
        2
    );
}
#[test]
fn native_epoch_large_slot_gap_without_retention_expiry_cannot_void_early() {
    let (mut svm, payer, currency) = epoch_fixture([53; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    time(&mut svm, 101, 600);
    for history in [
        vec![(9, [19u8; 32].into())],
        vec![(10, [0u8; 32].into())],
        vec![(10, [19u8; 32].into())],
    ] {
        svm.set_sysvar(&SlotHashes::new(&history));
        refuses(
            &mut svm,
            &payer,
            ix(
                solana::instruction::StartEpoch { number: 2 },
                solana::accounts::StartEpochAccountConstraints {
                    payer: payer.pubkey(),
                    currency,
                    epoch: epoch_address(currency, 2),
                    previous_epoch: Some(first),
                    last_seeded_epoch: None,
                    slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                    system_program: System::id(),
                },
            ),
            6008,
        );
        assert!(svm.get_account(&epoch_address(currency, 2)).is_none());
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
            1
        );
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).seeded_count,
            0
        );
    }
    let original: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, original.commit_deadline as i64, 700);
    let second = start(&mut svm, &payer, currency, 2, Some(first), None);
    assert_eq!(
        state::<solana::NativeEpoch>(&svm, second).start_time,
        original.commit_deadline
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        0
    );
}

fn advance_epoch_instruction(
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
#[test]
fn native_advance_performs_one_step_and_reuses_seeded_epoch_snapshot() {
    let (mut svm, payer, currency) = epoch_fixture([61; 32]);
    let first = epoch_address(currency, 1);
    let second = epoch_address(currency, 2);
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, None, 1, None),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        1
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        0
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, first).seed, [0; 32]);
    let currency_before = svm.get_account(&currency).unwrap().data;
    let first_before = svm.get_account(&first).unwrap().data;
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, currency_before);
    assert_eq!(svm.get_account(&first).unwrap().data, first_before);
    assert!(svm.get_account(&second).is_none());
    time(&mut svm, 101, 11);
    svm.set_sysvar(&SlotHashes::new(&[(10, [19u8; 32].into())]));
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    let fixed: solana::NativeEpoch = state(&svm, first);
    assert_ne!(fixed.seed, [0; 32]);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        1
    );
    assert!(svm.get_account(&second).is_none());
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, Some(first)),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert!(svm.get_account(&second).is_none());
    time(&mut svm, fixed.commit_deadline as i64, 12);
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, Some(first)),
    );
    let next: solana::NativeEpoch = state(&svm, second);
    assert_eq!(next.seed, [0; 32]);
    assert_eq!(next.previous_seed, fixed.seed);
    assert_eq!(next.previous_digest, fixed.digest);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        2
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
}
#[test]
fn native_advance_skips_unusable_hash_and_replaces_only_genuinely_void_epoch() {
    let (mut svm, payer, currency) = epoch_fixture([62; 32]);
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, None, 1, None),
    );
    let first = epoch_address(currency, 1);
    time(&mut svm, 101, 11);
    svm.set_sysvar(&SlotHashes::new(&[(10, [0u8; 32].into())]));
    let before = svm.get_account(&currency).unwrap().data;
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, before);
    assert!(svm.get_account(&epoch_address(currency, 2)).is_none());
    time(&mut svm, 102, 600);
    let history = (11..=522)
        .map(|slot| (slot, [19u8; 32].into()))
        .collect::<Vec<_>>();
    svm.set_sysvar(&SlotHashes::new(&history));
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        2
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        0
    );
}

fn raw_native_transaction(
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
fn record_value(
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
fn raw_refuses(svm: &mut LiteSVM, payer: &Keypair, instructions: Vec<Instruction>, code: u32) {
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
fn check_instruction(currency: Address, latest: Option<Address>) -> Instruction {
    ix(
        solana::instruction::CheckEpochAdvance {},
        solana::accounts::CheckEpochAdvanceAccountConstraints {
            currency,
            latest_epoch: latest,
            slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
        },
    )
}
#[test]
fn native_automatic_advance_requires_adjacent_exact_currency_prefix_and_keeps_noop_readonly() {
    let (mut svm, payer, currency) = epoch_fixture([65; 32]);
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let record = record_value(&payer, currency, epoch, [81; 32]);
    raw_refuses(&mut svm, &payer, vec![record.clone()], 6017);
    let parameters = parameters([66; 32]);
    let other = currency_address(&payer, &parameters);
    let mint = mint_address(other, &parameters.genesis);
    send(&mut svm, &payer, None, create(&payer, &mint, parameters));
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, other, None, 1, None),
            record.clone(),
        ],
        6007,
    );
    assert_eq!(state::<solana::NativeCurrency>(&svm, other).latest_epoch, 0);
    assert!(svm.get_account(&epoch_address(other, 1)).is_none());
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            check_instruction(currency, Some(epoch)),
            solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_price(1),
            record.clone(),
        ],
        6017,
    );
    let transaction = raw_native_transaction(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(epoch)), record],
    );
    if let VersionedMessage::Legacy(message) = &transaction.message {
        let position = message
            .account_keys
            .iter()
            .position(|key| *key == currency)
            .unwrap();
        assert!(
            !message.is_maybe_writable(position, None),
            "no-op prefix must not introduce global currency write lock"
        );
    }
    let packet = wincode::serialize(&transaction).unwrap().len();
    let measured = svm.send_transaction(transaction).unwrap();
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    println!(
        "{}",
        json!({"native_readonly_advance":{"currency_write_locked":false,"packet_bytes":packet,"units":measured.compute_units_consumed}})
    );
}
#[test]
fn native_automatic_start_and_seed_rollback_with_refused_single_action() {
    let (mut svm, payer, currency) = epoch_fixture([67; 32]);
    let first = epoch_address(currency, 1);
    let before = svm.get_account(&currency).unwrap().data;
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, None)],
        6017,
    );
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, currency, None, 1, None),
            record_value(&payer, currency, first, [82; 32]),
        ],
        6008,
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, before);
    assert!(svm.get_account(&first).is_none());
    start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, first);
    let fixed: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, fixed.commit_deadline as i64, 12);
    let second = start(&mut svm, &payer, currency, 2, Some(first), Some(first));
    time(&mut svm, fixed.commit_deadline as i64 + 1, 13);
    svm.set_sysvar(&SlotHashes::new(&[(12, [19u8; 32].into())]));
    let before = svm.get_account(&currency).unwrap().data;
    let pending = svm.get_account(&second).unwrap().data;
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(second))],
        6017,
    );
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, currency, Some(second), 3, Some(first)),
            record_value(&payer, currency, first, [83; 32]),
        ],
        6008,
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, before);
    assert_eq!(svm.get_account(&second).unwrap().data, pending);
    let transaction = raw_native_transaction(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, currency, Some(second), 3, Some(first)),
            record_value(&payer, currency, second, [84; 32]),
        ],
    );
    svm.send_transaction(transaction).unwrap();
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        2
    );
    assert_ne!(state::<solana::NativeEpoch>(&svm, second).seed, [0; 32]);
    assert!(svm.get_account(&epoch_address(currency, 3)).is_none());
}

#[test]
fn native_automatic_advance_refuses_cpi_and_forged_instructions_sysvar() {
    use anchor_lang::solana_program::instruction::AccountMeta;
    let (mut svm, payer, currency) = epoch_fixture([69; 32]);
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let record = record_value(&payer, currency, epoch, [85; 32]);
    let mut forged = record.clone();
    forged.accounts.last_mut().unwrap().pubkey = System::id();
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(epoch)), forged],
        2012, /* pinned Anchor v2 ErrorCode -> ProgramError mapping */
    );
    let proxy = Address::new_from_array([37; 32]);
    svm.add_program(
        proxy,
        include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
    )
    .unwrap();
    // The fixture uses the same generated handler name/argument wire as RecordCommitment.
    let mut forwarded = record.clone();
    forwarded.program_id = proxy;
    forwarded
        .accounts
        .push(AccountMeta::new_readonly(solana::id(), false));
    raw_refuses(&mut svm, &payer, vec![forwarded.clone()], 6017);
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(epoch)), forwarded],
        6017,
    );
    assert!(svm.get_account(&record.accounts[3].pubkey).is_none());
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
}

#[test]
fn native_advance_fixes_latest_seed_when_previous_seeded_epoch_is_distinct() {
    let (mut svm, payer, currency) = epoch_fixture([68; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, first);
    let fixed: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, fixed.commit_deadline as i64, 12);
    let second = start(&mut svm, &payer, currency, 2, Some(first), Some(first));
    time(&mut svm, fixed.commit_deadline as i64 + 1, 13);
    svm.set_sysvar(&SlotHashes::new(&[(12, [19u8; 32].into())]));
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(second), 3, Some(first)),
    );
    assert_ne!(state::<solana::NativeEpoch>(&svm, second).seed, [0; 32]);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        2
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        2
    );
    assert!(svm.get_account(&epoch_address(currency, 3)).is_none());
}

fn tip_commitment_for_test(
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

fn tip_terms_address(claim: Address) -> Address {
    Address::find_program_address(&[solana::TIP_SEED, claim.as_ref()], &solana::id()).0
}
fn admit_tip(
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
fn tip_ata(payer: &Keypair, owner: Address, mint: Address, token: Address) -> Instruction {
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
fn collect_tip(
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
fn token_amount(svm: &LiteSVM, address: Address) -> u64 {
    u64::from_le_bytes(
        svm.get_account(&address).unwrap().data[64..72]
            .try_into()
            .unwrap(),
    )
}
#[test]
fn native_recipient_authorized_tip_and_route() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        for mode in 0..7 {
            let mut svm = LiteSVM::new();
            let recipient = Keypair::new();
            let relayer = Keypair::new();
            let payee = Keypair::new();
            for payer in [&recipient, &relayer, &payee] {
                svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
            }
            svm.add_program(
                coremine_token_gate::ID,
                include_bytes!("../../../target/deploy/coremine_token_gate.so"),
            )
            .unwrap();
            svm.add_program(
                solana::id(),
                include_bytes!("../../../target/deploy/solana.so"),
            )
            .unwrap();
            time(&mut svm, 100, 10);
            let mut params = parameters([22; 32]);
            params.epoch_budget = if mode == 6 { 1 } else { 5 };
            params.era_length = 2;
            params.airdrop_ceiling = 0;
            params.earliest_start = 100;
            let currency = currency_address(&recipient, &params);
            let mint = mint_address(currency, &params.genesis);
            send(
                &mut svm,
                &recipient,
                None,
                create_for_token(&recipient, &mint, params, token),
            );
            let epoch = start(&mut svm, &recipient, currency, 1, None, None);
            seed(&mut svm, &recipient, currency, epoch);
            let budget = if mode == 6 { 1 } else { 5 };
            let offered = if mode == 1 {
                5
            } else if mode == 6 {
                1
            } else {
                2
            };
            let route = match mode {
                2 => None,
                3 => Some(recipient.pubkey()),
                4 => Some(System::id()),
                _ => Some(payee.pubkey()),
            };
            let admission_payer = if mode == 0 { &recipient } else { &relayer };
            let authority = (mode != 0 && mode != 5).then_some(recipient.pubkey());
            let paid_to = route.unwrap_or(admission_payer.pubkey());
            let mut p = proof(&svm, &recipient, currency, epoch, recipient.pubkey());
            p.commitment = tip_commitment_for_test(&svm, currency, epoch, &p, offered, route);
            let c = commitment(&mut svm, &recipient, currency, epoch, &p);
            // One extra genuinely verified zero-tip gift makes reward2 < offered5.
            let other = if mode == 1 || mode == 6 {
                let q = proof(&svm, &relayer, currency, epoch, relayer.pubkey());
                let qc = commitment(&mut svm, &relayer, currency, epoch, &q);
                Some((q, qc))
            } else {
                None
            };
            let e: solana::NativeEpoch = state(&svm, epoch);
            time(&mut svm, e.commit_deadline as i64, 12);
            upload(&mut svm, &recipient, currency, epoch, &p);
            let mut sequence = 0;
            while state::<solana::NativeVerification>(&svm, p.address)
                .core
                .verified
                == 0
            {
                send(
                    &mut svm,
                    &recipient,
                    None,
                    advance(currency, epoch, &p, sequence),
                );
                sequence += 1;
            }
            let claim = claim_address(epoch, p.recipient);
            let terms = tip_terms_address(claim);
            refuses(
                &mut svm,
                &recipient,
                admit(&recipient, currency, epoch, &p, c),
                6010,
            );
            for tip in [0, budget + 1, u64::MAX] {
                refuses(
                    &mut svm,
                    &recipient,
                    admit_tip(&recipient, None, currency, epoch, &p, c, tip, route),
                    6018,
                );
            }
            refuses(
                &mut svm,
                &relayer,
                admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                6019,
            );
            if budget > 1 {
                refuses(
                    &mut svm,
                    &recipient,
                    admit_tip(&recipient, None, currency, epoch, &p, c, 1, route),
                    6010,
                );
            }
            refuses(
                &mut svm,
                &recipient,
                admit_tip(
                    &recipient,
                    None,
                    currency,
                    epoch,
                    &p,
                    c,
                    offered,
                    Some(mint),
                ),
                6010,
            );
            assert!(svm.get_account(&claim).is_none());
            assert!(svm.get_account(&terms).is_none());
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
            if mode == 5 {
                let config: solana::NativeCurrency = state(&svm, currency);
                let digest = solana::tip_authorization_hash(
                    &config,
                    &currency,
                    &epoch,
                    e.number,
                    &p.recipient,
                    offered,
                    route,
                );
                for change in 0..7 {
                    let mut wrong = config;
                    if change == 0 {
                        wrong.genesis[0] ^= 1;
                    }
                    let changed = solana::tip_authorization_hash(
                        &wrong,
                        &if change == 1 { mint } else { currency },
                        &if change == 2 { mint } else { epoch },
                        if change == 3 { e.number + 1 } else { e.number },
                        &if change == 4 {
                            payee.pubkey()
                        } else {
                            p.recipient
                        },
                        if change == 5 { offered + 1 } else { offered },
                        if change == 6 { None } else { route },
                    );
                    let consent = consent_instruction(&recipient, &changed);
                    let tx = detached_tip_transaction(
                        &svm,
                        &relayer,
                        vec![consent],
                        admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                    );
                    let failure = svm.send_transaction(tx).unwrap_err();
                    assert!(format!("{:?}", failure.err).contains("Custom(6019)"));
                    assert!(svm.get_account(&claim).is_none());
                    assert!(svm.get_account(&terms).is_none());
                }
                let canonical = consent_instruction(&recipient, &digest);
                for mutation in 0..5 {
                    let mut altered = canonical.clone();
                    let mut consents = vec![];
                    match mutation {
                        0 => {
                            altered.data[48] ^= 1;
                        } // genuine native signature refusal
                        1 => {
                            altered.data[112] ^= 1;
                        } // signature no longer authenticates its message
                        2 => {
                            let signature = altered.data[48..112].to_vec();
                            altered.data[2..4].copy_from_slice(&144u16.to_le_bytes());
                            altered.data.extend(signature);
                        }
                        3 => {
                            for offset in [4, 8, 14] {
                                altered.data[offset..offset + 2]
                                    .copy_from_slice(&1u16.to_le_bytes());
                            }
                            consents.push(canonical.clone());
                        }
                        _ => {
                            altered.data = vec![0, 0];
                        } // native no-op is not verified consent
                    }
                    consents.push(altered);
                    let tx = detached_tip_transaction(
                        &svm,
                        &relayer,
                        consents,
                        admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                    );
                    let failure = svm.send_transaction(tx).unwrap_err();
                    if mutation >= 2 {
                        assert!(
                            format!("{:?}", failure.err).contains("Custom(6019)"),
                            "{failure:?}"
                        );
                    }
                    assert!(svm.get_account(&claim).is_none());
                    assert!(svm.get_account(&terms).is_none());
                }
                // A valid signature by another account is not recipient consent.
                let wrong_signer = consent_instruction(&payee, &digest);
                let tx = detached_tip_transaction(
                    &svm,
                    &relayer,
                    vec![wrong_signer],
                    admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                );
                assert!(format!("{:?}", svm.send_transaction(tx).unwrap_err().err)
                    .contains("Custom(6019)"));
                // Verification following admission cannot authorize an earlier write.
                let mut following=vec![solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(1_400_000)];
                let action = admit_tip(&relayer, None, currency, epoch, &p, c, offered, route);
                following.push(automatic_prefix(&svm, &relayer, &action).unwrap());
                following.push(action);
                following.push(canonical.clone());
                let tx = VersionedTransaction::try_new(
                    VersionedMessage::Legacy(Message::new_with_blockhash(
                        &following,
                        Some(&relayer.pubkey()),
                        &svm.latest_blockhash(),
                    )),
                    &[&relayer],
                )
                .unwrap();
                assert!(format!("{:?}", svm.send_transaction(tx).unwrap_err().err)
                    .contains("Custom(6019)"));
                let tx = detached_tip_transaction(
                    &svm,
                    &relayer,
                    vec![canonical],
                    admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                );
                let packet = wincode::serialize(&tx).unwrap().len();
                assert!(packet <= 1232);
                let measured = svm.send_transaction(tx).unwrap();
                println!(
                    "{}",
                    json!({"native_detached_tip":{"packet_bytes":packet,"compute_units":measured.compute_units_consumed,"fee_lamports":measured.fee}})
                );
            } else {
                send(
                    &mut svm,
                    admission_payer,
                    (mode != 0).then_some(&recipient),
                    admit_tip(
                        admission_payer,
                        authority,
                        currency,
                        epoch,
                        &p,
                        c,
                        offered,
                        route,
                    ),
                );
            }
            let record: solana::NativeTip = state(&svm, terms);
            assert_eq!(record.tip, offered);
            assert_eq!(record.paid_to, paid_to);
            assert_eq!(record.recipient, recipient.pubkey());
            assert_eq!(record.claim, claim);
            assert_eq!(record.currency, currency);
            assert_eq!(record.epoch, epoch);
            assert_eq!(
                state::<solana::NativeClaim>(&svm, claim).admitted,
                solana::TIPPED_CLAIM
            );
            if let Some((q, qc)) = &other {
                upload(&mut svm, &relayer, currency, epoch, q);
                let mut step = 0;
                while state::<solana::NativeVerification>(&svm, q.address)
                    .core
                    .verified
                    == 0
                {
                    send(&mut svm, &relayer, None, advance(currency, epoch, q, step));
                    step += 1;
                }
                send(
                    &mut svm,
                    &relayer,
                    None,
                    admit(&relayer, currency, epoch, q, *qc),
                );
            }
            for owner in [recipient.pubkey(), paid_to, payee.pubkey()] {
                send(
                    &mut svm,
                    &relayer,
                    None,
                    tip_ata(&relayer, owner, mint, token),
                );
            }
            let close = || {
                ix(
                    solana::instruction::CloseNativeTip {},
                    solana::accounts::CloseNativeTipAccountConstraints {
                        tip_terms: terms,
                        refund: admission_payer.pubkey(),
                        currency,
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                )
            };
            refuses(&mut svm, &relayer, close(), 6012);
            refuses(
                &mut svm,
                &relayer,
                collect_tip(
                    &relayer,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                ),
                6012,
            );
            let count = state::<solana::NativeEpoch>(&svm, epoch).count;
            let reward = budget / count;
            let paid = offered.min(reward);
            time(&mut svm, e.proof_deadline as i64, 30);
            refuses(
                &mut svm,
                &relayer,
                collect_for_token(&relayer, currency, epoch, mint, recipient.pubkey(), token),
                6007,
            );
            if paid_to != recipient.pubkey() {
                let mut wrong = collect_tip(
                    &relayer,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                );
                let wrong_owner = if paid_to == payee.pubkey() {
                    recipient.pubkey()
                } else {
                    payee.pubkey()
                };
                wrong
                    .accounts
                    .iter_mut()
                    .find(|meta| meta.pubkey == destination_for_token(mint, paid_to, token))
                    .unwrap()
                    .pubkey = destination_for_token(mint, wrong_owner, token);
                // Typed duplicate protection can reject a same-token-account alias
                // before the explicit route guard; either refusal must be atomic.
                let tx = transaction(&svm, &relayer, None, wrong);
                assert!(svm.send_transaction(tx).is_err());
                assert_eq!(state::<solana::NativeClaim>(&svm, claim).collected, 0);
                assert_eq!(
                    state::<solana::NativeCurrency>(&svm, currency).mined_total,
                    0
                );
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, recipient.pubkey(), token)),
                    0
                );
            }
            if mode == 0 {
                // Finite compute limits deliberately fail the second real mint
                // after the first returned success. A refused transaction must
                // restore both payments and every collection/counter write.
                let mut witnessed = false;
                // Retain the original finite CU trials and extend the bracket
                // after a real Token2022 capture missed its second CPI. Actual
                // first-success/second-invocation witnesses remain mandatory.
                for limit in [
                    32000, 36000, 40000, 44000, 48000, 52000, 56000, 60000, 64000, 68000,
                ] {
                    let mut attempt = svm.clone();
                    attempt.expire_blockhash();
                    let action = collect_tip(
                        &relayer,
                        currency,
                        epoch,
                        mint,
                        recipient.pubkey(),
                        paid_to,
                        token,
                    );
                    let list=[solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(limit),
                        automatic_prefix(&attempt,&relayer,&action).unwrap(),action];
                    let tx = VersionedTransaction::try_new(
                        VersionedMessage::Legacy(Message::new_with_blockhash(
                            &list,
                            Some(&relayer.pubkey()),
                            &attempt.latest_blockhash(),
                        )),
                        &[&relayer],
                    )
                    .unwrap();
                    if let Err(failure) = attempt.send_transaction(tx) {
                        let gate_success = format!("Program {} success", coremine_token_gate::ID);
                        let minted_once =
                            failure.meta.logs.iter().any(|line| line == &gate_success);
                        let invoked_twice = failure
                            .meta
                            .logs
                            .iter()
                            .filter(|line| {
                                line.starts_with(&format!(
                                    "Program {} invoke",
                                    coremine_token_gate::ID
                                ))
                            })
                            .count()
                            >= 2;
                        if minted_once && invoked_twice {
                            assert_eq!(state::<solana::NativeClaim>(&attempt, claim).collected, 0);
                            assert_eq!(state::<solana::NativeTip>(&attempt, terms).settled, 0);
                            assert_eq!(
                                state::<solana::NativeCurrency>(&attempt, currency).mined_total,
                                0
                            );
                            assert_eq!(
                                state::<coremine_token_gate::NativeSupply>(
                                    &attempt,
                                    supply_address(currency)
                                )
                                .mined_total,
                                0
                            );
                            assert_eq!(
                                token_amount(
                                    &attempt,
                                    destination_for_token(mint, recipient.pubkey(), token)
                                ),
                                0
                            );
                            assert_eq!(
                                token_amount(&attempt, destination_for_token(mint, paid_to, token)),
                                0
                            );
                            println!(
                                "{}",
                                json!({"second_tip_mint_rollback":{"limit":limit,"error":format!("{:?}",failure.err),"first_gate_returned_success":true,"second_gate_invoked":true,"logs":failure.meta.logs}})
                            );
                            witnessed = true;
                            break;
                        }
                    }
                }
                assert!(
                    witnessed,
                    "must exercise actual second-payment failure for {token}"
                );
            }
            let collector = if mode == 2 { &payee } else { &relayer };
            send(
                &mut svm,
                collector,
                None,
                collect_tip(
                    collector,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                ),
            );
            if mode == 2 {
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, payee.pubkey(), token)),
                    0
                );
            }
            assert_eq!(
                token_amount(&svm, destination_for_token(mint, recipient.pubkey(), token)),
                if paid_to == recipient.pubkey() {
                    reward
                } else {
                    reward - paid
                }
            );
            if paid_to != recipient.pubkey() {
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, paid_to, token)),
                    paid
                );
            }
            assert_eq!(
                state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency))
                    .mined_total,
                reward
            );
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).mined_total,
                reward
            );
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).collected_count, 1);
            assert_eq!(state::<solana::NativeTip>(&svm, terms).settled, 1);
            refuses(
                &mut svm,
                &relayer,
                collect_tip(
                    &relayer,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                ),
                6011,
            );
            let tx = transaction(
                &svm,
                admission_payer,
                (mode != 0 && mode != 5).then_some(&recipient),
                admit_tip(
                    admission_payer,
                    authority,
                    currency,
                    epoch,
                    &p,
                    c,
                    offered,
                    route,
                ),
            );
            assert!(svm.send_transaction(tx).is_err());
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, count);
            let rent = svm.get_account(&terms).unwrap().lamports;
            let before = svm.get_account(&admission_payer.pubkey()).unwrap().lamports;
            send(&mut svm, &relayer, None, close());
            assert!(svm.get_account(&terms).is_none());
            assert_eq!(
                svm.get_account(&admission_payer.pubkey()).unwrap().lamports,
                before + rent - if mode == 0 { 0 } else { 5000 }
            );
            let close_claim = ix(
                solana::instruction::CloseNativeClaim {},
                solana::accounts::CloseNativeClaimAccountConstraints {
                    claim,
                    refund: admission_payer.pubkey(),
                    currency,
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                },
            );
            send(&mut svm, &relayer, None, close_claim);
            let tx = transaction(
                &svm,
                admission_payer,
                (mode != 0 && mode != 5).then_some(&recipient),
                admit_tip(
                    admission_payer,
                    authority,
                    currency,
                    epoch,
                    &p,
                    c,
                    offered,
                    route,
                ),
            );
            assert!(svm.send_transaction(tx).is_err());
            assert!(svm.get_account(&terms).is_none());
            assert!(svm.get_account(&claim).is_none());
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).mined_total,
                reward
            );
            println!(
                "{}",
                json!({"tip_route_case":{"mode":mode,"token_program":token.to_string(),"count":count,"reward":reward,"tip":offered,"paid":paid,"recipient":recipient.pubkey().to_string(),"paid_to":paid_to.to_string(),"rent_recovered":rent}})
            );
        }
    }
}

fn consent_instruction(recipient: &Keypair, digest: &[u8; 32]) -> Instruction {
    solana_ed25519_program::new_ed25519_instruction_with_signature(
        digest,
        recipient.sign_message(digest).as_array(),
        recipient.pubkey().as_array(),
    )
}
fn detached_tip_transaction(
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

#[test]
fn native_pda_legacy_economic_cpi_remains_refused() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let sponsor = Keypair::new();
        svm.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
        let controller = Address::from_str_const("3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA");
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        svm.airdrop(&recipient, 1_000_000).unwrap();
        svm.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut svm, 100, 10);
        let mut params = parameters([55; 32]);
        params.epoch_budget = 5;
        params.era_length = 2;
        params.airdrop_ceiling = 0;
        params.earliest_start = 100;
        let currency = currency_address(&sponsor, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut svm,
            &sponsor,
            None,
            create_for_token(&sponsor, &mint, params, token),
        );
        let epoch = start(&mut svm, &sponsor, currency, 1, None, None);
        seed(&mut svm, &sponsor, currency, epoch);
        let mut p = proof(&svm, &sponsor, currency, epoch, recipient);
        p.commitment = tip_commitment_for_test(&svm, currency, epoch, &p, 2, None);
        let commitment = commitment(&mut svm, &sponsor, currency, epoch, &p);
        let e: solana::NativeEpoch = state(&svm, epoch);
        time(&mut svm, e.commit_deadline as i64, 12);
        upload(&mut svm, &sponsor, currency, epoch, &p);
        let mut step = 0;
        while state::<solana::NativeVerification>(&svm, p.address)
            .core
            .verified
            == 0
        {
            send(&mut svm, &sponsor, None, advance(currency, epoch, &p, step));
            step += 1;
        }
        let legacy = admit_tip(
            &sponsor,
            Some(recipient),
            currency,
            epoch,
            &p,
            commitment,
            2,
            None,
        );
        let mut forwarded = legacy.clone();
        forwarded.program_id = controller;
        for account in &mut forwarded.accounts {
            if account.pubkey == recipient {
                account.is_signer = false;
            }
        }
        forwarded.accounts.push(
            anchor_lang::solana_program::instruction::AccountMeta::new_readonly(
                solana::id(),
                false,
            ),
        );
        let instructions = vec![
            solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
                1_400_000,
            ),
            automatic_prefix(&svm, &sponsor, &legacy).unwrap(),
            forwarded,
        ];
        let transaction = VersionedTransaction::try_new(
            VersionedMessage::Legacy(Message::new_with_blockhash(
                &instructions,
                Some(&sponsor.pubkey()),
                &svm.latest_blockhash(),
            )),
            &[&sponsor],
        )
        .unwrap();
        let result = svm.send_transaction(transaction);
        println!(
            "{}",
            json!({"pda_tip_baseline":{"token_program":token.to_string(),"error":result.as_ref().err().map(|e|format!("{:?}",e.err)),
            "logs":result.as_ref().err().map(|e|e.meta.logs.clone()),"full_verifier_steps":step}})
        );
        // Genuine authority does not bypass the preserved economic CPI guard.
        let failure = result.unwrap_err();
        assert!(format!("{:?}", failure.err).contains("Custom(6017)"));
        assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
        assert!(svm.get_account(&claim_address(epoch, recipient)).is_none());
        assert!(svm
            .get_account(&tip_terms_address(claim_address(epoch, recipient)))
            .is_none());
    }
}

fn pda_tip_consent_address(claim: Address) -> Address {
    Address::find_program_address(
        &[solana::PDA_TIP_CONSENT_SEED, claim.as_ref()],
        &solana::id(),
    )
    .0
}
fn pda_tip_authorize(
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
    instruction.program_id = Address::new_from_array([37; 32]);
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
fn pda_tip_admit(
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
fn pda_tip_bundle(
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
fn pda_tip_transaction(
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

#[test]
fn native_pda_tip_handoff_authorizes_exact_recipient_and_preserves_atomic_routes() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut base = LiteSVM::new();
        let sponsor = Keypair::new();
        base.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
        let controller = Address::new_from_array([37; 32]);
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        base.airdrop(&recipient, 1_000_000).unwrap();
        base.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        base.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        base.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut base, 100, 10);
        let mut params = parameters([56; 32]);
        params.epoch_budget = 5;
        params.era_length = 2;
        params.airdrop_ceiling = 0;
        params.earliest_start = 100;
        let currency = currency_address(&sponsor, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut base,
            &sponsor,
            None,
            create_for_token(&sponsor, &mint, params, token),
        );
        let epoch = start(&mut base, &sponsor, currency, 1, None, None);
        seed(&mut base, &sponsor, currency, epoch);
        let mut p = proof(&base, &sponsor, currency, epoch, recipient);
        let mut commitments = Vec::new();
        for route in [
            None,
            Some(sponsor.pubkey()),
            Some(System::id()),
            Some(recipient),
        ] {
            p.commitment = tip_commitment_for_test(&base, currency, epoch, &p, 2, route);
            commitments.push((route, commitment(&mut base, &sponsor, currency, epoch, &p)));
        }
        let e: solana::NativeEpoch = state(&base, epoch);
        time(&mut base, e.commit_deadline as i64, 12);
        upload(&mut base, &sponsor, currency, epoch, &p);
        let mut steps = 0;
        while state::<solana::NativeVerification>(&base, p.address)
            .core
            .verified
            == 0
        {
            send(
                &mut base,
                &sponsor,
                None,
                advance(currency, epoch, &p, steps),
            );
            steps += 1;
        }
        let claim = claim_address(epoch, recipient);
        let consent = pda_tip_consent_address(claim);
        let terms = tip_terms_address(claim);
        // The seed mutation is also transactional: a refused authorization
        // rolls it back, while an explicitly separate standalone step commits.
        {
            let mut seeded = base.clone();
            time(&mut seeded, 111, 13);
            seeded.set_sysvar(&SlotHashes::new(&[(12, [29u8; 32].into())]));
            let before_currency = seeded.get_account(&currency).unwrap();
            let latest = epoch_address(currency, 2);
            let before_latest = seeded.get_account(&latest).unwrap();
            let mut instructions = pda_tip_bundle(
                &seeded,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                true,
            );
            instructions[3].data = solana::instruction::AdmitNativePdaTip {
                tip: 1,
                payee: None,
            }
            .data();
            let failure = seeded
                .send_transaction(pda_tip_transaction(&seeded, &sponsor, instructions))
                .unwrap_err();
            assert!(format!("{:?}", failure.err).contains("Custom(6021)"));
            assert_eq!(
                seeded.get_account(&currency).unwrap().data,
                before_currency.data
            );
            assert_eq!(
                seeded.get_account(&latest).unwrap().data,
                before_latest.data
            );
            assert!(seeded.get_account(&consent).is_none());
            seeded.expire_blockhash();
            let prefix = pda_tip_bundle(
                &seeded,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                false,
            )[0]
            .clone();
            let metadata = seeded
                .send_transaction(pda_tip_transaction(&seeded, &sponsor, vec![prefix]))
                .unwrap();
            assert_ne!(state::<solana::NativeEpoch>(&seeded, latest).seed, [0; 32]);
            assert_eq!(
                state::<solana::NativeCurrency>(&seeded, currency).seeded_count,
                2
            );
            println!(
                "{}",
                json!({"pda_seed_atomicity":{"token_program":token.to_string(),
                "refused_compute_units":failure.meta.compute_units_consumed,"standalone_compute_units":metadata.compute_units_consumed,
                "refused_seed_rolled_back":true,"standalone_seed_committed":true}})
            );
        }
        // Move only the owned test Clock: the next standalone step genuinely
        // creates epoch3, still within epoch1's original proof deadline124.
        time(&mut base, 120, 22);
        // Standalone Advance is independently valid and commits when alone.
        {
            let mut svm = base.clone();
            let instructions = pda_tip_bundle(
                &svm,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                false,
            );
            let before = svm.get_account(&sponsor.pubkey()).unwrap().lamports;
            let metadata = svm
                .send_transaction(pda_tip_transaction(
                    &svm,
                    &sponsor,
                    vec![instructions[0].clone()],
                ))
                .unwrap();
            let rent = svm
                .get_account(&epoch_address(currency, 3))
                .unwrap()
                .lamports;
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
                3
            );
            assert_eq!(
                before - svm.get_account(&sponsor.pubkey()).unwrap().lamports,
                metadata.fee + rent
            );
            assert!(svm.get_account(&consent).is_none());
            println!(
                "{}",
                json!({"pda_standalone_advance":{"token_program":token.to_string(),
                "compute_units":metadata.compute_units_consumed,"fee_lamports":metadata.fee,"epoch_rent":rent}})
            );
        }
        for case in [
            "omitted-admission-caught",
            "different-terms-caught",
            "different-payer",
            "different-claim",
            "different-proof",
            "different-recipient",
            "missing-signature",
            "reordered-prefix",
            "missing-prefix",
            "above-cap",
        ] {
            let mut svm = base.clone();
            let before_currency = svm.get_account(&currency).unwrap();
            let before_epoch = svm.get_account(&epoch).unwrap();
            let before_payer = svm.get_account(&sponsor.pubkey()).unwrap().lamports;
            let mut instructions = pda_tip_bundle(
                &svm,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                case.ends_with("caught"),
            );
            match case {
                "omitted-admission-caught" => instructions.truncate(2),
                "different-terms-caught" => {
                    instructions[3].data = solana::instruction::AdmitNativePdaTip {
                        tip: 1,
                        payee: None,
                    }
                    .data()
                }
                "different-payer" => instructions[3].accounts[0].pubkey = recipient,
                "different-claim" => instructions[3].accounts[5].pubkey = terms,
                "different-proof" => instructions[3].accounts[3].pubkey = commitments[0].1,
                "different-recipient" => instructions[1].accounts[8].pubkey = System::id(),
                "missing-signature" => {
                    let i = instructions[1].data.len() - 2;
                    instructions[1].data[i] = 0;
                }
                "reordered-prefix" => instructions.swap(1, 2),
                "missing-prefix" => {
                    instructions.remove(0);
                }
                "above-cap" => {
                    instructions = pda_tip_bundle(
                        &svm,
                        &sponsor,
                        currency,
                        epoch,
                        &p,
                        commitments[0].1,
                        6,
                        None,
                        true,
                        false,
                    );
                }
                _ => unreachable!(),
            }
            // A wrong payer cannot be an outer signer without its private key.
            // Keep it readonly here so the exact following-admission binding,
            // rather than message signature validation, rejects the attempt.
            if case == "different-payer" {
                instructions[3].accounts[0].is_signer = false;
            }
            let tx = pda_tip_transaction(&svm, &sponsor, instructions);
            let packet = wincode::serialize(&tx).unwrap().len();
            let failure = svm.send_transaction(tx).unwrap_err();
            if case.ends_with("caught") {
                assert!(format!("{:?}", failure.err).contains("Custom(6021)"));
                assert!(failure
                    .meta
                    .logs
                    .iter()
                    .any(|l| l.contains("pda-controller-before-consent catch=true")));
                assert!(
                    !failure
                        .meta
                        .logs
                        .iter()
                        .any(|l| l.contains("pda-controller-after-consent")),
                    "pinned SVM aborts the CPI syscall before guest can catch its error"
                );
            }
            assert_eq!(
                svm.get_account(&currency).unwrap().data,
                before_currency.data
            );
            assert_eq!(svm.get_account(&epoch).unwrap().data, before_epoch.data);
            assert!(svm.get_account(&epoch_address(currency, 3)).is_none());
            for account in [consent, claim, terms] {
                assert!(svm.get_account(&account).is_none());
            }
            assert_eq!(
                before_payer - svm.get_account(&sponsor.pubkey()).unwrap().lamports,
                failure.meta.fee
            );
            println!(
                "{}",
                json!({"pda_tip_refused":{"case":case,"token_program":token.to_string(),
                "error":format!("{:?}",failure.err),"packet_bytes":packet,"compute_units":failure.meta.compute_units_consumed,
                "fee_lamports":failure.meta.fee,"new_consent_rent":0,"economic_state_unchanged":true,
                "caught_success":false}})
            );
        }
        for (route, commitment) in commitments {
            let mut svm = base.clone();
            let instructions = pda_tip_bundle(
                &svm, &sponsor, currency, epoch, &p, commitment, 2, route, true, false,
            );
            let tx = pda_tip_transaction(&svm, &sponsor, instructions);
            let packet = wincode::serialize(&tx).unwrap().len();
            assert!(packet <= 1232);
            let metadata = svm.send_transaction(tx).unwrap();
            let stored: solana::NativeTip = state(&svm, terms);
            assert_eq!(stored.paid_to, route.unwrap_or(recipient));
            assert_eq!(stored.recipient, recipient);
            assert_eq!(stored.rent_recipient, sponsor.pubkey());
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 1);
            assert_eq!(
                state::<solana::NativeClaim>(&svm, claim).admitted,
                solana::TIPPED_CLAIM
            );
            assert!(
                svm.get_account(&consent).is_none(),
                "transaction-local authorization rent is recovered"
            );
            println!(
                "{}",
                json!({"pda_tip_admission":{"token_program":token.to_string(),"open_route":route.is_none(),
                "packet_bytes":packet,"compute_units":metadata.compute_units_consumed,"fee_lamports":metadata.fee,
                "consent_bytes":std::mem::size_of::<solana::NativePdaTipConsent>()+8,"full_verifier_steps":steps}})
            );
            // A new transaction cannot recreate consumed consent for a second
            // admission: the original claim/terms identity and count persist.
            let before_count = state::<solana::NativeEpoch>(&svm, epoch).count;
            svm.expire_blockhash();
            let replay = pda_tip_bundle(
                &svm, &sponsor, currency, epoch, &p, commitment, 2, route, true, false,
            );
            let rejected = svm
                .send_transaction(pda_tip_transaction(&svm, &sponsor, replay))
                .unwrap_err();
            assert_eq!(
                state::<solana::NativeEpoch>(&svm, epoch).count,
                before_count
            );
            assert!(svm.get_account(&consent).is_none());
            println!(
                "{}",
                json!({"pda_tip_replay_refused":{"token_program":token.to_string(),
                "error":format!("{:?}",rejected.err),"count":before_count,"compute_units":rejected.meta.compute_units_consumed}})
            );
            let paid_to = route.unwrap_or(recipient);
            for owner in [recipient, paid_to] {
                send(
                    &mut svm,
                    &sponsor,
                    None,
                    tip_ata(&sponsor, owner, mint, token),
                );
            }
            time(&mut svm, e.proof_deadline as i64, 20);
            send(
                &mut svm,
                &sponsor,
                None,
                collect_tip(&sponsor, currency, epoch, mint, recipient, paid_to, token),
            );
            let principal = if paid_to == recipient { 5 } else { 3 };
            assert_eq!(
                token_amount(&svm, destination_for_token(mint, recipient, token)),
                principal
            );
            if paid_to != recipient {
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, paid_to, token)),
                    2
                );
            }
            assert_eq!(
                state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency))
                    .mined_total,
                5
            );
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).mined_total,
                5
            );
        }
    }
}

#[test]
fn native_pda_prework_old_hook_cannot_authorize_without_verified_work() {
    let mut svm = LiteSVM::new();
    let sponsor = Keypair::new();
    svm.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
    let controller = Address::new_from_array([37; 32]);
    let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
    svm.airdrop(&recipient, 1_000_000).unwrap();
    svm.add_program(
        controller,
        include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
    )
    .unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    time(&mut svm, 100, 10);
    let mut params = parameters([96; 32]);
    params.epoch_budget = 5;
    params.earliest_start = 100;
    let currency = currency_address(&sponsor, &params);
    let mint = mint_address(currency, &params.genesis);
    send(&mut svm, &sponsor, None, create(&sponsor, &mint, params));
    let epoch = start(&mut svm, &sponsor, currency, 1, None, None);
    seed(&mut svm, &sponsor, currency, epoch);
    // These are requested addresses only: no verification/commitment state or C
    // computation exists in this freshly seeded epoch.
    let p = Proof {
        data: vec![],
        hint: 0,
        commitment: [0; 32],
        transcript: [0; 32],
        address: Address::new_from_array([93; 32]),
        recipient,
    };
    let commitment = Address::new_from_array([94; 32]);
    let call = pda_tip_authorize(
        &sponsor, currency, epoch, &p, commitment, 2, None, true, false,
    );
    let prefix = advance_epoch_instruction(&sponsor, currency, Some(epoch), 2, Some(epoch));
    let result = svm.send_transaction(pda_tip_transaction(&svm, &sponsor, vec![prefix, call]));
    let failure = result.unwrap_err();
    println!(
        "{}",
        json!({"old_prework_hook":{"error":format!("{:?}",failure.err),"logs":failure.meta.logs,"proof_exists":svm.get_account(&p.address).is_some(),"count":state::<solana::NativeEpoch>(&svm,epoch).count}})
    );
    assert!(svm.get_account(&p.address).is_none());
    assert!(svm
        .get_account(&pda_tip_consent_address(claim_address(epoch, recipient)))
        .is_none());
    // Distinguishing desired pre-work acceptance is RED on the old hook.
    assert!(
        !result_is_prework_approval(&svm, epoch, recipient),
        "old hook stays post-proof only"
    );
}
fn result_is_prework_approval(svm: &LiteSVM, epoch: Address, recipient: Address) -> bool {
    svm.get_account(&pda_tip_consent_address(claim_address(epoch, recipient)))
        .is_some()
}

fn pda_work_receipt(currency: Address, epoch: Address, recipient: Address) -> Address {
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
fn pda_work_call(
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
    call.program_id = Address::new_from_array([37; 32]);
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
#[test]
fn native_pda_prework_receipt_authenticates_before_work_and_has_bounded_lifetime() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
        let controller = Address::new_from_array([37; 32]);
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        svm.airdrop(&recipient, 1_000_000).unwrap();
        svm.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut svm, 100, 10);
        let mut params = parameters([97; 32]);
        params.epoch_budget = 5;
        params.earliest_start = 100;
        let currency = currency_address(&payer, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut svm,
            &payer,
            None,
            create_for_token(&payer, &mint, params, token),
        );
        let epoch = start(&mut svm, &payer, currency, 1, None, None);
        let receipt = pda_work_receipt(currency, epoch, recipient);
        let prefix = || {
            ix(
                solana::instruction::CheckEpochAdvance {},
                solana::accounts::CheckEpochAdvanceAccountConstraints {
                    currency,
                    latest_epoch: Some(epoch),
                    slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                },
            )
        };
        seed(&mut svm, &payer, currency, epoch);
        let seeded = svm.clone();
        let e: solana::NativeEpoch = state(&svm, epoch);
        for (name, tip, sign, clock) in [
            ("unsigned", 2, false, 101),
            ("zero", 0, true, 101),
            ("over-budget", 6, true, 101),
            ("deadline", 2, true, e.commit_deadline as i64),
        ] {
            let mut bank = seeded.clone();
            time(&mut bank, clock, 20);
            let before = bank.get_balance(&payer.pubkey()).unwrap();
            let call = pda_work_call(&payer, currency, epoch, recipient, tip, None, sign);
            // Explicit Check cannot silently advance the tested work-window boundary.
            let control_prefix = if name == "deadline" {
                advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch))
            } else {
                prefix()
            };
            let transaction = pda_tip_transaction(&bank, &payer, vec![control_prefix, call]);
            let packet = wincode::serialize(&transaction).unwrap().len();
            let refusal = bank.send_transaction(transaction).unwrap_err();
            assert!(bank.get_account(&receipt).is_none());
            assert_eq!(before - bank.get_balance(&payer.pubkey()).unwrap(), 5000);
            assert_eq!(state::<solana::NativeEpoch>(&bank, epoch).count, 0);
            assert_eq!(
                state::<solana::NativeCurrency>(&bank, currency).latest_epoch,
                1
            );
            println!(
                "{}",
                json!({"pda_prework_refused":{"case":name,"token":token.to_string(),"error":format!("{:?}",refusal.err),"packet_bytes":packet,"compute_units":refusal.meta.compute_units_consumed,"fee":5000}})
            );
        }
        let call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        let transaction = pda_tip_transaction(&svm, &payer, vec![prefix(), call]);
        let packet = wincode::serialize(&transaction).unwrap().len();
        let before = svm.get_balance(&payer.pubkey()).unwrap();
        let result = svm.send_transaction(transaction).unwrap();
        let data: solana::NativePdaWorkConsent = state(&svm, receipt);
        let account = svm.get_account(&receipt).unwrap();
        assert_eq!(
            before - svm.get_balance(&payer.pubkey()).unwrap(),
            5000 + account.lamports
        );
        assert_eq!(data.currency, currency);
        assert_eq!(data.epoch, epoch);
        assert_eq!(data.recipient, recipient);
        assert_eq!(data.controller, controller);
        assert_eq!(data.rent_recipient, payer.pubkey());
        assert_eq!(data.seed, e.seed);
        assert_eq!(data.proof_deadline, e.proof_deadline);
        assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
        println!(
            "{}",
            json!({"pda_prework_created":{"token":token.to_string(),"packet_bytes":packet,"compute_units":result.compute_units_consumed,"state_bytes":account.data.len(),"rent":account.lamports,"payer_debit":before-svm.get_balance(&payer.pubkey()).unwrap(),"epoch":epoch.to_string(),"recipient":recipient.to_string()}})
        );
        // Rotate the genuine bank blockhash: exercise account reinitialization,
        // rather than a transaction-signature cache AlreadyProcessed refusal.
        svm.expire_blockhash();
        let replay = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        let before_replay = svm.get_balance(&payer.pubkey()).unwrap();
        let refused = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![prefix(), replay]))
            .unwrap_err();
        println!(
            "{}",
            json!({"pda_prework_reinitialization":{"token":token.to_string(),"error":format!("{:?}",refused.err),"logs":refused.meta.logs}})
        );
        assert!(!format!("{:?}", refused.err).contains("AlreadyProcessed"));
        assert!(
            refused
                .meta
                .logs
                .iter()
                .any(|line| line.contains("already in use")),
            "{:?}",
            refused.meta.logs
        );
        assert_eq!(svm.get_account(&receipt).unwrap(), account);
        assert_eq!(
            before_replay - svm.get_balance(&payer.pubkey()).unwrap(),
            5000
        );
        let close = ix(
            solana::instruction::CloseNativePdaWork {},
            solana::accounts::CloseNativePdaWorkAccountConstraints {
                currency,
                receipt,
                refund: payer.pubkey(),
                instructions: solana_sdk_ids::sysvar::instructions::id(),
            },
        );
        for boundary in [e.proof_deadline - 1, e.proof_deadline] {
            let mut bank = svm.clone();
            time(&mut bank, boundary as i64, 40);
            let advance = advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch));
            assert!(bank
                .send_transaction(pda_tip_transaction(
                    &bank,
                    &payer,
                    vec![advance, close.clone()]
                ))
                .is_err());
            assert_eq!(bank.get_account(&receipt).unwrap(), account);
        }
        time(&mut svm, (e.proof_deadline + 1) as i64, 41);
        let advance = advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch));
        let before = svm.get_balance(&payer.pubkey()).unwrap();
        let result = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![advance, close]))
            .unwrap();
        assert!(svm.get_account(&receipt).is_none());
        let next_rent = svm
            .get_account(&epoch_address(currency, 2))
            .unwrap()
            .lamports;
        assert_eq!(
            svm.get_balance(&payer.pubkey()).unwrap() as i128 - before as i128,
            account.lamports as i128 - next_rent as i128 - 5000
        );
        let latest = epoch_address(currency, 2);
        let prefix = ix(
            solana::instruction::CheckEpochAdvance {},
            solana::accounts::CheckEpochAdvanceAccountConstraints {
                currency,
                latest_epoch: Some(latest),
                slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
            },
        );
        let call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        let result_late = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![prefix, call]))
            .unwrap_err();
        assert!(svm.get_account(&receipt).is_none());
        println!(
            "{}",
            json!({"pda_prework_closed":{"token":token.to_string(),"refunded_rent":account.lamports,"new_epoch_rent":next_rent,"compute_units":result.compute_units_consumed,"late_recreate":format!("{:?}",result_late.err)}})
        );
    }
}

#[test]
fn native_pda_prework_authority_domain_and_refund_refusals() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let payer = Keypair::new();
        let wallet = Keypair::new();
        svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
        svm.airdrop(&wallet.pubkey(), 1_000_000).unwrap();
        let controller = Address::new_from_array([37; 32]);
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        svm.airdrop(&recipient, 1_000_000).unwrap();
        svm.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut svm, 100, 10);
        let mut params = parameters([98; 32]);
        params.epoch_budget = 5;
        params.earliest_start = 100;
        let currency = currency_address(&payer, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut svm,
            &payer,
            None,
            create_for_token(&payer, &mint, params, token),
        );
        let epoch = start(&mut svm, &payer, currency, 1, None, None);
        let unseeded = svm.clone();
        seed(&mut svm, &payer, currency, epoch);
        let mut foreign = parameters([99; 32]);
        foreign.epoch_budget = 5;
        foreign.earliest_start = 100;
        let other_currency = currency_address(&payer, &foreign);
        let other_mint = mint_address(other_currency, &foreign.genesis);
        send(
            &mut svm,
            &payer,
            None,
            create_for_token(&payer, &other_mint, foreign, token),
        );
        let other_epoch = start(&mut svm, &payer, other_currency, 1, None, None);
        let receipt = pda_work_receipt(currency, epoch, recipient);
        let prefix = || {
            ix(
                solana::instruction::CheckEpochAdvance {},
                solana::accounts::CheckEpochAdvanceAccountConstraints {
                    currency,
                    latest_epoch: Some(epoch),
                    slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                },
            )
        };
        for case in [
            "unseeded",
            "currency",
            "epoch",
            "recipient-receipt",
            "on-curve",
        ] {
            let mut bank = if case == "unseeded" {
                unseeded.clone()
            } else {
                svm.clone()
            };
            let mut call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
            match case {
                "currency" => {
                    call.accounts[1].pubkey = other_currency;
                    call.accounts[4].pubkey = pda_work_receipt(other_currency, epoch, recipient);
                }
                "epoch" => {
                    call.accounts[2].pubkey = other_epoch;
                    call.accounts[4].pubkey = pda_work_receipt(currency, other_epoch, recipient);
                }
                "recipient-receipt" => {
                    call.accounts[4].pubkey = pda_work_receipt(currency, epoch, wallet.pubkey())
                }
                "on-curve" => {
                    call.accounts[3].pubkey = wallet.pubkey();
                    call.accounts[3].is_signer = true;
                    call.accounts[4].pubkey = pda_work_receipt(currency, epoch, wallet.pubkey());
                    call.data = anchor_lang::solana_program::hash::hash(
                        b"global:forward_native_wallet_work",
                    )
                    .to_bytes()[..8]
                        .to_vec();
                    call.data.extend(
                        solana::instruction::AuthorizeNativePdaWork {
                            tip: 2,
                            payee: None,
                        }
                        .data()[8..]
                            .iter(),
                    );
                }
                _ => {}
            }
            let control = if case == "unseeded" {
                advance_epoch_instruction(&payer, currency, Some(epoch), 2, None)
            } else {
                prefix()
            };
            let instructions = [
                solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
                    1_400_000,
                ),
                control,
                call.clone(),
            ];
            let signers: Vec<&dyn Signer> = if case == "on-curve" {
                vec![&payer, &wallet]
            } else {
                vec![&payer]
            };
            let tx = VersionedTransaction::try_new(
                VersionedMessage::Legacy(Message::new_with_blockhash(
                    &instructions,
                    Some(&payer.pubkey()),
                    &bank.latest_blockhash(),
                )),
                &signers,
            )
            .unwrap();
            let before = bank.get_balance(&payer.pubkey()).unwrap();
            let result = bank.send_transaction(tx).unwrap_err();
            let error = format!("{:?}", result.err);
            if case == "unseeded" {
                assert!(error.contains("Custom(6008)"), "{error}");
            }
            if case == "on-curve" {
                assert!(error.contains("Custom(6019)"), "{error}");
            }
            assert!(bank.get_account(&receipt).is_none());
            assert!(bank.get_account(&call.accounts[4].pubkey).is_none());
            assert_eq!(state::<solana::NativeEpoch>(&bank, epoch).count, 0);
            assert_eq!(
                before - bank.get_balance(&payer.pubkey()).unwrap(),
                if case == "on-curve" { 10000 } else { 5000 }
            );
            println!(
                "{}",
                json!({"pda_prework_authority_refused":{"case":case,"token":token.to_string(),"error":error,"fee":result.meta.fee,"CU":result.meta.compute_units_consumed}})
            );
        }
        let call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        svm.send_transaction(pda_tip_transaction(&svm, &payer, vec![prefix(), call]))
            .unwrap();
        let original = svm.get_account(&receipt).unwrap();
        let e: solana::NativeEpoch = state(&svm, epoch);
        time(&mut svm, (e.proof_deadline + 1) as i64, 50);
        let close = ix(
            solana::instruction::CloseNativePdaWork {},
            solana::accounts::CloseNativePdaWorkAccountConstraints {
                currency,
                receipt,
                refund: wallet.pubkey(),
                instructions: solana_sdk_ids::sysvar::instructions::id(),
            },
        );
        let before = svm.get_balance(&payer.pubkey()).unwrap();
        let wallet_before = svm.get_balance(&wallet.pubkey());
        let advance = advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch));
        let refusal = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![advance, close]))
            .unwrap_err();
        assert_eq!(svm.get_account(&receipt).unwrap(), original);
        assert_eq!(svm.get_balance(&wallet.pubkey()), wallet_before);
        assert_eq!(before - svm.get_balance(&payer.pubkey()).unwrap(), 5000);
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
            1
        );
        println!(
            "{}",
            json!({"pda_prework_authority_refused":{"case":"redirected-refund","token":token.to_string(),"error":format!("{:?}",refusal.err),"fee":refusal.meta.fee}})
        );
    }
}
