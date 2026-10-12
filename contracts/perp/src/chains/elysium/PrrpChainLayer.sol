// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpChainRules, ChainKind} from "../common/PrrpChainRules.sol";
import {PrrpApprovedRelease} from "prrp-release/PrrpApprovedRelease.sol";

/// @notice The chain layer of Elysium's test network: everything a PRRP contract needs to know
/// about the chain it runs on (specification annex `decentralized-operation.md`, section 10.1).
/// Chosen at build time by the import path `prrp-chain/` (build profile `elysium`).
///
/// NOTHING HERE WAS TRIED ON ELYSIUM. The layer was written from the specification and proven on
/// a local chain whose contract at `0x64` is a stand-in (`test/standins/ElysiumBuiltIn.sol`). A
/// stand-in proves only what was programmed into it.
///
/// - Permitted chain numbers: 31337 locally and 99801 publicly. HyperEVM's numbers, 998 and 999,
///   are not listed, so every contract of this build refuses to deploy there.
/// - Block reference and hash: `arbBlockNumber()` and `arbBlockHash(uint256)` of the built-in
///   contract at address `0x64`. The chain's ordinary operations for the number and the hash of
///   a block are not used and must not be: there they return the parent chain's number and a
///   value known in advance. The built-in contract answers for the 256 blocks before the
///   executing one, about 41 seconds, and refuses every other number; a refusal, an empty reply
///   and a reply of another size are each read here as a zero hash, which is "cannot be read".
/// - Approved configurations: the mine's and the token's, from the release being built (the
///   directory `releases/testnet` beside this file, chosen by the import path `prrp-release/`).
///   A placeholder with the same values as HyperEVM's placeholder; the fingerprints of the
///   deployment are fixed later (annex section 10.4, step 8). Every other contract: none.
/// - The mine's six constants: not set. Ticket 214 sets them from read-only simulations of
///   complete mining transactions against Elysium; modular exponentiation costs six times as
///   much there, so HyperEVM's figures do not carry over. Until then the mine of this build
///   refuses to deploy on chain 99801.
/// - The exchange's constants: not set, and not needed while no exchange is deployed on Elysium,
///   which has no reader of Hyperliquid's prices. This directory therefore holds no price source.
///   A contract checks only the constants it uses itself, so a release of the token and the mine
///   alone is not held up by them.
///
/// The answers are `virtual` only so that a test can build a contract over answers the test
/// sets. No contract under `src/` overrides one.
abstract contract PrrpChainLayer is PrrpChainRules {
    uint256 internal constant LOCAL_CHAIN = 31337;
    uint256 internal constant ELYSIUM_TESTNET = 99801;

    /// @notice For how many blocks after a block its hash can still be read.
    uint256 internal constant READABLE_BLOCK_HASHES = 256;

    /// What `_callGasHandedOn` takes off beside the chain's own share.
    uint256 private constant CALL_SETUP_GAS = 1_000;

    function _chainKind(uint256 chainNumber) internal pure override returns (ChainKind) {
        if (chainNumber == LOCAL_CHAIN) return ChainKind.Local;
        if (chainNumber == ELYSIUM_TESTNET) return ChainKind.Public;
        return ChainKind.Unlisted;
    }

    function _approvedConfiguration(bytes32 contractName) internal pure virtual override returns (bytes32) {
        if (contractName == "PrrpMine") return PrrpApprovedRelease.MINE;
        if (contractName == "PrrpToken") return PrrpApprovedRelease.TOKEN;
        return bytes32(0);
    }

    /// `arbBlockNumber()` of the built-in contract at `0x64`: Elysium's own block number. Zero
    /// when the contract gives no 32-byte answer, which the chain itself never does; no call
    /// that carries this read fails because of it.
    function _blockReference() internal view virtual override returns (uint256 blockReference) {
        assembly ("memory-safe") {
            mstore(0, shl(224, 0xa3b1b31d)) // arbBlockNumber()
            // The call is made before the size of its reply is read: the arguments of one
            // expression are evaluated from the last to the first.
            let answered := staticcall(gas(), 0x64, 0, 4, 0, 0x20)
            if and(answered, eq(returndatasize(), 0x20)) { blockReference := mload(0) }
        }
    }

    /// `arbBlockHash(blockReference)` of the built-in contract at `0x64`: the hash of that
    /// Elysium block. Zero when the contract refuses the number, as it does for the executing
    /// block, for a later one and for one more than 256 back, and zero when its reply is not 32
    /// bytes.
    function _blockHashAt(uint256 blockReference) internal view virtual override returns (bytes32 blockHash) {
        assembly ("memory-safe") {
            mstore(0, shl(224, 0x2b407a82)) // arbBlockHash(uint256)
            mstore(4, blockReference)
            let answered := staticcall(gas(), 0x64, 0, 0x24, 0, 0x20)
            if and(answered, eq(returndatasize(), 0x20)) { blockHash := mload(0) }
        }
    }

    // The mine's constants: not set (ticket 214).

    function _miningItemMinGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _miningItemMaxGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _miningBatchMaxItems() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _miningBatchReserveGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _mineMaxCollections() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    /// A call hands on at most 63 of every 64 units of the gas left when it is made, less 1,000
    /// for the steps before the call and the call's own charge: the rule of Ethereum, to which
    /// the chain's documentation gives no exception. It has not been measured on Elysium; ticket
    /// 214 confirms or replaces it with the mine's constants.
    function _callGasHandedOn(uint256 gasLeft) internal pure virtual override returns (uint256) {
        uint256 held = gasLeft / 64 + CALL_SETUP_GAS;
        return gasLeft > held ? gasLeft - held : 0;
    }

    // The exchange's constants: not set, and no exchange is deployed on Elysium.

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

    function _batchMaxCollectionItems() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _batchReserveGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _liquidationMaxPositions() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _collectionMaxClaimRecords() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _closeBaseGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _closePositionGas() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    function _closeMaxPositions() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    /// The entries of one page of a list view: measured on this chain against the gas an
    /// endpoint answers a call with, and never taken from another chain's layer.
    function _listPageEntries() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }
}
