// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

/// @notice Cheatcodes the mining tests need beyond `test/Vm.sol`: setting the hash the local node
/// returns for a block, going back to an earlier state of the local node, and reading the events
/// a call emitted and the storage slots it wrote. Same cheatcode address.
interface MiningVm {
    struct Log {
        bytes32[] topics;
        bytes data;
        address emitter;
    }

    function setBlockhash(uint256 blockNumber, bytes32 blockHash) external;
    /// The node's current block number and time. A test reads them here after `roll` and `warp`,
    /// because the compiler may reuse an earlier read of `block.number` or `block.timestamp`.
    function getBlockNumber() external view returns (uint256 height);
    function getBlockTimestamp() external view returns (uint256 timestamp);
    function snapshotState() external returns (uint256 snapshotId);
    function revertToState(uint256 snapshotId) external returns (bool success);
    function recordLogs() external;
    function getRecordedLogs() external returns (Log[] memory logs);
    function record() external;
    function accesses(address target) external returns (bytes32[] memory readSlots, bytes32[] memory writeSlots);
}

MiningVm constant miningVm = MiningVm(address(uint160(uint256(keccak256("hevm cheat code")))));
