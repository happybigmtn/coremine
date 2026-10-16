// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

/// The supported domain of the native miner, reference model and EVM deployment.
/// Native command-line integers use signed64 nonnegative values; mining tips use88 bits.
library CoreConfiguration {
    uint256 internal constant NATIVE_MAX = (1 << 63) - 1;
    error UnsupportedConfiguration(bytes32 field);

    function schedule(uint256 budget, uint256 window, uint256 era, uint256 start, uint256 airdrop)
        internal view
    {
        if (block.chainid == 0 || block.chainid > NATIVE_MAX) revert UnsupportedConfiguration("chain_id");
        if (budget == 0 || budget >= 1 << 88) revert UnsupportedConfiguration("epoch_budget");
        if (window == 0 || window > NATIVE_MAX) revert UnsupportedConfiguration("work_window");
        if (era == 0) revert UnsupportedConfiguration("era_length");
        if (start > NATIVE_MAX) revert UnsupportedConfiguration("earliest_start");
        // Keep the inherited arithmetic guard independently of the exact ceiling.
        if (budget > type(uint256).max / 2 / era) revert UnsupportedConfiguration("schedule");
        uint256 sum;
        for (uint256 i; i < 76; ++i) sum += budget >> i;
        uint256 lifetime = era * sum;
        if (airdrop > type(uint256).max - lifetime) revert UnsupportedConfiguration("airdrop_ceiling");
        deadline(start > block.timestamp ? start : block.timestamp, window, 0);
    }

    function deadline(uint256 start, uint256 window, uint256 proof) internal pure {
        if (start > NATIVE_MAX || window > NATIVE_MAX - start || proof > NATIVE_MAX - start - window)
            revert UnsupportedConfiguration("deadline");
    }
}
