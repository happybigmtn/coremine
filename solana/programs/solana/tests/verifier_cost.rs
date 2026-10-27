use anchor_lang::{
    accounts::Account, bytemuck, prelude::Address, programs::System,
    solana_program::instruction::Instruction, Id, InstructionData, Space, ToAccountMetas,
};
use anchor_v2_testing::{
    litesvm::LiteSVM, Keypair, Message, Signer, VersionedMessage, VersionedTransaction,
};
use serde_json::{json, Value};

fn fixture() -> Vec<u8> {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../docs/specs/perp-mining-vectors/vectors.json"
    ))
    .unwrap();
    let case = vectors["accepted"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "sequential-direct")
        .unwrap();
    let integer = |value: &Value, length: usize| {
        let text = value.as_str().unwrap().trim_start_matches("0x");
        let mut bytes = hex::decode(format!("{:0>width$}", text, width = length * 2)).unwrap();
        bytes.reverse();
        bytes
    };
    let mut bytes = integer(&vectors["modulus"]["N"], 256);
    bytes.extend(integer(&case["base"]["g"], 256));
    bytes.extend(integer(&case["result"]["y"], 256));
    bytes.extend(integer(&case["proof"]["pi"], 256));
    bytes.extend(integer(&case["prime"]["candidate"], 32));
    bytes.extend(
        case["mine"]["T"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            .to_le_bytes(),
    );
    bytes.extend(case["mine"]["R"].as_u64().unwrap().to_le_bytes());
    bytes.extend(case["mine"]["chain_id"].as_u64().unwrap().to_le_bytes());
    bytes.extend(
        hex::decode(
            case["mine"]["contract"]
                .as_str()
                .unwrap()
                .trim_start_matches("0x"),
        )
        .unwrap(),
    );
    bytes.extend(case["epoch"].as_u64().unwrap().to_le_bytes());
    bytes.extend(hex::decode(case["seed"].as_str().unwrap().trim_start_matches("0x")).unwrap());
    bytes
        .extend(hex::decode(case["recipient"].as_str().unwrap().trim_start_matches("0x")).unwrap());
    bytes.extend(case["prime"]["hint"].as_u64().unwrap().to_le_bytes()[..2].iter());
    bytes.extend([0u8; 6]);
    assert_eq!(bytes.len(), 1168);
    bytes
}

fn send(
    svm: &mut LiteSVM,
    payer: &Keypair,
    extra: Option<&Keypair>,
    instruction: Instruction,
) -> (u64, u32, usize) {
    let blockhash = svm.latest_blockhash();
    let limit = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
        1_400_000,
    );
    let message =
        Message::new_with_blockhash(&[limit, instruction], Some(&payer.pubkey()), &blockhash);
    let mut signers = vec![payer];
    if let Some(extra) = extra {
        signers.push(extra);
    }
    let transaction =
        VersionedTransaction::try_new(VersionedMessage::Legacy(message), &signers).unwrap();
    let size = wincode::serialize(&transaction).unwrap().len();
    assert!(
        size <= 1232,
        "real transaction exceeds packet limit: {size}"
    );
    let writes: Vec<String> = if let VersionedMessage::Legacy(message) = &transaction.message {
        message
            .account_keys
            .iter()
            .enumerate()
            .filter(|(i, _)| message.is_maybe_writable(*i, None))
            .map(|(_, key)| key.to_string())
            .collect()
    } else {
        unreachable!()
    };
    let result = svm.send_transaction(transaction).unwrap();
    println!(
        "{}",
        json!({"transaction":{"compute_units":result.compute_units_consumed,
        "loaded_account_bytes":result.loaded_accounts_data_size,"packet_bytes":size,
        "fee_lamports":result.fee,"writable_accounts":writes}})
    );
    (
        result.compute_units_consumed,
        result.loaded_accounts_data_size,
        size,
    )
}

fn initialized(svm: &mut LiteSVM, payer: &Keypair, data: &[u8]) -> Address {
    let transcript = solana::software::transcript(data);
    let (verification, _) = Address::find_program_address(
        &[b"verification", payer.pubkey().as_ref(), &transcript],
        &solana::id(),
    );
    let init = Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::InitializeVerification { transcript }.data(),
        solana::accounts::InitializeVerification {
            payer: payer.pubkey(),
            verification,
            system_program: System::id(),
        }
        .to_account_metas(None),
    );
    let before = svm.get_account(&payer.pubkey()).unwrap().lamports;
    let setup = send(svm, payer, None, init);
    let rent = svm.get_account(&verification).unwrap().lamports;
    let payer_delta = before - svm.get_account(&payer.pubkey()).unwrap().lamports;
    assert_eq!(payer_delta, rent + 5000);
    println!(
        "{}",
        json!({"initialize_economics":{"state_rent_lamports":rent,
        "payer_debit_lamports":payer_delta,"base_fee_lamports":5000}})
    );
    let mut upload_costs = vec![];
    assert_eq!(
        svm.get_account(&verification).unwrap().data.len(),
        <Account<solana::Verification> as Space>::INIT_SPACE
    );
    for chunk in data.chunks(256) {
        let instruction = Instruction::new_with_bytes(
            solana::id(),
            &solana::instruction::WriteVerification {
                chunk: chunk.to_vec(),
            }
            .data(),
            solana::accounts::WriteVerification {
                authority: payer.pubkey(),
                verification,
            }
            .to_account_metas(None),
        );
        upload_costs.push(send(svm, payer, None, instruction));
    }
    println!(
        "{}",
        json!({"phase":"setup", "initialize":setup, "uploads":upload_costs,
        "verification_account_bytes":<Account<solana::Verification> as Space>::INIT_SPACE})
    );
    verification
}

#[test]
#[ignore = "conditional SDK4 ModExp feature probe; explicit feature flag required; default-feature proof covered below"]
fn rsa2048_and_64_primality_rounds_in_sbf() {
    let payer = Keypair::new();
    let mut features = LiteSVM::mainnet_feature_set();
    let precompile_active = features.is_active(&agave_feature_set::enable_big_mod_exp_syscall::ID);
    println!(
        "{}",
        json!({"mainnet_snapshot_modexp_active":precompile_active})
    );
    if std::env::var_os("COREMINE_ENABLE_MODEXP").is_some() {
        features.activate(&agave_feature_set::enable_big_mod_exp_syscall::ID, 0);
    }
    let mut svm = LiteSVM::new().with_feature_set(features).with_builtins();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    svm.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();
    let verification = initialized(&mut svm, &payer, &fixture());
    let instruction = Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::MeasureModexp {}.data(),
        solana::accounts::WriteVerification {
            authority: payer.pubkey(),
            verification,
        }
        .to_account_metas(None),
    );
    let verified = send(&mut svm, &payer, None, instruction);
    let account = svm.get_account(&verification).unwrap();
    let state: &solana::Verification = bytemuck::from_bytes(&account.data[8..]);
    assert_eq!(state.verified, 0);
    assert_eq!(&state.software_result[..8], &1u64.to_le_bytes());
    assert_eq!(state.length, 1168);
    println!(
        "{}",
        json!({"phase":"verify", "compute_units":verified.0,
        "loaded_account_bytes":verified.1,"transaction_bytes":verified.2,
        "rounds":64,"rsa_bits":2048})
    );
}

#[test]
fn software_rsa2048_multiply_with_default_features() {
    let payer = Keypair::new();
    let mut svm = LiteSVM::new();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    svm.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();
    let data = fixture();
    let verification = initialized(&mut svm, &payer, &data);
    let repetitions: u32 = std::env::var("COREMINE_SOFTWARE_MULTIPLICATIONS")
        .unwrap_or("1".to_owned())
        .parse()
        .unwrap();
    let instruction = Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::SoftwareMultiply { repetitions }.data(),
        solana::accounts::WriteVerification {
            authority: payer.pubkey(),
            verification,
        }
        .to_account_metas(None),
    );
    let measured = send(&mut svm, &payer, None, instruction);
    let account = svm.get_account(&verification).unwrap();
    let state: &solana::Verification = bytemuck::from_bytes(&account.data[8..]);
    let n = num_bigint::BigUint::from_bytes_le(&data[..256]);
    let g = num_bigint::BigUint::from_bytes_le(&data[256..512]);
    let mut expected = g;
    for _ in 0..repetitions {
        expected = (&expected * &expected) % &n;
    }
    let mut expected = expected.to_bytes_le();
    expected.resize(256, 0);
    assert_eq!(state.software_result.as_slice(), expected);
    println!(
        "{}",
        json!({"phase":"software-rsa2048-multiply-default-features", "repetitions":repetitions,"compute_units":measured.0,
        "loaded_account_bytes":measured.1,"transaction_bytes":measured.2})
    );
}

#[test]
#[ignore = "single-transaction diagnostic exceeded1.4m at64rounds; full64-round bounded acceptance tested below"]
fn software_primality_with_default_features() {
    let payer = Keypair::new();
    let mut svm = LiteSVM::new();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    svm.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();
    let verification = initialized(&mut svm, &payer, &fixture());
    let rounds: u64 = std::env::var("COREMINE_SOFTWARE_ROUNDS")
        .unwrap_or("64".to_owned())
        .parse()
        .unwrap();
    let instruction = Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::SoftwarePrime { rounds }.data(),
        solana::accounts::WriteVerification {
            authority: payer.pubkey(),
            verification,
        }
        .to_account_metas(None),
    );
    let measured = send(&mut svm, &payer, None, instruction);
    let account = svm.get_account(&verification).unwrap();
    let state: &solana::Verification = bytemuck::from_bytes(&account.data[8..]);
    assert_eq!(&state.software_result[..8], &rounds.to_le_bytes());
    println!(
        "{}",
        json!({"phase":"software-primality-default-features", "compute_units":measured.0,
        "loaded_account_bytes":measured.1,"transaction_bytes":measured.2,"rounds":rounds})
    );
}

#[test]
fn full_chunked_software_proof_with_default_features_and_client_restart() {
    let payer = Keypair::new();
    let mut svm = LiteSVM::new();
    assert!(!LiteSVM::mainnet_feature_set()
        .is_active(&agave_feature_set::enable_big_mod_exp_syscall::ID));
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    svm.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();
    let verification = initialized(&mut svm, &payer, &fixture());
    let mut total = 0;
    let mut maximum = 0;
    let mut resumed_cursor = None;
    for chunk in 0..100 {
        // The next instruction is rebuilt from the persisted account address on
        // every request. No client-supplied arithmetic result or cursor is used.
        svm.expire_blockhash();
        let instruction = Instruction::new_with_bytes(
            solana::id(),
            &solana::instruction::VerifySoftwareChunk {}.data(),
            solana::accounts::WriteVerification {
                authority: payer.pubkey(),
                verification,
            }
            .to_account_metas(None),
        );
        let measured = send(&mut svm, &payer, None, instruction);
        total += measured.0;
        maximum = maximum.max(measured.0);
        let account = svm.get_account(&verification).unwrap();
        let state: &solana::Verification = bytemuck::from_bytes(&account.data[8..]);
        if chunk == 27 {
            resumed_cursor = Some((state.phase, state.next_round, state.processed_bits));
        }
        if state.verified == 1 {
            assert_eq!(state.next_round, 64);
            assert_eq!(state.phase, 4);
            assert!(resumed_cursor.unwrap().0 >= 1);
            println!(
                "{}",
                json!({"phase":"full-chunked-software-proof-default-features",
                "chunks":chunk+1,"total_compute_units":total,"maximum_compute_units":maximum,
                "loaded_account_bytes":measured.1,"transaction_bytes":measured.2,
                "rounds_completed":state.next_round,"resumed_cursor":resumed_cursor})
            );
            return;
        }
        assert_eq!(state.verified, 0);
    }
    panic!("valid proof did not finish inside the bounded instruction count");
}

fn engine() -> LiteSVM {
    let mut svm = LiteSVM::new();
    assert!(!LiteSVM::mainnet_feature_set()
        .is_active(&agave_feature_set::enable_big_mod_exp_syscall::ID));
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    svm
}

fn step(
    svm: &mut LiteSVM,
    payer: &Keypair,
    authority: &Keypair,
    address: Address,
) -> Result<(), String> {
    svm.expire_blockhash();
    let instruction = Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::VerifySoftwareChunk {}.data(),
        solana::accounts::WriteVerification {
            authority: authority.pubkey(),
            verification: address,
        }
        .to_account_metas(None),
    );
    let limit = solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
        1_400_000,
    );
    let message = Message::new_with_blockhash(
        &[limit, instruction],
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    let mut signers = vec![payer];
    if payer.pubkey() != authority.pubkey() {
        signers.push(authority);
    }
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(message), &signers).unwrap();
    match svm.send_transaction(tx) {
        Ok(result) => {
            println!(
                "{}",
                json!({"interleaved_step":{"payer":payer.pubkey().to_string(),
            "authority":authority.pubkey().to_string(),"verification":address.to_string(),
            "compute_units":result.compute_units_consumed,"fee_lamports":result.fee}})
            );
            Ok(())
        }
        Err(error) => Err(format!("{:?}", error)),
    }
}

fn refused_instruction(svm: &mut LiteSVM, payer: &Keypair, instruction: Instruction) -> String {
    svm.expire_blockhash();
    let message = Message::new_with_blockhash(
        &[instruction],
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(message), &[payer]).unwrap();
    format!("{:?}", svm.send_transaction(tx).unwrap_err())
}

fn cursor(svm: &LiteSVM, address: Address) -> (u64, u64, u64, u64) {
    let account = svm.get_account(&address).unwrap();
    let state: &solana::Verification = bytemuck::from_bytes(&account.data[8..]);
    (
        state.phase,
        state.next_round,
        state.processed_bits,
        state.verified,
    )
}

fn candidate(data: &[u8]) -> [u8; 32] {
    let ctx = &data[1072..];
    let word = |number: u64| {
        let mut bytes = [0u8; 32];
        bytes[24..].copy_from_slice(&number.to_be_bytes());
        bytes
    };
    let mut n = data[..256].to_vec();
    n.reverse();
    let mut g = data[256..512].to_vec();
    g.reverse();
    let mut y = data[512..768].to_vec();
    y.reverse();
    let hint = u16::from_le_bytes(ctx[88..90].try_into().unwrap()).to_be_bytes();
    let mut result = solana_keccak_hasher::hashv(&[
        b"PERP-prime",
        &word(u64::from_le_bytes(ctx[..8].try_into().unwrap())),
        &ctx[8..28],
        solana_keccak_hasher::hash(&n).as_ref(),
        &word(u64::from_le_bytes(ctx[28..36].try_into().unwrap())),
        &ctx[36..68],
        &word(u64::from_le_bytes(data[1056..1064].try_into().unwrap())),
        &ctx[68..88],
        &g,
        &y,
        &hint,
    ])
    .to_bytes();
    result[0] |= 128;
    result[31] |= 3;
    result.reverse();
    result
}

#[test]
fn bounded_full_predicate_invalid_proofs_domains_primes_and_resume() {
    let mut svm = engine();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    let original = fixture();
    assert_eq!(candidate(&original).as_slice(), &original[1024..1056]);
    // Every context mutation is included in a freshly authenticated upload hash;
    // rejection must come from recomputed mining bindings, not just a stale hash.
    for (name, offset) in [
        ("chain", 1072),
        ("deployment", 1080),
        ("epoch", 1100),
        ("seed", 1108),
        ("recipient", 1140),
        ("hint", 1160),
    ] {
        let mut data = original.clone();
        data[offset] ^= 1;
        let address = initialized(&mut svm, &payer, &data);
        let error = step(&mut svm, &payer, &payer, address).unwrap_err();
        assert_eq!(cursor(&svm, address), (0, 0, 0, 0));
        println!("{}", json!({"refused_binding":name,"error":error}));
    }
    for (name, range) in [
        ("result_one", 512..768),
        ("base_one", 256..512),
        ("proof_zero", 768..1024),
    ] {
        let mut data = original.clone();
        data[range.clone()].fill(0);
        if name != "proof_zero" {
            data[range.start] = 1;
        }
        let address = initialized(&mut svm, &payer, &data);
        let error = step(&mut svm, &payer, &payer, address).unwrap_err();
        assert!(error.contains("Custom(6002)"), "{error}");
        assert_eq!(cursor(&svm, address), (0, 0, 0, 0));
        println!("{}", json!({"refused_operand_boundary":name,"error":error}));
    }
    let mut composite = original.clone();
    for hint in 0..=u16::MAX {
        composite[1160..1162].copy_from_slice(&hint.to_le_bytes());
        let ell = candidate(&composite);
        if num_bigint::BigUint::from_bytes_le(&ell) % num_bigint::BigUint::from(3u8)
            == num_bigint::BigUint::from(0u8)
        {
            composite[1024..1056].copy_from_slice(&ell);
            break;
        }
    }
    let address = initialized(&mut svm, &payer, &composite);
    step(&mut svm, &payer, &payer, address).unwrap();
    assert_eq!(cursor(&svm, address).0, 1);
    let error = step(&mut svm, &payer, &payer, address).unwrap_err();
    assert!(error.contains("Custom(6003)"), "{error}");
    println!("{}", json!({"refused_composite_prime":error}));
    // An incorrect pi leaves the true computed candidate and all64 primality
    // rounds valid, and reaches the actual RSA equation refusal at the end.
    let mut bad = original.clone();
    bad[768] = bad[768].wrapping_add(1);
    let address = initialized(&mut svm, &payer, &bad);
    let mut failed = false;
    for _ in 0..110 {
        match step(&mut svm, &payer, &payer, address) {
            Ok(()) => assert_eq!(cursor(&svm, address).3, 0),
            Err(error) => {
                assert!(error.contains("Custom(6004)"), "{error}");
                assert_eq!(cursor(&svm, address), (3, 64, 248, 0));
                println!("{}", json!({"refused_equation_after64_rounds":error}));
                failed = true;
                break;
            }
        }
    }
    assert!(failed);
}

#[test]
fn independent_progress_and_same_state_serialization_are_explicit() {
    let mut svm = engine();
    let a = Keypair::new();
    let b = Keypair::new();
    let relayer = Keypair::new();
    for who in [&a, &b, &relayer] {
        svm.airdrop(&who.pubkey(), 10_000_000_000).unwrap();
    }
    let left = initialized(&mut svm, &a, &fixture());
    let right = initialized(&mut svm, &b, &fixture());
    assert_ne!(left, right);
    // Distinct authority+fee payer: disjoint writable verification and fee accounts.
    // Read-only program/sysvar accounts do not create a write conflict.
    step(&mut svm, &a, &a, left).unwrap();
    step(&mut svm, &b, &b, right).unwrap();
    assert_eq!(cursor(&svm, left), cursor(&svm, right));
    // Shared fee payer: verification states remain distinct, but relayer is a
    // shared writable account. This demonstrates a lock dependency, not TPS.
    step(&mut svm, &relayer, &a, left).unwrap();
    step(&mut svm, &relayer, &b, right).unwrap();
    assert_eq!(cursor(&svm, left), (1, 3, 0, 0));
    assert_eq!(cursor(&svm, right), (1, 3, 0, 0));
    // Same verification state, separate fee payers: the state is the shared
    // write dependency; each accepted instruction advances the persisted cursor.
    step(&mut svm, &b, &a, left).unwrap();
    assert_eq!(cursor(&svm, left), (1, 6, 0, 0));
    step(&mut svm, &a, &a, left).unwrap();
    assert_eq!(cursor(&svm, left), (1, 9, 0, 0));
    assert_eq!(cursor(&svm, right), (1, 3, 0, 0));
    let before = svm.get_account(&left).unwrap();
    let upload = Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::WriteVerification { chunk: vec![1] }.data(),
        solana::accounts::WriteVerification {
            authority: a.pubkey(),
            verification: left,
        }
        .to_account_metas(None),
    );
    let error = refused_instruction(&mut svm, &a, upload);
    assert!(error.contains("Custom(6001)"), "{error}");
    assert_eq!(before.data, svm.get_account(&left).unwrap().data);
    let unauthorized = Instruction::new_with_bytes(
        solana::id(),
        &solana::instruction::VerifySoftwareChunk {}.data(),
        solana::accounts::WriteVerification {
            authority: b.pubkey(),
            verification: left,
        }
        .to_account_metas(None),
    );
    let error = refused_instruction(&mut svm, &b, unauthorized);
    assert_eq!(before.data, svm.get_account(&left).unwrap().data);
    println!("{}", json!({"unauthorized_progress_refused":error}));
    for _ in 0..110 {
        if cursor(&svm, left).3 == 1 {
            break;
        }
        step(&mut svm, &a, &a, left).unwrap();
    }
    assert_eq!(cursor(&svm, left), (4, 64, 0, 1));
    let before = svm.get_account(&left).unwrap();
    let error = step(&mut svm, &a, &a, left).unwrap_err();
    assert!(error.contains("Custom(6001)"));
    assert_eq!(before.data, svm.get_account(&left).unwrap().data);
    println!(
        "{}",
        json!({"duplicate_completion_refused":error,"right_unmodified_cursor":cursor(&svm,right),
        "concurrency_limit":"sequential real SVM interleaving and writable conflict sets; no network scheduler/TPS claim"})
    );
}

#[test]
fn software_multiply_refuses_even_and_zero_modulus_without_panicking() {
    let mut svm = engine();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();
    for name in ["even", "zero"] {
        let mut data = fixture();
        if name == "even" {
            data[0] &= !1;
        } else {
            data[..256].fill(0);
        }
        let verification = initialized(&mut svm, &payer, &data);
        let before = svm.get_account(&verification).unwrap();
        let instruction = Instruction::new_with_bytes(
            solana::id(),
            &solana::instruction::SoftwareMultiply { repetitions: 1 }.data(),
            solana::accounts::WriteVerification {
                authority: payer.pubkey(),
                verification,
            }
            .to_account_metas(None),
        );
        let error = refused_instruction(&mut svm, &payer, instruction);
        assert!(error.contains("Custom(6002)"), "{name}: {error}");
        assert_eq!(before.data, svm.get_account(&verification).unwrap().data);
        println!(
            "{}",
            json!({"diagnostic_invalid_modulus":name,"error":error})
        );
    }
}
