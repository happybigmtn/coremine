// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

// Written by scripts/perp_mining_configuration.py, with mining-configuration.json beside this file,
// which records every value and where it comes from. Change the script, not this file.

/// @notice The approved configuration of the release `hyperevm-rehearsal`, as its chain layer
/// holds it. The release for the throwaway rehearsal: the test-network release with an era of 72 seeded epochs and no other difference.
///
/// PLACEHOLDER. The computation length is not calibrated, no earliest start has been announced
/// and no airdrop snapshot has been taken. Ticket 92 rebuilds the release with the real values.
///
/// `MINE` is the hash of these values, each as 32 bytes, in this order:
///   modulus_id: 0xbe1d9f9820679db7822e3726e7781cb1ba292acdd86a4786cdd7009ed92a017b
///   squarings: 1840000000 (PLACEHOLDER)
///   work_window_seconds: 3600
///   proof_window_seconds: 3600
///   epoch_budget: 41666666666666666666666
///   era_length: 72
///   primality_rounds: 64
///   hint_bits: 16
///   longest_path: 24
///   earliest_start: 4102444800 (PLACEHOLDER)
///   airdrop_root: 0x604c123889468c9fffb6e9e66c0c4abc59cfcc784133716346d9e24e5b4413a3 (PLACEHOLDER)
/// `TOKEN` is the hash of epoch_budget, work_window_seconds, era_length, earliest_start and
/// airdrop_root, the five of them the token carries.
library PrrpApprovedRelease {
    bytes32 internal constant MINE = 0xc750fc21ea6eb6f037027daaef6084bae14cecc5c21ddbacd8e9c908adc46456;
    bytes32 internal constant TOKEN = 0x22bcbe49ccb03d8cde6438027721a74751eadaed64271f32fcf454ca3046bc1a;
}
