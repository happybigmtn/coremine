// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpChainRules, ChainKind} from "../common/PrrpChainRules.sol";

/// @notice The chain layer of HyperEVM's test network: everything a PRRP contract needs to know
/// about the chain it runs on (specification annex `decentralized-operation.md`, section 10.1).
/// Chosen at build time by the import path `prrp-chain/` (build profile `hyperevm`).
///
/// - Permitted chain numbers: 31337 locally and 998 publicly. HyperEVM mainnet, 999, is not
///   listed, so every contract of this build refuses to deploy there; a mainnet release is a
///   separate, separately reviewed build.
/// - Block reference and hash: the ordinary block number and block hash, which on HyperEVM are
///   the chain's own. A hash stays readable for 256 blocks.
/// - Approved configurations: none yet. Later tickets supply each contract's fingerprint.
/// - Gas constants: not set. They are measured on the chain by a later ticket; until then a
///   contract that uses one refuses to deploy on chain 998.
///
/// The answers are `virtual` only so that a test can build a contract over answers the test
/// sets. No contract under `src/` overrides one.
abstract contract PrrpChainLayer is PrrpChainRules {
    uint256 internal constant LOCAL_CHAIN = 31337;
    uint256 internal constant HYPEREVM_TESTNET = 998;

    /// @notice For how many blocks after a block its hash can still be read.
    uint256 internal constant READABLE_BLOCK_HASHES = 256;

    function _chainKind(uint256 chainNumber) internal pure override returns (ChainKind) {
        if (chainNumber == LOCAL_CHAIN) return ChainKind.Local;
        if (chainNumber == HYPEREVM_TESTNET) return ChainKind.Public;
        return ChainKind.Unlisted;
    }

    function _approvedConfiguration(bytes32) internal pure virtual override returns (bytes32) {
        return bytes32(0);
    }

    function _blockReference() internal view virtual override returns (uint256) {
        return block.number;
    }

    function _blockHashAt(uint256 blockReference) internal view virtual override returns (bytes32) {
        return blockhash(blockReference);
    }

    // The mine's constants.

    function _miningItemMinGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _miningItemMaxGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _miningBatchMaxItems() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    // The exchange's constants.

    function _gasEscrow() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _batchElementMinGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _batchElementMaxGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _batchMaxElements() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _liquidationMaxPositions() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }
}
