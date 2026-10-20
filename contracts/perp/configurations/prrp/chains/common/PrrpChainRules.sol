// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

/// @notice What every PRRP chain layer answers beyond the kit's `ChainRules`: the constants of
/// PRRP's exchange (specification annex `deployment-and-gates.md`, sections 4.1 and 4.4; annex
/// `decentralized-operation.md`, sections 10.1 and 11). Coremine's mine and token use none of
/// them; PRRP's exchange contracts, built over the same layer, do.
///
/// It declares only these questions; a PRRP layer inherits the kit's answers through `OrdinaryEvm`
/// (itself a `ChainRules`) beside it, so that every chain answer has one path to the core contracts.
abstract contract PrrpChainRules {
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
}
