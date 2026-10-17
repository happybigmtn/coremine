// Reuse the actual handler-backed native fixture without synthetic Mine state.
include!("native_lifecycle.rs");

#[test]
fn native_root_missing_path_and_actual_signed_transport_baseline() {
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
    let mut params = parameters([105; 32]);
    params.earliest_start = 100;
    let currency = currency_address(&payer, &params);
    let mint = mint_address(currency, &params.genesis);
    send(&mut svm, &payer, None, create(&payer, &mint, params));
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let value = [21; 32];
    let root =
        Address::find_program_address(&[b"native-root", epoch.as_ref(), &value], &solana::id()).0;
    let mut call = ix(
        solana::instruction::RecordCommitment { value },
        solana::accounts::RecordCommitmentAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            commitment: root,
            system_program: System::id(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    );
    call.data[..8].copy_from_slice(
        &anchor_lang::solana_program::hash::hash(b"global:record_native_root").to_bytes()[..8],
    );
    let prefix = advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch));
    let tx = pda_tip_transaction(&svm, &payer, vec![prefix, call]);
    let result = svm.send_transaction(tx);
    println!(
        "{}",
        json!({"root_missing_handler":{"error":result.as_ref().err().map(|r|format!("{:?}",r.err)),"root_exists":svm.get_account(&root).is_some(),"count":state::<solana::NativeEpoch>(&svm,epoch).count}})
    );
    // Actual signed candidate one-shot payload (not a generated/accepted ABI):
    // existing paid admission wire + u64position +Vec<[u8;32]> depth24.
    let addresses: Vec<_> = (1..=11).map(|n| Address::new_from_array([n; 32])).collect();
    let mut accounts = vec![anchor_lang::solana_program::instruction::AccountMeta::new(
        payer.pubkey(),
        true,
    )];
    accounts.extend(
        addresses.iter().map(|a| {
            anchor_lang::solana_program::instruction::AccountMeta::new_readonly(*a, false)
        }),
    );
    let mut data = solana::instruction::AdmitNativeTip {
        tip: 2,
        payee: Some(Address::new_from_array([44; 32])),
    }
    .data();
    data.extend(0u64.to_le_bytes());
    data.extend(24u32.to_le_bytes());
    data.extend([7; 32].repeat(24));
    let candidate = Instruction::new_with_bytes(solana::id(), &data, accounts);
    let packet = pda_tip_transaction(&svm, &payer, vec![candidate]);
    println!(
        "{}",
        json!({"proposed_depth24_one_shot":{"instruction_bytes":data.len(),"signed_packet_bytes":wincode::serialize(&packet).unwrap().len(),"wire_limit":1232,"program_execution_claim":false}})
    );
    assert!(
        svm.get_account(&root).is_some(),
        "native root-recording handler is missing"
    );
}

fn native_root_address(epoch: Address, value: &[u8; 32]) -> Address {
    Address::find_program_address(&[b"native-root", epoch.as_ref(), value], &solana::id()).0
}
fn root_record(
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    value: [u8; 32],
    leaves: Option<Vec<[u8; 32]>>,
) -> Instruction {
    let accounts = solana::accounts::RecordNativeRootAccountConstraints {
        payer: payer.pubkey(),
        currency,
        epoch,
        root: native_root_address(epoch, &value),
        system_program: System::id(),
        instructions: solana_sdk_ids::sysvar::instructions::id(),
    };
    match leaves {
        Some(commitments) => ix(
            solana::instruction::RecordNativeLeaves { value, commitments },
            accounts,
        ),
        None => ix(solana::instruction::RecordNativeRoot { value }, accounts),
    }
}
fn root_send(
    svm: &mut LiteSVM,
    payer: &Keypair,
    currency: Address,
    call: Instruction,
) -> anchor_v2_testing::litesvm::types::TransactionMetadata {
    svm.expire_blockhash();
    let c: solana::NativeCurrency = state(svm, currency);
    let prefix = advance_epoch_instruction(
        payer,
        currency,
        (c.latest_epoch > 0).then(|| epoch_address(currency, c.latest_epoch)),
        c.latest_epoch + 1,
        (c.last_seeded_epoch > 0).then(|| epoch_address(currency, c.last_seeded_epoch)),
    );
    let stage = if call
        .data
        .starts_with(solana::instruction::RecordNativeLeaves::DISCRIMINATOR)
    {
        "record_native_leaves"
    } else if call
        .data
        .starts_with(solana::instruction::RecordNativeRoot::DISCRIMINATOR)
    {
        "record_native_root"
    } else if call
        .data
        .starts_with(solana::instruction::BeginNativeRootPath::DISCRIMINATOR)
    {
        "begin_native_root_path"
    } else if call
        .data
        .starts_with(solana::instruction::WriteNativeRootPath::DISCRIMINATOR)
    {
        "write_native_root_path"
    } else {
        "admit_native_root"
    };
    let leaf_count = (stage == "record_native_leaves")
        .then(|| u32::from_le_bytes(call.data[40..44].try_into().unwrap()));
    let tx = pda_tip_transaction(svm, payer, vec![prefix, call]);
    let bytes = wincode::serialize(&tx).unwrap().len();
    let writes: Vec<_> = tx
        .message
        .static_account_keys()
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            **a != payer.pubkey()
                && tx.message.is_maybe_writable_with_reserved_addresses(
                    *i,
                    None::<&std::collections::HashSet<_>>,
                )
        })
        .map(|(_, a)| (*a, svm.get_account(a).map(|s| s.lamports).unwrap_or(0)))
        .collect();
    let before = payer_balance(svm, payer);
    let result = svm.send_transaction(tx).unwrap();
    let rent_delta: i128 = writes
        .iter()
        .map(|(a, b)| svm.get_account(a).map(|s| s.lamports).unwrap_or(0) as i128 - *b as i128)
        .sum();
    assert_eq!(
        before as i128 - payer_balance(svm, payer) as i128,
        result.fee as i128 + rent_delta
    );
    println!(
        "{}",
        json!({"root_transaction":{"stage":stage,"leaf_count":leaf_count,"rent_delta":rent_delta,"packet_bytes":bytes,"CU":result.compute_units_consumed,"fee":result.fee,"payer_before":before,"payer_after":payer_balance(svm,payer)}})
    );
    result
}
fn payer_balance(svm: &LiteSVM, payer: &Keypair) -> u64 {
    svm.get_balance(&payer.pubkey()).unwrap()
}
fn root_path_address(proof: Address, payer: Address, binding: &[u8; 32]) -> Address {
    Address::find_program_address(
        &[
            solana::ROOT_PATH_SEED,
            proof.as_ref(),
            payer.as_ref(),
            binding,
        ],
        &solana::id(),
    )
    .0
}
#[test]
fn native_root_records_and_real_full_proofs_preserve_ordered_membership_and_paid_authority() {
    use solana::instructions::roots::{
        commitment_root_from_path, published_commitment_root, root_path_binding,
    };
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        for mode in 0..6 {
            let mut svm = LiteSVM::new().with_precompiles();
            let payer = Keypair::new();
            let other = Keypair::new();
            svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
            svm.airdrop(&other.pubkey(), 1_000_000).unwrap();
            let controller = Address::new_from_array([37; 32]);
            let recipient = if mode == 3 || mode == 4 {
                Address::find_program_address(&[b"tip-recipient"], &controller).0
            } else if mode == 2 || mode == 0 || mode == 5 {
                other.pubkey()
            } else {
                payer.pubkey()
            };
            if svm.get_account(&recipient).is_none() {
                svm.airdrop(&recipient, 1_000_000).unwrap();
            }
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
            let mut parameters = parameters([106 + mode; 32]);
            parameters.epoch_budget = 5;
            parameters.era_length = 2;
            parameters.earliest_start = 100;
            let currency = currency_address(&payer, &parameters);
            let mint = mint_address(currency, &parameters.genesis);
            send(
                &mut svm,
                &payer,
                None,
                create_for_token(&payer, &mint, parameters, token),
            );
            let epoch = start(&mut svm, &payer, currency, 1, None, None);
            seed(&mut svm, &payer, currency, epoch);
            let mut p = proof(&svm, &payer, currency, epoch, recipient);
            let tip = if mode == 0 || mode == 5 { 0 } else { 2 };
            let payee = if mode == 1 {
                Some(System::id())
            } else if mode == 4 {
                Some(other.pubkey())
            } else {
                None
            };
            if tip > 0 {
                p.commitment = tip_commitment_for_test(&svm, currency, epoch, &p, tip, payee);
            }
            let (position, path) = if mode == 0 {
                let left = solana::instructions::roots::commitment_leaf(&p.commitment);
                let other = solana::instructions::roots::commitment_leaf(&[9; 32]);
                (
                    2,
                    vec![
                        [0; 32],
                        solana_keccak_hasher::hashv(&[&[1], &left, &other]).to_bytes(),
                    ],
                )
            } else if mode == 5 {
                (0, vec![])
            } else {
                ((1 << 23) + 5, vec![[14; 32]; 24])
            };
            let root_value = commitment_root_from_path(&p.commitment, position, &path).unwrap();
            let root = native_root_address(epoch, &root_value);
            // Same bytes under kind0 cannot satisfy kind1 or suppress its digest.
            send(
                &mut svm,
                &payer,
                None,
                ix(
                    solana::instruction::RecordCommitment { value: root_value },
                    solana::accounts::RecordCommitmentAccountConstraints {
                        payer: payer.pubkey(),
                        currency,
                        epoch,
                        commitment: Address::find_program_address(
                            &[b"native-commit", epoch.as_ref(), &root_value],
                            &solana::id(),
                        )
                        .0,
                        system_program: System::id(),
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                ),
            );
            assert!(svm.get_account(&root).is_none());
            let digest = state::<solana::NativeEpoch>(&svm, epoch).digest;
            root_send(
                &mut svm,
                &payer,
                currency,
                root_record(&payer, currency, epoch, root_value, None),
            );
            assert_eq!(
                state::<solana::NativeEpoch>(&svm, epoch).digest,
                solana_keccak_hasher::hashv(&[&digest, &[1], &root_value]).to_bytes()
            );
            let recorded = state::<solana::NativeEpoch>(&svm, epoch).digest;
            root_send(
                &mut svm,
                &payer,
                currency,
                root_record(&payer, currency, epoch, root_value, None),
            );
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).digest, recorded);
            let leaves = vec![p.commitment, [9; 32], p.commitment];
            let published = published_commitment_root(&leaves).unwrap();
            // Independent literal tags/order/padding expectation: no root helper.
            let c_leaf = solana_keccak_hasher::hashv(&[&[0], &p.commitment]).to_bytes();
            let nine_leaf = solana_keccak_hasher::hashv(&[&[0], &[9; 32]]).to_bytes();
            let left = solana_keccak_hasher::hashv(&[&[1], &c_leaf, &nine_leaf]).to_bytes();
            let right = solana_keccak_hasher::hashv(&[&[1], &c_leaf, &[0; 32]]).to_bytes();
            let expected_padded = solana_keccak_hasher::hashv(&[&[1], &left, &right]).to_bytes();
            assert_eq!(published, expected_padded);
            if mode == 0 {
                assert_eq!(published, root_value);
            }
            for _ in 0..2 {
                let result = root_send(
                    &mut svm,
                    &payer,
                    currency,
                    root_record(&payer, currency, epoch, published, Some(leaves.clone())),
                );
                let discriminator = solana::NativeLeavesRecorded::DISCRIMINATOR;
                let events: Vec<_> = result
                    .logs
                    .iter()
                    .filter_map(|l| l.strip_prefix("Program data: "))
                    .filter_map(|v| {
                        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, v).ok()
                    })
                    .collect();
                let expected = anchor_lang::Event::data(&solana::NativeLeavesRecorded {
                    currency,
                    epoch,
                    root: expected_padded,
                    commitments: leaves.clone(),
                });
                assert!(events.iter().any(|v|v.starts_with(discriminator) && *v==expected),"complete published payload must retain epoch/root/order/duplicates on every call");
                println!(
                    "{}",
                    json!({"root_leaf_event":{"epoch":epoch.to_string(),"root":hex::encode(expected_padded),"ordered_commitments":leaves.iter().map(hex::encode).collect::<Vec<_>>(),"full_payload_bytes":expected.len(),"matched_actual_log":true}})
                );
            }
            let max_leaves = vec![[19; 32]; 16];
            let max_root = published_commitment_root(&max_leaves).unwrap();
            root_send(
                &mut svm,
                &payer,
                currency,
                root_record(&payer, currency, epoch, max_root, Some(max_leaves)),
            );
            let direct = if mode == 0 {
                Some(commitment(&mut svm, &payer, currency, epoch, &p))
            } else {
                None
            };
            if mode == 0 {
                root_refused(
                    &svm,
                    &payer,
                    currency,
                    root_record(&payer, currency, epoch, [31; 32], Some(vec![])),
                    "empty published list",
                    Some(6000),
                );
                root_refused(
                    &svm,
                    &payer,
                    currency,
                    root_record(&payer, currency, epoch, [31; 32], Some(vec![[19; 32]; 17])),
                    "published17 beyond compiled cap",
                    Some(6000),
                );
                root_refused(
                    &svm,
                    &payer,
                    currency,
                    root_record(&payer, currency, epoch, [31; 32], Some(vec![[19; 32]; 3])),
                    "published root mismatch",
                    Some(6004),
                );
            }
            let e: solana::NativeEpoch = state(&svm, epoch);
            time(&mut svm, e.commit_deadline as i64, 20);
            upload(&mut svm, &payer, currency, epoch, &p);
            let mut steps = 0;
            while state::<solana::NativeVerification>(&svm, p.address)
                .core
                .verified
                == 0
            {
                send(&mut svm, &payer, None, advance(currency, epoch, &p, steps));
                steps += 1;
            }
            assert_eq!(steps, 89);
            let config: solana::NativeCurrency = state(&svm, currency);
            let verification: solana::NativeVerification = state(&svm, p.address);
            let path_hash = solana_keccak_hasher::hash(
                &path
                    .iter()
                    .flat_map(|x| x.iter().copied())
                    .collect::<Vec<u8>>(),
            )
            .to_bytes();
            let binding = root_path_binding(
                &config,
                &currency,
                &epoch,
                &p.address,
                &verification,
                &root,
                &root_value,
                &payer.pubkey(),
                position,
                path.len() as u64,
                &path_hash,
                tip,
                payee,
            );
            let membership = root_path_address(p.address, payer.pubkey(), &binding);
            root_send(
                &mut svm,
                &payer,
                currency,
                ix(
                    solana::instruction::BeginNativeRootPath {
                        binding,
                        position,
                        length: path.len() as u64,
                        path_hash,
                        tip,
                        payee,
                    },
                    solana::accounts::BeginNativeRootPathAccountConstraints {
                        payer: payer.pubkey(),
                        currency,
                        epoch,
                        root,
                        verification: p.address,
                        membership,
                        system_program: System::id(),
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                ),
            );
            if mode == 0 {
                native_root_staged_controls(
                    &svm, &payer, currency, epoch, &p, root, membership, binding, position, &path,
                    path_hash,
                );
            }
            for (chunk_index, chunk) in path.chunks(8).enumerate() {
                root_send(
                    &mut svm,
                    &payer,
                    currency,
                    ix(
                        solana::instruction::WriteNativeRootPath {
                            expected_cursor: (chunk_index * 8) as u64,
                            siblings: chunk.to_vec(),
                        },
                        solana::accounts::WriteNativeRootPathAccountConstraints {
                            authority: payer.pubkey(),
                            currency,
                            membership,
                            instructions: solana_sdk_ids::sysvar::instructions::id(),
                        },
                    ),
                );
            }
            assert_eq!(state::<solana::NativeRootPath>(&svm, membership).ready, 1);
            let claim = claim_address(epoch, recipient);
            let terms = tip_terms_address(claim);
            let root_admission = if mode == 0 || mode == 5 {
                ix(
                    solana::instruction::AdmitNativeRootProof {},
                    solana::accounts::AdmitNativeRootProofAccountConstraints {
                        payer: payer.pubkey(),
                        currency,
                        epoch,
                        verification: p.address,
                        membership,
                        claim,
                        system_program: System::id(),
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                )
            } else if mode < 3 {
                ix(
                    solana::instruction::AdmitNativeRootTip { tip, payee },
                    solana::accounts::AdmitNativeRootTipAccountConstraints {
                        payer: payer.pubkey(),
                        currency,
                        epoch,
                        verification: p.address,
                        membership,
                        claim,
                        tip_terms: terms,
                        recipient_authority: None,
                        system_program: System::id(),
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                )
            } else {
                ix(
                    solana::instruction::AdmitNativePdaRootTip { tip, payee },
                    solana::accounts::AdmitNativePdaRootTipAccountConstraints {
                        payer: payer.pubkey(),
                        currency,
                        epoch,
                        verification: p.address,
                        membership,
                        claim,
                        tip_terms: terms,
                        consent: pda_tip_consent_address(claim),
                        system_program: System::id(),
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                )
            };
            if mode == 2 {
                let digest = solana::instructions::tip::tip_authorization_hash(
                    &config, &currency, &epoch, e.number, &recipient, tip, payee,
                );
                let consent = consent_instruction(&other, &digest);
                let prefix = advance_epoch_instruction(
                    &payer,
                    currency,
                    Some(epoch_address(currency, 2)),
                    3,
                    Some(epoch),
                );
                svm.send_transaction(pda_tip_transaction(
                    &svm,
                    &payer,
                    vec![consent, prefix, root_admission.clone()],
                ))
                .unwrap();
            } else if mode == 3 || mode == 4 {
                let mut controller_call = ix(
                    solana::instruction::AuthorizeNativePdaRootTip { tip, payee },
                    solana::accounts::AuthorizeNativePdaRootTipAccountConstraints {
                        payer: payer.pubkey(),
                        currency,
                        epoch,
                        verification: p.address,
                        membership,
                        claim,
                        tip_terms: terms,
                        consent: pda_tip_consent_address(claim),
                        recipient,
                        system_program: System::id(),
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                );
                controller_call.program_id = controller;
                controller_call.data.extend([1, 0]);
                for a in &mut controller_call.accounts {
                    if a.pubkey == recipient {
                        a.is_signer = false;
                    }
                }
                controller_call.accounts.push(
                    anchor_lang::solana_program::instruction::AccountMeta::new_readonly(
                        solana::id(),
                        false,
                    ),
                );
                let prefix = advance_epoch_instruction(
                    &payer,
                    currency,
                    Some(epoch_address(currency, 2)),
                    3,
                    Some(epoch),
                );
                let check = ix(
                    solana::instruction::CheckEpochAdvance {},
                    solana::accounts::CheckEpochAdvanceAccountConstraints {
                        currency,
                        latest_epoch: Some(epoch_address(currency, 2)),
                        slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                    },
                );
                svm.send_transaction(pda_tip_transaction(
                    &svm,
                    &payer,
                    vec![prefix, controller_call, check, root_admission.clone()],
                ))
                .unwrap();
            } else {
                root_send(&mut svm, &payer, currency, root_admission.clone());
            }
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 1);
            if let Some(direct) = direct {
                root_refused(
                    &svm,
                    &payer,
                    currency,
                    admit(&payer, currency, epoch, &p, direct),
                    "direct/root shared recipient claim",
                    Some(6011),
                );
            }
            svm.expire_blockhash();
            let c: solana::NativeCurrency = state(&svm, currency);
            let prefix = advance_epoch_instruction(
                &payer,
                currency,
                Some(epoch_address(currency, c.latest_epoch)),
                c.latest_epoch + 1,
                Some(epoch),
            );
            assert!(svm
                .send_transaction(pda_tip_transaction(
                    &svm,
                    &payer,
                    vec![prefix, root_admission]
                ))
                .is_err());
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 1);
            time(&mut svm, e.proof_deadline as i64, 30);
            let paid_to = payee.unwrap_or(if mode == 3 || mode == 4 {
                recipient
            } else {
                payer.pubkey()
            });
            if tip == 0 {
                send(
                    &mut svm,
                    &payer,
                    None,
                    collect_for_token(&payer, currency, epoch, mint, recipient, token),
                );
            } else {
                for owner in [recipient, paid_to] {
                    send(&mut svm, &payer, None, tip_ata(&payer, owner, mint, token));
                }
                send(
                    &mut svm,
                    &payer,
                    None,
                    collect_tip(&payer, currency, epoch, mint, recipient, paid_to, token),
                );
            }
            assert_eq!(
                state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency))
                    .mined_total,
                5
            );
            assert_eq!(
                token_amount(&svm, destination_for_token(mint, recipient, token)),
                if tip == 0 || paid_to == recipient {
                    5
                } else {
                    3
                }
            );
            println!(
                "{}",
                json!({"native_root_claim":{"token":token.to_string(),"mode":mode,"depth":path.len(),"position":position,"full_steps":steps,"epoch_count":1,"reward":5}})
            );
        }
    }
}

fn root_refused(
    bank: &LiteSVM,
    payer: &Keypair,
    currency: Address,
    call: Instruction,
    label: &str,
    expected: Option<u32>,
) {
    let mut svm = bank.clone();
    svm.expire_blockhash();
    let c: solana::NativeCurrency = state(&svm, currency);
    let prefix = advance_epoch_instruction(
        payer,
        currency,
        (c.latest_epoch > 0).then(|| epoch_address(currency, c.latest_epoch)),
        c.latest_epoch + 1,
        (c.last_seeded_epoch > 0).then(|| epoch_address(currency, c.last_seeded_epoch)),
    );
    let tx = pda_tip_transaction(&svm, payer, vec![prefix, call]);
    let writes: Vec<_> = tx
        .message
        .static_account_keys()
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            **a != payer.pubkey()
                && tx.message.is_maybe_writable_with_reserved_addresses(
                    *i,
                    None::<&std::collections::HashSet<_>>,
                )
        })
        .map(|(_, a)| (*a, svm.get_account(a)))
        .collect();
    let before = payer_balance(&svm, payer);
    let failure = svm.send_transaction(tx).unwrap_err();
    if let Some(code) = expected {
        assert!(
            format!("{:?}", failure.err).contains(&format!("Custom({code})")),
            "{label}: {failure:?}"
        );
    }
    for (address, old) in writes {
        assert_eq!(
            svm.get_account(&address),
            old,
            "{label}: failed action/prefix must not persist state/rent"
        );
    }
    assert_eq!(before - payer_balance(&svm, payer), failure.meta.fee);
    println!(
        "{}",
        json!({"root_refused":{"case":label,"error":format!("{:?}",failure.err),"CU":failure.meta.compute_units_consumed,"fee":failure.meta.fee,"state_and_rent_rollback":true}})
    );
}
fn native_root_staged_controls(
    svm: &LiteSVM,
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    p: &Proof,
    root: Address,
    membership: Address,
    binding: [u8; 32],
    position: u64,
    path: &[[u8; 32]],
    path_hash: [u8; 32],
) {
    let begin = |binding, position, length| {
        ix(
            solana::instruction::BeginNativeRootPath {
                binding,
                position,
                length,
                path_hash,
                tip: 0,
                payee: None,
            },
            solana::accounts::BeginNativeRootPathAccountConstraints {
                payer: payer.pubkey(),
                currency,
                epoch,
                root,
                verification: p.address,
                membership: root_path_address(p.address, payer.pubkey(), &binding),
                system_program: System::id(),
                instructions: solana_sdk_ids::sysvar::instructions::id(),
            },
        )
    };
    let write = |expected_cursor, siblings| {
        ix(
            solana::instruction::WriteNativeRootPath {
                expected_cursor,
                siblings,
            },
            solana::accounts::WriteNativeRootPathAccountConstraints {
                authority: payer.pubkey(),
                currency,
                membership,
                instructions: solana_sdk_ids::sysvar::instructions::id(),
            },
        )
    };
    // Fresh alternate binding PDAs reach actual initializer checks, not cache hits.
    let mut changed = binding;
    changed[0] ^= 1;
    root_refused(
        svm,
        payer,
        currency,
        begin(changed, position, path.len() as u64),
        "changed binding",
        Some(6007),
    );
    root_refused(
        svm,
        payer,
        currency,
        begin(changed, 0, 25),
        "depth25",
        Some(6004),
    );
    root_refused(
        svm,
        payer,
        currency,
        begin(changed, 1 << path.len(), path.len() as u64),
        "position outside depth",
        Some(6004),
    );
    root_refused(
        svm,
        payer,
        currency,
        write(1, vec![path[0]]),
        "skipped cursor",
        Some(6000),
    );
    root_refused(
        svm,
        payer,
        currency,
        write(0, vec![]),
        "missing chunk",
        Some(6000),
    );
    let mut altered = path.to_vec();
    altered[0][0] ^= 1;
    root_refused(
        svm,
        payer,
        currency,
        write(0, altered),
        "altered full path",
        Some(6004),
    );
    let reversed = path.iter().rev().copied().collect();
    root_refused(
        svm,
        payer,
        currency,
        write(0, reversed),
        "reordered full path",
        Some(6004),
    );
    let claim = claim_address(epoch, p.recipient);
    let admission = ix(
        solana::instruction::AdmitNativeRootProof {},
        solana::accounts::AdmitNativeRootProofAccountConstraints {
            payer: payer.pubkey(),
            currency,
            epoch,
            verification: p.address,
            membership,
            claim,
            system_program: System::id(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    );
    root_refused(
        svm,
        payer,
        currency,
        admission.clone(),
        "incomplete membership",
        Some(6010),
    );
    let close = ix(
        solana::instruction::CloseNativeRootPath {},
        solana::accounts::CloseNativeRootPathAccountConstraints {
            currency,
            membership,
            refund: payer.pubkey(),
            instructions: solana_sdk_ids::sysvar::instructions::id(),
        },
    );
    root_refused(
        svm,
        payer,
        currency,
        close.clone(),
        "early membership close",
        Some(6012),
    );
    let mut expired = svm.clone();
    let e: solana::NativeEpoch = state(svm, epoch);
    time(&mut expired, e.proof_deadline as i64, 60);
    root_refused(
        &expired,
        payer,
        currency,
        write(0, path.to_vec()),
        "expired membership upload",
        Some(6008),
    );
    root_refused(
        &expired,
        payer,
        currency,
        begin(changed, position, path.len() as u64),
        "expired new buffer",
        Some(6008),
    );
    let mut redirected = close.clone();
    redirected.accounts[2].pubkey = p.recipient;
    root_refused(
        &expired,
        payer,
        currency,
        redirected,
        "redirected path refund",
        None,
    );
    root_send(&mut expired, payer, currency, close);
    assert!(expired.get_account(&membership).is_none());
    root_refused(
        &expired,
        payer,
        currency,
        begin(binding, position, path.len() as u64),
        "closed buffer cannot recreate late",
        Some(6008),
    );
}

#[test]
fn native_root_record_lifetime_refunds_original_payer_without_recreation() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut svm=LiteSVM::new();let payer=Keypair::new();let stranger=Keypair::new();
        svm.airdrop(&payer.pubkey(),5_000_000_000).unwrap();svm.airdrop(&stranger.pubkey(),1_000_000).unwrap();
        svm.add_program(coremine_token_gate::ID,include_bytes!("../../../target/deploy/coremine_token_gate.so")).unwrap();
        svm.add_program(solana::id(),include_bytes!("../../../target/deploy/solana.so")).unwrap();
        time(&mut svm,100,10);let mut params=parameters([112;32]);params.earliest_start=100;
        let currency=currency_address(&payer,&params);let mint=mint_address(currency,&params.genesis);
        send(&mut svm,&payer,None,create_for_token(&payer,&mint,params,token));
        let epoch=start(&mut svm,&payer,currency,1,None,None);seed(&mut svm,&payer,currency,epoch);
        let value=[51;32];let root=native_root_address(epoch,&value);
        root_send(&mut svm,&payer,currency,root_record(&payer,currency,epoch,value,None));
        let original=svm.get_account(&root).unwrap();let e:solana::NativeEpoch=state(&svm,epoch);
        let close=ix(solana::instruction::CloseNativeRoot{},solana::accounts::CloseNativeRootAccountConstraints {
            currency,root,refund:payer.pubkey(),instructions:solana_sdk_ids::sysvar::instructions::id(),
        });
        time(&mut svm,e.proof_deadline as i64-1,20);
        root_refused(&svm,&payer,currency,close.clone(),"root record early close",Some(6012));
        time(&mut svm,e.proof_deadline as i64,21);
        let mut redirected=close.clone();redirected.accounts[2].pubkey=stranger.pubkey();
        root_refused(&svm,&payer,currency,redirected,"root record redirected refund",None);
        root_send(&mut svm,&payer,currency,close);
        assert!(svm.get_account(&root).is_none());
        root_refused(&svm,&payer,currency,root_record(&payer,currency,epoch,value,None),"root record late recreation",Some(6008));
        println!("{}",json!({"root_record_lifetime":{"token":token.to_string(),"data_bytes":original.data.len(),"original_refunded_rent":original.lamports,"proof_deadline":e.proof_deadline,"refund_payer":payer.pubkey().to_string(),"late_recreation_refused":true}}));
    }
}
