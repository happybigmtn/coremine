// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {ChainRules, ChainKind} from "../../src/chains/common/ChainRules.sol";
import {ChainConfiguration} from "chain-configuration/ChainConfiguration.sol";

/// @notice The generic EVM chain layer of a named independent configuration
/// (`configurations/<name>.json`, built by `python -m coremine.build`). Chosen at build time by the
/// import path `chain-layer/`; `chain-configuration/` names the directory that the build writes
/// for the configuration, which holds its `ChainConfiguration` library.
///
/// - Permitted chain number: the configuration's `CHAIN_ID` alone, treated as public, so each
///   contract deploys there only with the configuration's own approved values and refuses every
///   other chain number.
/// - Approved configurations: `MINE` for `CoreMine` and `TOKEN` for `CoreToken`, the
///   fingerprints of the configuration's constructor values.
/// - Block reference and hash: the ordinary block number and block hash. A hash stays readable
///   for 256 blocks.
/// - The mine's gas figures are those measured for the built mine on a local node priced as
///   Ethereum at Cancun (2,048-bit modulus, 64 primality rounds). They are not a measurement on
///   any public chain; a release measures its own chain before any public deployment.
abstract contract ChainLayer is ChainRules {
    /// @notice For how many blocks after a block its hash can still be read.
    uint256 internal constant READABLE_BLOCK_HASHES = 256;

    /// What `_callGasHandedOn` takes off beside the chain's own share.
    uint256 private constant CALL_SETUP_GAS = 1_000;

    // The constant is written first so that the compiled comparison is the one the layer generated
    // before this file existed, and a named configuration's code stays byte for byte the same.
    function _chainKind(uint256 chainNumber) internal pure override returns (ChainKind) {
        if (ChainConfiguration.CHAIN_ID == chainNumber) return ChainKind.Public;
        return ChainKind.Unlisted;
    }

    function _approvedConfiguration(bytes32 contractName) internal pure virtual override returns (bytes32) {
        if (contractName == "CoreMine") return ChainConfiguration.MINE;
        if (contractName == "CoreToken") return ChainConfiguration.TOKEN;
        return bytes32(0);
    }

    function _blockReference() internal view virtual override returns (uint256) {
        return block.number;
    }

    function _blockHashAt(uint256 blockReference) internal view virtual override returns (bytes32) {
        return blockhash(blockReference);
    }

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
    /// its reserve, its call data and a start of an epoch carried, fits a 30,000,000-gas block
    /// with a tenth to spare: 26,464,102 gas.
    function _miningBatchMaxItems() internal pure virtual override returns (uint256) {
        return 48;
    }

    /// Kept back for each item not yet reported. Reporting one proof as skipped and reading the
    /// next takes 6,751 gas at the longest path; this is about three times that.
    function _miningBatchReserveGas() internal pure virtual override returns (uint256) {
        return 20_000;
    }

    /// The largest number of commitments in one `recordLeaves`: a list of this length is
    /// recorded in a transaction of 2,626,997 gas, which leaves more than a tenth of a
    /// 3,000,000-gas block unused. About 1,050 gas a commitment.
    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return 2_500;
    }

    /// The largest number of collections in one `mine`: the dearest permitted call, which
    /// carries a seed fix, this many collections that each create coins twice, a proof under a
    /// root at the end of 24 siblings and a commitment, completes with a gas limit that leaves
    /// more than a tenth of a 3,000,000-gas block unused.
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
}
