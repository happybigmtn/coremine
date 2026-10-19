// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

/// @notice How a chain layer treats a chain number.
enum ChainKind {
    Unlisted,
    Local,
    Public
}

/// @notice What every chain's `PrrpChainLayer` answers, and the construction checks that are the
/// same on every chain (specification annex `deployment-and-gates.md`, sections 4.1 and 4.4;
/// annex `decentralized-operation.md`, sections 10.1 and 11).
///
/// This file names the questions; it holds no chain's answer. Each chain's directory beside this
/// one defines `PrrpChainLayer`, which answers them for that chain, and the build picks one
/// directory through the import path `prrp-chain/`. A core contract inherits `PrrpChainLayer` and
/// never this contract directly.
///
/// A chain number cannot prove anyone's authorization and a private chain can use any number: the
/// deployment check prevents mistakes, not impersonation.
abstract contract PrrpChainRules {
    error ChainNotListed(uint256 chainNumber);
    error ConfigurationNotApproved(uint256 chainNumber, bytes32 offered);
    /// A contract was deployed on a public chain number while a constant it uses is not set.
    error ChainConstantNotSet(uint256 chainNumber, bytes32 name);
    /// The chain gave no reference number for the executing block.
    error BlockReferenceUnavailable();

    /// @notice The value of a chain constant that has not been measured yet. No measured gas
    /// amount or count is zero, so zero marks "not set".
    uint256 internal constant NOT_SET = 0;

    // ------------------------------------------------------------------ what a chain answers

    /// @notice The layer's list of permitted chain numbers.
    function _chainKind(uint256 chainNumber) internal pure virtual returns (ChainKind);

    /// @notice The fingerprint of the constructor values approved on a public chain number for
    /// the contract of that name, for example `"PrrpMine"`. Zero means nothing is approved yet,
    /// and a public chain then refuses every deployment of that contract.
    function _approvedConfiguration(bytes32 contractName) internal pure virtual returns (bytes32);

    /// @notice The reference number of the executing block.
    function _blockReference() internal view virtual returns (uint256);

    /// @notice The hash of an earlier block by its reference number; zero when it cannot be read,
    /// which includes every block more than `READABLE_BLOCK_HASHES` back (a constant that each
    /// chain's layer declares).
    function _blockHashAt(uint256 blockReference) internal view virtual returns (bytes32);

    /// @notice The mine's constants: the least and the most gas given to one mining item, the
    /// largest number of items in one mining batch, the gas a mining batch keeps back for each
    /// item it has still to report, the largest number of leaves in one `recordLeaves`, and the
    /// largest number of collections in one `mine`.
    function _miningItemMinGas() internal pure virtual returns (uint256);
    function _miningItemMaxGas() internal pure virtual returns (uint256);
    function _miningBatchMaxItems() internal pure virtual returns (uint256);
    function _miningBatchReserveGas() internal pure virtual returns (uint256);
    function _recordLeavesMaxLeaves() internal pure virtual returns (uint256);
    function _mineMaxCollections() internal pure virtual returns (uint256);

    /// @notice The chain's rule for the gas a call hands on: the most that a call made with
    /// `gasLeft` gas remaining is certain to hand on to the contract it calls, after the chain
    /// has held back its share and charged for the call itself. A contract that gives a call a
    /// counted amount of gas asks for no more than this, since asking for more hands on less
    /// than was asked for and says nothing.
    function _callGasHandedOn(uint256 gasLeft) internal pure virtual returns (uint256);

    /// @notice The exchange's constants: the gas escrow of a position, in the gas token's base
    /// units; the least and the most gas given to one batch element; the largest number of
    /// elements in one batch, and of collection items among them; the gas a batch keeps back
    /// for each element it has still to report, which must also cover the end of the batch;
    /// the largest number of positions in one liquidation and of claim records in one
    /// collection call; the gas a close of several positions requires before it changes
    /// anything, as a base amount and an amount for each listed position; the largest number
    /// of positions in one close; and the most entries one page of a list view of the family
    /// returns, which custody and ledger, the settlement contract and FUN staking each compile in.
    function _gasEscrow() internal pure virtual returns (uint256);
    function _batchElementMinGas() internal pure virtual returns (uint256);
    function _batchElementMaxGas() internal pure virtual returns (uint256);
    function _batchMaxElements() internal pure virtual returns (uint256);
    function _batchMaxCollectionItems() internal pure virtual returns (uint256);
    function _batchReserveGas() internal pure virtual returns (uint256);
    function _liquidationMaxPositions() internal pure virtual returns (uint256);
    function _collectionMaxClaimRecords() internal pure virtual returns (uint256);
    function _closeBaseGas() internal pure virtual returns (uint256);
    function _closePositionGas() internal pure virtual returns (uint256);
    function _closeMaxPositions() internal pure virtual returns (uint256);
    function _listPageEntries() internal pure virtual returns (uint256);

    // ------------------------------------------------------------------ construction checks

    /// @notice Call first in a constructor. On a listed local chain number any values pass; on a
    /// listed public chain number only the approved configuration passes; on every other chain
    /// number the constructor refuses.
    /// @param offered Fingerprint of the complete set of constructor values. For a value that is
    /// another contract, fingerprint its code hash and not only its address, so that a contract
    /// which merely offers the same functions does not match.
    /// @param approved The approved fingerprint for the chain being deployed on. Zero means
    /// nothing is approved yet, and a public chain then refuses every deployment.
    function _requireApprovedDeployment(bytes32 offered, bytes32 approved) internal view {
        ChainKind kind = _chainKind(block.chainid);
        if (kind == ChainKind.Local) return;
        if (kind == ChainKind.Unlisted) revert ChainNotListed(block.chainid);
        if (approved == bytes32(0) || offered != approved) revert ConfigurationNotApproved(block.chainid, offered);
    }

    /// @notice Refuse a deployment on a public chain number while a constant the contract uses
    /// is not set. A contract calls this in its constructor for the constants it uses itself and
    /// for no others, so that a release is never held up by a constant it does not use. On a
    /// local chain number nothing is required.
    function _requireChainConstant(bytes32 name, uint256 value) internal view {
        if (value == NOT_SET && _chainKind(block.chainid) == ChainKind.Public) {
            revert ChainConstantNotSet(block.chainid, name);
        }
    }

    /// @notice The mine's own six constants, checked together by the mine's constructor.
    function _requireMiningConstants() internal view {
        _requireChainConstant("mining item minimum gas", _miningItemMinGas());
        _requireChainConstant("mining item maximum gas", _miningItemMaxGas());
        _requireChainConstant("mining batch maximum items", _miningBatchMaxItems());
        _requireChainConstant("mining batch reserve gas", _miningBatchReserveGas());
        _requireChainConstant("recordLeaves maximum leaves", _recordLeavesMaxLeaves());
        _requireChainConstant("mine maximum collections", _mineMaxCollections());
    }
}
