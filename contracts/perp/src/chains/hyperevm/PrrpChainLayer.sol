// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpChainRules, ChainKind} from "../common/PrrpChainRules.sol";
import {PrrpApprovedRelease} from "prrp-release/PrrpApprovedRelease.sol";

/// @notice The chain layer of HyperEVM's test network: everything a PRRP contract needs to know
/// about the chain it runs on (specification annex `decentralized-operation.md`, section 10.1).
/// Chosen at build time by the import path `prrp-chain/` (build profile `hyperevm`).
///
/// - Permitted chain numbers: 31337 locally and 998 publicly. HyperEVM mainnet, 999, is not
///   listed, so every contract of this build refuses to deploy there; a mainnet release is a
///   separate, separately reviewed build.
/// - Block reference and hash: the ordinary block number and block hash, which on HyperEVM are
///   the chain's own. A hash stays readable for 256 blocks.
/// - Approved configurations: the mine's and the token's, which are the fingerprints of the
///   release being built. A release is one directory under `releases/` beside this file, chosen
///   at build time by the import path `prrp-release/`: `testnet` for the test-network release
///   and `rehearsal` for the throwaway rehearsal, which differs in the era length alone. Both
///   are placeholders until the computation length is calibrated. Every other contract: none
///   yet; later tickets supply each one's fingerprint.
/// - The figures of a mining call with several items (the least and the most gas of an item,
///   the largest number of items, and the reserve kept back for each item still to report) are
///   set from the measurement of ticket 38, which is of the built mine on a local node priced
///   as Ethereum at Cancun, with this chain's kinds of block read from its settings file. They
///   are not a measurement taken on HyperEVM; the measurement on the chain (deployment gate 3)
///   confirms or replaces them before any public deployment.
/// - Every other gas constant: not set. Each is measured by a later ticket; until then a
///   contract that uses one refuses to deploy on chain 998.
///
/// The answers are `virtual` only so that a test can build a contract over answers the test
/// sets. No contract under `src/` overrides one.
abstract contract PrrpChainLayer is PrrpChainRules {
    uint256 internal constant LOCAL_CHAIN = 31337;
    uint256 internal constant HYPEREVM_TESTNET = 998;

    /// @notice For how many blocks after a block its hash can still be read.
    uint256 internal constant READABLE_BLOCK_HASHES = 256;

    /// What `_callGasHandedOn` takes off beside the chain's own share.
    uint256 private constant CALL_SETUP_GAS = 1_000;

    function _chainKind(uint256 chainNumber) internal pure override returns (ChainKind) {
        if (chainNumber == LOCAL_CHAIN) return ChainKind.Local;
        if (chainNumber == HYPEREVM_TESTNET) return ChainKind.Public;
        return ChainKind.Unlisted;
    }

    function _approvedConfiguration(bytes32 contractName) internal pure virtual override returns (bytes32) {
        if (contractName == "PrrpMine") return PrrpApprovedRelease.MINE;
        if (contractName == "PrrpToken") return PrrpApprovedRelease.TOKEN;
        return bytes32(0);
    }

    function _blockReference() internal view virtual override returns (uint256) {
        return block.number;
    }

    function _blockHashAt(uint256 blockReference) internal view virtual override returns (bytes32) {
        return blockhash(blockReference);
    }

    // The mine's constants. The first four are held against what is measured by
    // `test/mining/PrrpMineManyItemsGas.t.sol`, with 64 primality rounds and a 2,048-bit modulus.

    /// An item is started only if this much gas can be given to it. The dearest item, a proof
    /// under a root at the end of a path of 24 siblings, needs 392,441 gas as a call; this is
    /// 14.7% above it. The dearest collection needs 119,017.
    function _miningItemMinGas() internal pure virtual override returns (uint256) {
        return 450_000;
    }

    /// An item is given no more than this: 27.4% above the dearest item's need.
    function _miningItemMaxGas() internal pure virtual override returns (uint256) {
        return 500_000;
    }

    /// The largest number for which a call whose every item uses the most gas of an item, with
    /// its reserve, its call data and a start of an epoch carried, fits this chain's largest
    /// kind of block with a tenth to spare: 26,464,102 gas of 30,000,000.
    function _miningBatchMaxItems() internal pure virtual override returns (uint256) {
        return 48;
    }

    /// Kept back for each item not yet reported. Reporting one proof as skipped and reading the
    /// next takes 6,751 gas at the longest path; this is about three times that.
    function _miningBatchReserveGas() internal pure virtual override returns (uint256) {
        return 20_000;
    }

    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    /// The largest number of collections in one `mine`, held against what is measured by
    /// `test/mining/PrrpMineEntryGas.t.sol`: the dearest permitted call, which carries a seed
    /// fix, this many collections that each create PRRP twice, a proof under a root at the end
    /// of 24 siblings and a commitment, completes with a gas limit that leaves more than a tenth
    /// of this chain's smallest kind of block unused. 26 would still fit; 27 would not.
    function _mineMaxCollections() internal pure virtual override returns (uint256) {
        return 24;
    }

    /// A call hands on at most 63 of every 64 units of the gas left when it is made, as on
    /// Ethereum. The gas left is read some steps before the call, and the call is charged 100
    /// gas for an address already in use, so 1,000 more is taken off: several times those steps.
    function _callGasHandedOn(uint256 gasLeft) internal pure virtual override returns (uint256) {
        uint256 held = gasLeft / 64 + CALL_SETUP_GAS;
        return gasLeft > held ? gasLeft - held : 0;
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
}
