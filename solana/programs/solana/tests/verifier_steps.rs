//! The native proof verifier's step schedule and compute-unit envelope, measured
//! on every `advance_native_proof` transaction of a real proof in LiteSVM.
mod common;
use common::*;
use solana::verifier::{
    layout, BITS_PER_STEP, EXPONENT_BITS, PRIMALITY_ROUNDS, ROUNDS_PER_STEP, STEPS,
    STEP_COMPUTE_UNITS,
};

/// The runtime's per-transaction compute-unit limit.
const TRANSACTION_LIMIT: u64 = 1_400_000;
/// Headroom the envelope keeps below the transaction limit, for runtime cost
/// changes such as a new SBPF version.
const MARGIN: u64 = 100_000;

#[test]
fn every_native_proof_step_stays_under_the_verifier_compute_envelope() {
    assert!(STEP_COMPUTE_UNITS + MARGIN <= TRANSACTION_LIMIT);
    for (founder, token) in [
        (31, anchor_spl::token::Token::id()),
        (32, anchor_spl::token_2022::Token2022::id()),
    ] {
        // A fixed founder fixes the currency and so the proof: every run
        // measures the same transactions.
        let mut mine = Mine::currency_founded_by(
            Keypair::new_from_array([founder; 32]),
            [120; 32],
            token,
            |parameters| {
                parameters.epoch_budget = 5;
                parameters.era_length = 2;
            },
        );
        let epoch = mine.seeded_epoch();
        let recipient = mine.payer.pubkey();
        let (proof, _) = mine.committed_proof(epoch, recipient);
        mine.open_proof_window(epoch);
        mine.upload(epoch, &proof);
        let units = mine.verify(epoch, &proof);
        // One binding step, the primality steps (64 rounds, ROUNDS_PER_STEP per step),
        // the residual and 32 combined-power steps (256 exponent bits, 8 per step;
        // the last also checks the result).
        assert_eq!(units.len() as u64, STEPS);

        // Combined-power steps cost one squaring per exponent bit plus one
        // multiplication per bit where ℓ or r has a set bit, so a window where
        // every bit position has one is the worst case, which a given proof's
        // exponents may not contain. Extrapolate each measured step to eight
        // multiplications with the fitted cost of one multiplication.
        let first_rsa = (1 + PRIMALITY_ROUNDS.div_ceil(ROUNDS_PER_STEP) + 1) as usize;
        let per_power = (EXPONENT_BITS / BITS_PER_STEP) as usize;
        let state: solana::NativeVerification = mine.state(proof.address);
        // The state's residual is cleared at the end, so recompute r = 2^T mod ℓ.
        let _ = &state;
        let residual = residual_of(&proof.data);
        let exponents = [&proof.data[layout::PRIME], &residual[..]];
        let rsa: Vec<(u32, u64)> = (0..per_power)
            .map(|index| {
                // Bits are processed most significant first; integers are little-endian.
                let at = exponents[0].len() - 1 - index;
                let set = (exponents[0][at] | exponents[1][at]).count_ones();
                (set, units[first_rsa + index])
            })
            .collect();
        let count = rsa.len() as f64;
        let mean_set = rsa.iter().map(|(set, _)| f64::from(*set)).sum::<f64>() / count;
        let mean_units = rsa.iter().map(|(_, value)| *value as f64).sum::<f64>() / count;
        let covariance: f64 = rsa
            .iter()
            .map(|(set, value)| (f64::from(*set) - mean_set) * (*value as f64 - mean_units))
            .sum();
        let variance: f64 = rsa
            .iter()
            .map(|(set, _)| (f64::from(*set) - mean_set).powi(2))
            .sum();
        assert!(variance > 0.0, "the proof's exponent bytes must differ in set bits");
        let per_bit = covariance / variance;
        assert!(per_bit > 0.0, "a set exponent bit must cost a multiplication");
        let worst_step = rsa
            .iter()
            .map(|(set, value)| *value as f64 + per_bit * f64::from(BITS_PER_STEP as u32 - set))
            .fold(0.0, f64::max)
            .ceil() as u64;

        // Each step above carried a no-op epoch-advance prefix. Once per epoch a
        // step's prefix instead seeds the latest epoch or starts the next one:
        // measure both on this bank and add the heavier difference.
        let noop = mine.advance_epoch();
        let latest: solana::NativeCurrency = mine.state(mine.currency);
        let latest = epoch_address(mine.currency, latest.latest_epoch);
        let started: solana::NativeEpoch = mine.state(latest);
        time(
            &mut mine.svm,
            started.start_time as i64 + 1,
            started.start_slot + 1,
        );
        mine.svm.set_sysvar(&solana_slot_hashes::SlotHashes::new(&[(
            started.start_slot,
            [19u8; 32].into(),
        )]));
        let seeding = mine.advance_epoch();
        assert_ne!(mine.state::<solana::NativeEpoch>(latest).seed, [0; 32]);
        time(
            &mut mine.svm,
            started.commit_deadline as i64,
            started.start_slot + 2,
        );
        let starting = mine.advance_epoch();
        let config: solana::NativeCurrency = mine.state(mine.currency);
        assert_eq!(epoch_address(mine.currency, config.latest_epoch - 1), latest);
        let heavy_prefix = seeding.max(starting).saturating_sub(noop);
        let worst = worst_step + heavy_prefix;

        let max = *units.iter().max().unwrap();
        let mean = units.iter().sum::<u64>() / units.len() as u64;
        let heaviest = units.iter().position(|value| *value == max).unwrap();
        println!(
            "{}",
            json!({"verifier_steps":{"token":token.to_string(),"steps":units.len(),
                "max_compute_units":max,"heaviest_step":heaviest,"mean_compute_units":mean,
                "multiplication_compute_units":per_bit.round(),"worst_rsa_step":worst_step,
                "noop_prefix":noop,"seeding_prefix":seeding,"starting_prefix":starting,
                "worst_transaction":worst,"envelope":STEP_COMPUTE_UNITS,"per_step":units}})
        );
        for (step, value) in units.iter().enumerate() {
            assert!(
                *value <= STEP_COMPUTE_UNITS,
                "advance_native_proof step {step} used {value} CU, above the {STEP_COMPUTE_UNITS} CU envelope"
            );
        }
        assert!(
            worst <= STEP_COMPUTE_UNITS,
            "an RSA step with eight set bits and an epoch-starting prefix would use about \
             {worst} CU, above the {STEP_COMPUTE_UNITS} CU envelope"
        );
    }
}

/// `r = 2^T mod ℓ` as 32 little-endian bytes, from a proof payload.
fn residual_of(data: &[u8]) -> [u8; 32] {
    use num_bigint::BigUint;
    let ell = BigUint::from_bytes_le(&data[layout::PRIME]);
    let work = u64::from_le_bytes(data[layout::SQUARINGS].try_into().unwrap());
    let r = BigUint::from(2u8).modpow(&BigUint::from(work), &ell);
    let mut out = [0u8; 32];
    let bytes = r.to_bytes_le();
    out[..bytes.len()].copy_from_slice(&bytes);
    out
}
