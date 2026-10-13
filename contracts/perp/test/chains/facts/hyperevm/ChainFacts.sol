// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

// Test only. What a test that runs under every chain's build is told about the build it is in,
// chosen with the chain layer by the build profile (import path `prrp-chain-facts/`). This is
// the HyperEVM build's. `ChainFactsTest` in `test/chains/ChainFacts.t.sol` holds the chain layer
// of the build to it.

// The public chain number the chain layer of this build lists.
uint256 constant PUBLIC_CHAIN = 998;
// The public chain number of the other chain's layer, which this build does not list.
uint256 constant ANOTHER_LAYERS_PUBLIC_CHAIN = 99801;
// The largest number of items in one mining batch that the chain layer of this build declares.
uint256 constant LAYER_BATCH_MAX_ITEMS = 48;
