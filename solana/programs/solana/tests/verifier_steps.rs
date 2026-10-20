//! The native proof verifier's step schedule and compute-unit ceiling, measured
//! on every `advance_native_proof` transaction of a real proof in LiteSVM.
mod common;
use common::*;

/// The runtime's per-transaction compute-unit limit.
const TRANSACTION_LIMIT: u64 = 1_400_000;
/// Headroom the envelope keeps below the transaction limit, for runtime cost
/// changes and the prefix instruction's variation between epochs.
const MARGIN: u64 = 150_000;

#[test]
fn every_native_proof_step_stays_under_the_verifier_compute_envelope() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut mine = Mine::currency([120; 32], token, |parameters| {
            parameters.epoch_budget = 5;
            parameters.era_length = 2;
        });
        let epoch = mine.seeded_epoch();
        let recipient = mine.payer.pubkey();
        let (proof, _) = mine.committed_proof(epoch, recipient);
        mine.open_proof_window(epoch);
        mine.upload(epoch, &proof);
        let units = mine.verify(epoch, &proof);
        // One binding step, 22 primality steps (64 rounds, 3 per step), the
        // residual, 32 + 32 RSA steps (256 exponent bits, 8 per step), the check.
        assert_eq!(units.len(), 89);
        assert_eq!(units.len() as u64, solana::verifier::STEPS);
        let envelope = solana::verifier::STEP_COMPUTE_UNITS;
        assert!(envelope + MARGIN <= TRANSACTION_LIMIT);
        // RSA steps cost one squaring per exponent bit plus one multiplication
        // per set bit, so an exponent byte of all ones is the worst case. A
        // proof's exponents (ℓ, then r) rarely contain one: extrapolate each
        // measured RSA step to eight set bits with the fitted cost of a bit.
        let state: solana::NativeVerification = mine.state(proof.address);
        let exponents = [&proof.data[solana::verifier::layout::PRIME], &state.core.residual[..]];
        let rsa: Vec<(u32, u64)> = (0..64)
            .map(|index| {
                let exponent = exponents[index / 32];
                let set = exponent[31 - index % 32].count_ones();
                (set, units[24 + index])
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
        let per_bit = covariance / variance;
        assert!(per_bit > 0.0, "a set exponent bit must cost a multiplication");
        let worst = rsa
            .iter()
            .map(|(set, value)| *value as f64 + per_bit * f64::from(8 - set))
            .fold(0.0, f64::max)
            .ceil() as u64;
        let max = *units.iter().max().unwrap();
        let mean = units.iter().sum::<u64>() / units.len() as u64;
        let heaviest = units.iter().position(|value| *value == max).unwrap();
        println!(
            "{}",
            json!({"verifier_steps":{"token":token.to_string(),"steps":units.len(),
                "max_compute_units":max,"heaviest_step":heaviest,"mean_compute_units":mean,
                "envelope":envelope,"multiplication_compute_units":per_bit.round(),
                "worst_case_compute_units":worst,"per_step":units}})
        );
        assert!(
            worst <= envelope,
            "an RSA step with eight set bits would use about {worst} CU, above the {envelope} CU envelope"
        );
        for (step, value) in units.iter().enumerate() {
            assert!(
                *value <= envelope,
                "advance_native_proof step {step} used {value} CU, above the {envelope} CU envelope"
            );
        }
    }
}
