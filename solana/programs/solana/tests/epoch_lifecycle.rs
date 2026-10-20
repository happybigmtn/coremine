//! The epoch lifecycle through the program interface: an epoch account closed
//! by a third party before its miner resumes.
mod common;
use common::*;
use solana::lifecycle::epoch_closed;

/// The Mine-owned NativeEpoch at `address`, if any: what the closed-epoch
/// predicate reads. A lamport-only System account at the address is not one.
fn mine_epoch(svm: &LiteSVM, address: Address) -> Option<solana::NativeEpoch> {
    let account = svm.get_account(&address)?;
    (account.owner == solana::id()
        && account.data.starts_with(solana::NativeEpoch::DISCRIMINATOR))
    .then(|| bytemuck::pod_read_unaligned(&account.data[8..]))
}

fn balance(svm: &LiteSVM, address: &Address) -> u64 {
    svm.get_account(address).map(|account| account.lamports).unwrap_or(0)
}

#[test]
fn an_epoch_closed_by_a_third_party_before_resume_stays_closed_and_its_journey_still_retires() {
    let token = anchor_spl::token::Token::id();
    let mut mine = Mine::currency([140; 32], token, |_| {});
    let currency = mine.currency;
    let first = mine.seeded_epoch();
    let recipient = mine.payer.pubkey();
    let (proof, claim) = mine.admitted_claim(first, recipient);
    let commitment = Address::find_program_address(
        &[b"native-commit", first.as_ref(), &proof.commitment],
        &solana::id(),
    )
    .0;
    mine.close_proof_window(first);
    send(
        &mut mine.svm,
        &mine.payer,
        None,
        collect_for_token(&mine.payer, currency, first, mine.mint, recipient, token),
    );
    // The miner stops here, still holding its proof, commitment and claim rent.
    let stranger = Keypair::new();
    mine.svm.airdrop(&stranger.pubkey(), 1_000_000_000).unwrap();
    let close = ix(
        solana::instruction::CloseNativeEpoch {},
        solana::accounts::CloseNativeEpochAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            currency,
            epoch: first,
            refund: mine.payer.pubkey(),
        },
    );
    // While it is the last seeded epoch, nobody can close it. (The collection's
    // own advance prefix already started the next epoch, still unseeded.)
    let config: solana::NativeCurrency = mine.state(currency);
    assert_eq!(config.last_seeded_epoch, 1);
    assert!(config.latest_epoch > 1);
    refuses(&mut mine.svm, &stranger, close.clone(), 6012);
    let config: solana::NativeCurrency = mine.state(currency);
    assert!(!epoch_closed(config.latest_epoch, 1, mine_epoch(&mine.svm, first).as_ref()));

    // Once the next epoch is seeded, closing is permissionless: a third party
    // pays the fee and the rent returns to the epoch's original payer only.
    let second = mine.seeded_epoch();
    let rent = balance(&mine.svm, &first);
    let payer_before = balance(&mine.svm, &mine.payer.pubkey());
    let stranger_before = balance(&mine.svm, &stranger.pubkey());
    send(&mut mine.svm, &stranger, None, close.clone());
    assert!(mine.svm.get_account(&first).is_none());
    assert_eq!(balance(&mine.svm, &mine.payer.pubkey()), payer_before + rent);
    assert!(balance(&mine.svm, &stranger.pubkey()) < stranger_before);

    // The closed-epoch predicate: created (number <= latest) and gone.
    let config: solana::NativeCurrency = mine.state(currency);
    // Earlier prefixes started later epochs on their own (an unseeded one is
    // void); every epoch after the first is still open.
    assert!(config.latest_epoch >= 2 && config.last_seeded_epoch >= 2);
    assert!(mine_epoch(&mine.svm, second).is_some());
    assert!(epoch_closed(config.latest_epoch, 1, mine_epoch(&mine.svm, first).as_ref()));
    for number in 2..=config.latest_epoch {
        let open = mine_epoch(&mine.svm, epoch_address(currency, number));
        assert!(open.is_some() && !epoch_closed(config.latest_epoch, number, open.as_ref()));
    }
    assert!(!epoch_closed(config.latest_epoch, config.latest_epoch + 1, None));
    // Lamports sent to the empty address leave it closed: the account is
    // System-owned, with no NativeEpoch.
    mine.svm.airdrop(&first, 1_000_000).unwrap();
    assert!(mine.svm.get_account(&first).is_some());
    assert!(epoch_closed(config.latest_epoch, 1, mine_epoch(&mine.svm, first).as_ref()));

    // Nothing reopens it: it cannot be started again, a new commitment cannot
    // target it, and it cannot be closed twice.
    let config: solana::NativeCurrency = mine.state(currency);
    let latest = epoch_address(currency, config.latest_epoch);
    let refusal = |mine: &mut Mine, call: Instruction| {
        mine.svm.expire_blockhash();
        let failure = mine
            .svm
            .send_transaction(transaction(&mine.svm, &stranger, None, call))
            .unwrap_err();
        format!("{:?}", failure.err)
    };
    let restart = ix(
        solana::instruction::StartEpoch { number: 1 },
        solana::accounts::StartEpochAccountConstraints {
            payer: stranger.pubkey(),
            currency,
            epoch: first,
            previous_epoch: Some(latest),
            last_seeded_epoch: Some(latest),
            slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
            system_program: System::id(),
        },
    );
    let restarted = refusal(&mut mine, restart);
    let value = [77; 32];
    let late = ix(
        solana::instruction::RecordCommitment { value },
        solana::accounts::RecordCommitmentAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            payer: stranger.pubkey(),
            currency,
            epoch: first,
            commitment: Address::find_program_address(
                &[b"native-commit", first.as_ref(), &value],
                &solana::id(),
            )
            .0,
            system_program: System::id(),
        },
    );
    let committed = refusal(&mut mine, late);
    let reclosed = refusal(&mut mine, close);
    println!(
        "{}",
        json!({"closed_epoch_refusals":{"restart":restarted,"commitment":committed,"close":reclosed}})
    );
    // start_epoch accepts only latest_epoch + 1 (WrongDomain); the others find
    // no NativeEpoch data in the lamport-only account.
    assert_eq!(restarted, "InstructionError(1, Custom(6007))");
    assert_eq!(committed, "InstructionError(2, AccountDataTooSmall)");
    assert_eq!(reclosed, "InstructionError(2, AccountDataTooSmall)");
    assert!(mine_epoch(&mine.svm, first).is_none());

    // The resumed journey still retires every account it holds without the
    // epoch account, each refunding its original payer.
    for (address, call) in [
        (
            claim,
            ix(
                solana::instruction::CloseNativeClaim {},
                solana::accounts::CloseNativeClaimAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    claim,
                    refund: mine.payer.pubkey(),
                },
            ),
        ),
        (
            commitment,
            ix(
                solana::instruction::CloseNativeCommitment {},
                solana::accounts::CloseNativeCommitmentAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    commitment,
                    refund: mine.payer.pubkey(),
                },
            ),
        ),
        (
            proof.address,
            ix(
                solana::instruction::CloseNativeProof {},
                solana::accounts::CloseNativeProofAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    verification: proof.address,
                    refund: mine.payer.pubkey(),
                },
            ),
        ),
    ] {
        let rent = balance(&mine.svm, &address);
        assert!(rent > 0);
        let before = balance(&mine.svm, &mine.payer.pubkey());
        let fee_payer = Keypair::new();
        mine.svm.airdrop(&fee_payer.pubkey(), 1_000_000_000).unwrap();
        // The proof's refund slot is its signer; the others accept any fee payer.
        let signer = if address == proof.address { None } else { Some(&fee_payer) };
        match signer {
            Some(fee_payer) => {
                send(&mut mine.svm, fee_payer, None, call);
                assert_eq!(balance(&mine.svm, &mine.payer.pubkey()), before + rent);
            }
            None => {
                let fee = 5_000;
                send(&mut mine.svm, &mine.payer, None, call);
                assert_eq!(balance(&mine.svm, &mine.payer.pubkey()), before + rent - fee);
            }
        }
        assert!(mine.svm.get_account(&address).is_none());
    }
    let config: solana::NativeCurrency = mine.state(currency);
    println!(
        "{}",
        json!({"closed_epoch_resume":{"closed":1,"latest_epoch":config.latest_epoch,
            "epoch_rent_refunded":rent,"journey_accounts_retired":3}})
    );
}
