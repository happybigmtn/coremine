//! An in-place upgrade of the verifier must neither misread nor strand proofs
//! left by the earlier phase numbers (PROOF_POWER 3, BASE_POWER 4, CHECK 5,
//! VERIFIED 6). Verified proofs stay admissible; the retired in-flight phases
//! cannot advance and can be closed for their rent.
mod common;
use common::*;

const INVALID_OPERAND: u32 = 6002;

fn set_phase(svm: &mut LiteSVM, address: Address, phase: u64) {
    let mut account = svm.get_account(&address).unwrap();
    let mut state: solana::NativeVerification = *bytemuck::from_bytes(&account.data[8..]);
    state.core.phase = phase;
    account.data[8..].copy_from_slice(bytemuck::bytes_of(&state));
    svm.set_account(address, account).unwrap();
}

fn refuses_any(svm: &mut LiteSVM, payer: &Keypair, instruction: Instruction) {
    svm.expire_blockhash();
    let tx = transaction(svm, payer, None, instruction);
    assert!(svm.send_transaction(tx).is_err());
}

#[test]
fn retired_phases_cannot_advance_and_close_for_their_rent_while_verified_proofs_still_admit() {
    let mut mine = Mine::currency_founded_by(
        Keypair::new_from_array([150; 32]),
        [140; 32],
        anchor_spl::token::Token::id(),
        |parameters| {
            parameters.epoch_budget = 5;
            parameters.era_length = 2;
        },
    );
    let (currency, epoch) = (mine.currency, mine.seeded_epoch());
    let recipient = mine.payer.pubkey();
    let (p, committed) = mine.committed_proof(epoch, recipient);
    mine.open_proof_window(epoch);
    mine.upload(epoch, &p);
    // Three steps in (binding and two primality steps): in flight.
    for sequence in 0..3 {
        send(&mut mine.svm, &mine.payer, None, advance(currency, epoch, &p, sequence));
    }
    for retired in [3u64, 4, 5] {
        let mut svm = mine.svm.clone();
        set_phase(&mut svm, p.address, retired);
        let sequence = state::<solana::NativeVerification>(&svm, p.address).sequence;
        refuses(&mut svm, &mine.payer, advance(currency, epoch, &p, sequence), INVALID_OPERAND);
        // Admission needs a verified proof, which this is not.
        refuses_any(&mut svm, &mine.payer, admit(&mine.payer, currency, epoch, &p, committed));
        // The original payer closes it and takes the rent back.
        let before = svm.get_balance(&mine.payer.pubkey()).unwrap();
        send(
            &mut svm,
            &mine.payer,
            None,
            ix(
                solana::instruction::CloseNativeProof {},
                solana::accounts::CloseNativeProofAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    verification: p.address,
                    refund: mine.payer.pubkey(),
                },
            ),
        );
        assert!(svm.get_account(&p.address).is_none());
        assert!(svm.get_balance(&mine.payer.pubkey()).unwrap() > before);
    }
    // Phase 6 with `verified == 1` is exactly what the earlier verifier left
    // behind for a finished proof; the new code admits it.
    let mut sequence = 3;
    while state::<solana::NativeVerification>(&mine.svm, p.address).core.verified == 0 {
        send(&mut mine.svm, &mine.payer, None, advance(currency, epoch, &p, sequence));
        sequence += 1;
    }
    let verified: solana::NativeVerification = mine.state(p.address);
    assert_eq!((verified.core.phase, verified.core.verified), (6, 1));
    send(
        &mut mine.svm,
        &mine.payer,
        None,
        admit(&mine.payer, currency, epoch, &p, committed),
    );
    assert_eq!(mine.state::<solana::NativeClaim>(claim_address(epoch, recipient)).recipient, recipient);
}
