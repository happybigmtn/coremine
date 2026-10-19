// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {ChainKind} from "../../../../src/chains/common/ChainRules.sol";
import {PrrpChainRules} from "../common/PrrpChainRules.sol";
import {PrrpApprovedRelease} from "prrp-release/PrrpApprovedRelease.sol";

/// @notice The chain layer of Elysium's test network: everything a PRRP contract needs to know
/// about the chain it runs on (specification annex `decentralized-operation.md`, section 10.1).
/// Chosen at build time by the import path `chain-layer/` (build profile `elysium`).
///
/// NOTHING HERE WAS SENT TO ELYSIUM. The layer was written from the specification and proven on
/// a local chain whose contract at `0x64` is a stand-in (`test/standins/ElysiumBuiltIn.sol`); a
/// stand-in proves only what was programmed into it. The mine's gas constants alone come from
/// Elysium, by read-only simulation (ticket 214).
///
/// - Permitted chain numbers: 31337 locally and 99801 publicly. HyperEVM's numbers, 998 and 999,
///   are not listed, so every contract of this build refuses to deploy there.
/// - Block reference and hash: `arbBlockNumber()` and `arbBlockHash(uint256)` of the built-in
///   contract at address `0x64`. The chain's ordinary operations for the number and the hash of
///   a block are not used and must not be: there they return the parent chain's number and a
///   value known in advance. The built-in contract answers for the 256 blocks before the
///   executing one, about 41 seconds, and refuses every other number; a refusal, an empty reply
///   and a reply of another size are each read here as a zero hash, which is "cannot be read".
///   The block number has no such reading: without a 32-byte answer the call fails.
/// - Approved configurations: the mine's and the token's, from the release being built (the
///   directory `releases/testnet` beside this file, chosen by the import path `prrp-release/`).
///   A placeholder with the same values as HyperEVM's placeholder; the fingerprints of the
///   deployment are fixed later (annex section 10.4, step 8). Every other contract: none.
/// - The mine's six constants: set by ticket 214 from read-only simulations of complete mining
///   transactions against an Elysium endpoint, where modular exponentiation costs six times
///   what it costs on HyperEVM. They are what the endpoint computed at one block of the test
///   network; no transaction was sent, and what the sequencer includes is not shown.
/// - The exchange's constants: not set, and not needed while no exchange is deployed on Elysium,
///   which has no reader of Hyperliquid's prices. This directory therefore holds no price source.
///   A contract checks only the constants it uses itself, so a release of the token and the mine
///   alone is not held up by them.
///
/// The answers are `virtual` only so that a test can build a contract over answers the test
/// sets. No contract under `src/` overrides one.
abstract contract ChainLayer is PrrpChainRules {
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

    /// `arbBlockNumber()` of the built-in contract at `0x64`: Elysium's own block number. When
    /// the contract gives no 32-byte answer, which the chain itself never does, the read fails
    /// with `BlockReferenceUnavailable` and so does the call that carries it: block 0 is never
    /// made up, since an epoch started there would take its seed from no block of this chain.
    function _blockReference() internal view virtual override returns (uint256 blockReference) {
        bool read;
        assembly ("memory-safe") {
            mstore(0, shl(224, 0xa3b1b31d)) // arbBlockNumber()
            // The call is made before the size of its reply is read: the arguments of one
            // expression are evaluated from the last to the first.
            let answered := staticcall(gas(), 0x64, 0, 4, 0, 0x20)
            read := and(answered, eq(returndatasize(), 0x20))
            if read { blockReference := mload(0) }
        }
        if (!read) revert BlockReferenceUnavailable();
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

    // The mine's constants (ticket 214). Each is set from read-only simulations of complete mining
    // transactions against an Elysium endpoint, with the code and the storage of the mine and the
    // token supplied in the call: `docs/research/perp-expansion/launch/elysium-gas/README.md` is
    // the record, with every reply archived beside it. A simulation shows what the endpoint
    // computed, not what the sequencer will include. The mine measured has 64 primality rounds
    // and a 2,048-bit modulus, and every proof has both exponents at all 256 bits. The gas one
    // transaction may use on this chain, 32,000,000, is read from the chain's settings file
    // (`perp_services/chains/elysium-testnet.json`) by the script that holds these figures
    // against the measurements (`scripts/perp_simulate_elysium_mining.py`).
    // The figures quoted below are the initial interface-1 measurements, preserved in that
    // archive. The interface-2 review and the corrected measurements with collections from
    // distinct final epochs are recorded in `launch/elysium-gas-review-20261013.md` and
    // `launch/elysium-gas-distinct-epochs/`, under the same research directory. The old archive
    // is not evidence for recipient consent or for cold reads of a different epoch per collection.

    /// An item is started only if this much gas can be given to it. The dearest item, a proof
    /// under a root at the end of a path of 24 siblings with an open tip, needs 1,444,886 gas as
    /// a call; this is 14.2% above it. The dearest collection needs 118,659.
    function _miningItemMinGas() internal pure virtual override returns (uint256) {
        return 1_650_000;
    }

    /// An item is given no more than this: 28.0% above the dearest item's need.
    function _miningItemMaxGas() internal pure virtual override returns (uint256) {
        return 1_850_000;
    }

    /// The largest number for which a call whose every item uses the most gas of an item, with
    /// its reserve, its call data priced at its dearest and a start of an epoch carried, leaves
    /// a tenth of the gas one transaction may use unused: 28,628,875 gas of 32,000,000. Sixteen
    /// would not. Fifteen of the dearest proof with a start of an epoch, as measured, complete
    /// with a gas limit of 22,365,698.
    function _miningBatchMaxItems() internal pure virtual override returns (uint256) {
        return 15;
    }

    /// Kept back for each item not yet reported. Reporting one proof as not started and reading
    /// the next takes 6,276 gas at the longest path; this is more than three times that.
    function _miningBatchReserveGas() internal pure virtual override returns (uint256) {
        return 20_000;
    }

    /// The largest number of commitments in one `recordLeaves`. At this number the endpoint's
    /// own estimate for the call sent as a transaction is 1,120,356 gas, about 1,094 gas a
    /// commitment; were its 32,868 bytes of call data charged at the floor price Ethereum added
    /// in 2025, which that estimate does not show, it would be 1,329,390, 4.2% of what one
    /// transaction may use. Gas would allow far more. What holds the number down is the size of
    /// the transaction: the largest transaction the sequencer takes cannot be learned by reading
    /// the chain and has not been tested.
    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return 1_024;
    }

    /// The largest number of collections in one `mine`. The dearest permitted call, which
    /// carries a seed fix, this many collections that each create PRRP twice, a proof under a
    /// root at the end of 24 siblings and a commitment, completes with a gas limit of
    /// 20,215,345 gas, 63.2% of what one transaction may use. Each further collection adds about
    /// 66,000, so the number is held well below what a tenth of headroom alone would permit.
    function _mineMaxCollections() internal pure virtual override returns (uint256) {
        return 256;
    }

    /// A call hands on at most 63 of every 64 units of the gas left when it is made, less 1,000
    /// for the steps before the call and the call's own charge: the rule of Ethereum. The
    /// simulations of ticket 214 confirm it on Elysium: a call to an address already touched,
    /// asked to hand on everything with 49,978,671 gas left, handed on 49,197,387, which is one
    /// unit in every 64 held back and 368 more for the steps counted with it; the rule counts on
    /// 49,196,755.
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
