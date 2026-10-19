// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {ChainKind} from "../../../../src/chains/common/ChainRules.sol";
import {PrrpChainRules} from "../common/PrrpChainRules.sol";
import {PrrpApprovedRelease} from "prrp-release/PrrpApprovedRelease.sol";

/// @notice The chain layer of HyperEVM's test network: everything a PRRP contract needs to know
/// about the chain it runs on (specification annex `decentralized-operation.md`, section 10.1).
/// Chosen at build time by the import path `chain-layer/` (build profile `hyperevm`).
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
///   are placeholders until the computation length is calibrated. Each other consumer imports only its own
///   PrrpApproved<Contract> library and overrides its own answer. Those approvals cannot live
///   here: a predecessor's code must not import a consumer approval that hashes that code.
///   Missing admitted inputs leave that consumer's approval zero and its public deployment refused.
/// - The figures of a mining call with several items (the least and the most gas of an item,
///   the largest number of items, and the reserve kept back for each item still to report) are
///   set from the measurement of ticket 38, which is of the built mine on a local node priced
///   as Ethereum at Cancun, with this chain's kinds of block read from its settings file. They
///   are not a measurement taken on HyperEVM; the measurement on the chain (deployment gate 3)
///   confirms or replaces them before any public deployment.
/// - The largest number of commitments in one `recordLeaves`, and every constant of the
///   exchange but one, are set from the measurements of ticket 67
///   (`test/chains/hyperevm/`, recorded in `docs/verification/prrp-gas/`), which are of the built
///   contracts on a local node priced as Ethereum at Cancun, with this chain's kinds of block
///   read from its settings file. They too are not a measurement taken on HyperEVM, and the
///   measurement on the chain confirms or replaces them. Each is written here, in the layer of
///   the chain it was measured for; another chain's layer takes none of them over.
/// - The gas escrow of a position: not set. It is the measured gas of liquidating one position
///   times an envelope gas price with a quarter added, and the envelope is not decided. Until
///   it is, custody and ledger refuses to deploy on chain 998.
///
/// The answers are `virtual` only so that a test can build a contract over answers the test
/// sets. Production consumers override only their own configuration approval.
abstract contract ChainLayer is PrrpChainRules {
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

    /// The largest number of commitments in one `recordLeaves`, held against what is measured
    /// by `test/chains/hyperevm/PrrpMineMeasuredGas.t.sol`: a list of this length is recorded in
    /// a transaction of 2,626,997 gas, which leaves more than a tenth of this chain's smallest
    /// kind of block unused; a list a hundred longer, at 2,729,905, would not. About 1,050 gas a
    /// commitment.
    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return 2_500;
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

    // The exchange's constants. Each is held against what `test/chains/hyperevm/
    // PrrpExchangeMeasuredGas.t.sol` measures on the built contracts in the dearest state the
    // tests construct: the second era, 25 buckets of staker income to update, four funded claim
    // records and staking income to credit, and nobody yet holding what the call pays them.
    // Custody and ledger with all of them and an escrow is 24,575 bytes of the 24,576 a contract
    // may have. Two of its views answer the same number here, which the compiler then writes
    // once; with two different numbers the contract would be 19 bytes larger and over that
    // limit, so whoever resets one of the two measures the size of that build again
    // (`testTheBuildWithEveryConstantSetFitsTheLimitOnDeployedCode`).

    /// Not set: the escrow is the measured worst-case gas of liquidating one position by
    /// itself, 531,113, times an envelope gas price with a quarter added, and the envelope is
    /// not decided. At the planning envelope of 10 gwei that gas gives 0.006639 of the gas
    /// token, where the planning figure of 200,000 gas gave 0.0025.
    function _gasEscrow() internal pure virtual override returns (uint256) {
        return NOT_SET;
    }

    /// One minimum for every kind of element, since custody and ledger compiles in one. An
    /// element is started only if this much gas can be given to it. The dearest single request,
    /// an open signed by a session key, needs 853,357 as the inner call of a batch, 14.7% under
    /// this; the dearest liquidation call of three positions needs 893,601, a tenth under it. A
    /// close is held to its own requirement below.
    function _batchElementMinGas() internal pure virtual override returns (uint256) {
        return 1_000_000;
    }

    /// An element is given no more than this: what the largest element a batch carries, a
    /// close of twelve positions, has to be given, which is the 2,640,000 it requires and the
    /// share of one in 64 that the call into it keeps, rounded up. The batch that carries that
    /// close needs 2,752,754 gas for its outer call, which this chain's smallest block holds.
    function _batchElementMaxGas() internal pure virtual override returns (uint256) {
        return 2_700_000;
    }

    /// The largest number for which a batch whose every element uses the most gas of an
    /// element, with its reserve and its call data, fits this chain's largest kind of block
    /// with a tenth to spare: 24,971,396 gas of 30,000,000. Ten would not.
    function _batchMaxElements() internal pure virtual override returns (uint256) {
        return 9;
    }

    /// With the 22 records of one collection: three collection items at that limit in front
    /// of one signed withdrawal execute with a gas limit of 2,636,966, which leaves a tenth of
    /// this chain's smallest kind of block unused. A fourth item, 501,417 more, would not, and
    /// neither would a 23rd record in each. It is the same number as the largest number of
    /// positions in one liquidation, on which the size of custody and ledger depends (above).
    function _batchMaxCollectionItems() internal pure virtual override returns (uint256) {
        return 3;
    }

    /// Kept back for each element not yet reported. All the outer call of a batch needs for
    /// itself in the dearest case is 60,583 gas: to read an open, to make the call that carries
    /// its escrow, to report it refused after it used up what it was given, and to credit the
    /// unused escrow to a sender with no credit yet, when no credit exists at all. This is 7%
    /// above it, and the largest amount that takes two bytes of code where a larger one takes
    /// three.
    function _batchReserveGas() internal pure virtual override returns (uint256) {
        return 65_000;
    }

    /// The longest list whose dearest call, 893,601 gas as the inner call of a batch, leaves a
    /// tenth of the least gas of an element: one more position costs 158,063. The same call
    /// settles the positions of a retired market, three a call.
    function _liquidationMaxPositions() internal pure virtual override returns (uint256) {
        return 3;
    }

    /// See `_batchMaxCollectionItems`. A collection of 22 records needs 532,279 gas as the
    /// inner call of a batch, 22,896 for each record.
    function _collectionMaxClaimRecords() internal pure virtual override returns (uint256) {
        return 22;
    }

    /// The gas a close requires when it starts is this and `_closePositionGas` for each listed
    /// position. The dearest close, of losses with every fee distributed, needs 809,628 gas at
    /// its entry point for one position, 1,000,695 for two, 1,134,481 for three, 1,537,745 for
    /// six and 2,252,367 for twelve: each is at least a tenth under what is required of it.
    function _closeBaseGas() internal pure virtual override returns (uint256) {
        return 840_000;
    }

    function _closePositionGas() internal pure virtual override returns (uint256) {
        return 150_000;
    }

    /// The largest number for which a close sent by itself with the 2,640,000 gas it requires,
    /// and what a transaction costs before its call starts, fits this chain's smallest kind of
    /// block with a tenth to spare.
    function _closeMaxPositions() internal pure virtual override returns (uint256) {
        return 12;
    }

    /// The entries of one page of a list view. Ticket 203 set 100 from its measurement of a
    /// full page of each list (`test/exchange/PrrpExchangeViews.t.sol`): the dearest, 100
    /// positions, is answered with 1,731,549 gas, under the 3,000,000 of this chain's smallest
    /// kind of block. Ticket 67 moved the figure here from a core source.
    function _listPageEntries() internal pure virtual override returns (uint256) {
        return 100;
    }
}
