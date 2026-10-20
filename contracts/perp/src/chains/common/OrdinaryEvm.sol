// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {ChainRules} from "./ChainRules.sol";

/// @notice The answers of an ordinary EVM chain, which a chain's `ChainLayer` inherits so that it
/// states only where its chain differs: the ordinary block number and block hash, a hash readable
/// for 256 blocks, and a call that hands on 63 of every 64 units of gas.
abstract contract OrdinaryEvm is ChainRules {
    /// @notice For how many blocks after a block its hash can still be read.
    uint256 internal constant READABLE_BLOCK_HASHES = 256;

    /// What `_callGasHandedOn` takes off beside the chain's own share.
    uint256 private constant CALL_SETUP_GAS = 1_000;

    function _blockReference() internal view virtual override returns (uint256) {
        return block.number;
    }

    function _blockHashAt(uint256 blockReference) internal view virtual override returns (bytes32) {
        return blockhash(blockReference);
    }

    /// A call hands on at most 63 of every 64 units of the gas left when it is made, as on
    /// Ethereum. The gas left is read some steps before the call, and the call is charged 100
    /// gas for an address already in use, so 1,000 more is taken off: several times those steps.
    function _callGasHandedOn(uint256 gasLeft) internal pure virtual override returns (uint256) {
        uint256 held = gasLeft / 64 + CALL_SETUP_GAS;
        return gasLeft > held ? gasLeft - held : 0;
    }
}
