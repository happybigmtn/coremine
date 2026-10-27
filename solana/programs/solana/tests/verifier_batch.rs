//! The combined verifier chain keeps its accumulator in Montgomery form
//! (crypto-bigint 0.7.5 `as_montgomery` / `from_montgomery`) between steps. The
//! chain must not depend on where the steps are cut: any batch size reaches the
//! same accumulator at the same bit and the same verdict.
mod common;
use common::*;

const COMBINED_POWER: u64 = 7;
const INVALID_PROOF: u32 = 6004;
/// Bits processed when the accumulators are compared; a multiple of every size.
const CHECKPOINT: u64 = 40;

fn uploaded(founder: u8) -> (Mine, Address, Proof) {
    let mut mine = Mine::currency_founded_by(
        Keypair::new_from_array([founder; 32]),
        [150; 32],
        anchor_spl::token::Token::id(),
        |parameters| {
            parameters.epoch_budget = 5;
            parameters.era_length = 2;
        },
    );
    let epoch = mine.seeded_epoch();
    let recipient = mine.payer.pubkey();
    let (p, _) = mine.committed_proof(epoch, recipient);
    mine.open_proof_window(epoch);
    mine.upload(epoch, &p);
    (mine, epoch, p)
}

/// Steps with the default size until the combined phase, then `work` bits each,
/// stopping after `stop_at` bits (or verified). Returns the next sequence.
fn run(mine: &mut Mine, epoch: Address, p: &Proof, work: u64, stop_at: u64) -> u64 {
    let mut sequence = state::<solana::NativeVerification>(&mine.svm, p.address).sequence;
    loop {
        let s: solana::NativeVerification = mine.state(p.address);
        if s.core.verified == 1 || (s.core.phase == COMBINED_POWER && s.core.processed_bits >= stop_at) {
            return sequence;
        }
        let step = if s.core.phase == COMBINED_POWER {
            advance_batch(mine.currency, epoch, p, sequence, work)
        } else {
            advance(mine.currency, epoch, p, sequence)
        };
        send(&mut mine.svm, &mine.payer, None, step);
        sequence += 1;
    }
}

#[test]
fn the_montgomery_accumulator_is_the_same_at_every_cut_of_the_chain() {
    let (base, epoch, p) = uploaded(160);
    let mut seen: Vec<([u8; 256], u64)> = Vec::new();
    for work in [1u64, 2, 5, 8] {
        let mut mine = clone_mine(&base);
        run(&mut mine, epoch, &p, work, CHECKPOINT);
        let s: solana::NativeVerification = mine.state(p.address);
        assert_eq!((s.core.phase, s.core.processed_bits), (COMBINED_POWER, CHECKPOINT));
        seen.push((s.core.accumulator, work));
        // And the rest of the chain, cut at this size, verifies.
        run(&mut mine, epoch, &p, work, u64::MAX);
        let done: solana::NativeVerification = mine.state(p.address);
        assert_eq!((done.core.verified, done.core.phase), (1, 6), "size {work}");
        assert_eq!(done.core.accumulator, [0; 256], "scratch is cleared");
    }
    assert!(seen.iter().all(|(a, _)| *a == seen[0].0), "cut points change the accumulator");
    assert!(seen[0].0.iter().any(|b| *b != 0));
}

#[test]
fn a_changed_proof_fails_at_the_last_bit_whatever_the_step_size() {
    for (founder, byte) in [(161u8, 768usize), (162, 800)] {
        let (mut mine, epoch, p) = uploaded_tampered(founder, byte);
        let sequence = run(&mut mine, epoch, &p, 8, 248);
        let s: solana::NativeVerification = mine.state(p.address);
        assert_eq!(s.core.verified, 0);
        // The last step is the check; everything before it was well formed.
        refuses(
            &mut mine.svm,
            &mine.payer,
            advance_batch(mine.currency, epoch, &p, sequence, 8),
            INVALID_PROOF,
        );
    }
}

/// The proof with one byte changed (π at 768..1024; a changed y or ℓ is refused earlier, at the prime), bound
/// afresh so the binding step accepts it and only the final comparison can fail.
fn uploaded_tampered(founder: u8, byte: usize) -> (Mine, Address, Proof) {
    let mut mine = Mine::currency_founded_by(
        Keypair::new_from_array([founder; 32]),
        [150; 32],
        anchor_spl::token::Token::id(),
        |parameters| {
            parameters.epoch_budget = 5;
            parameters.era_length = 2;
        },
    );
    let epoch = mine.seeded_epoch();
    let recipient = mine.payer.pubkey();
    let (good, _) = mine.committed_proof(epoch, recipient);
    let mut data = good.data.clone();
    data[byte] ^= 2;
    let transcript = solana::instructions::native::native_transcript(
        &mine.currency,
        &epoch,
        &recipient,
        good.hint,
        &data,
    );
    let address = Address::find_program_address(
        &[
            b"native-proof",
            mine.currency.as_ref(),
            epoch.as_ref(),
            mine.payer.pubkey().as_ref(),
            &transcript,
        ],
        &solana::id(),
    )
    .0;
    let p = Proof { data, transcript, address, ..good };
    mine.open_proof_window(epoch);
    mine.upload(epoch, &p);
    (mine, epoch, p)
}

fn clone_mine(mine: &Mine) -> Mine {
    Mine {
        svm: mine.svm.clone(),
        payer: Keypair::new_from_array(mine.payer.to_bytes()[..32].try_into().unwrap()),
        currency: mine.currency,
        mint: mine.mint,
        token: mine.token,
    }
}
