// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

// Written by scripts/perp_mining_configuration.py, with mining-configuration.json beside this file,
// which records every value and where it comes from. Change the script, not this file.

/// @notice The approved configuration of the release `elysium-testnet`, as its chain layer
/// holds it. The placeholder release of the Elysium chain layer: the values of the HyperEVM test-network release, so that the layer has a configuration to hold a deployment to. The configuration of the Elysium test deployment, with a short era and an artificial airdrop root, is fixed later (decentralized-operation.md, section 10.4, step 8).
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
///   era_length: 3500
///   primality_rounds: 64
///   hint_bits: 16
///   longest_path: 24
///   earliest_start: 4102444800 (PLACEHOLDER)
///   airdrop_root: 0x604c123889468c9fffb6e9e66c0c4abc59cfcc784133716346d9e24e5b4413a3 (PLACEHOLDER)
/// `TOKEN` is the hash of epoch_budget, work_window_seconds, era_length, earliest_start and
/// airdrop_root, the five of them the token carries.
library PrrpApprovedRelease {
    bytes32 internal constant MINE = 0x36f6b538a9d8f882b45a5f7ba20a5e81d427af60068d705d495cb3e395f721d4;
    bytes32 internal constant TOKEN = 0x02a3ccbcb6c900a7e6493ae398ca3434f3f81bba20ce3cf922f2e6756ea61817;
}
