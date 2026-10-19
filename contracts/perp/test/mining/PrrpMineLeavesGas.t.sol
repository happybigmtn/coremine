// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {gasVm} from "./PrrpMineAdvanceGas.t.sol";
import {MineWithALeavesLimit} from "./PrrpMineCommitments.t.sol";

/// @notice The gas of `recordLeaves` at 1, 64 and 1,024 commitments and at the compiled limit,
/// printed with the gas per commitment beside the planning figure of annex
/// `decentralized-operation.md`, section 6.4: about 1,100 gas a commitment when the list is
/// long. Run with `-vv` to see the figures.
///
/// The compiled limit here is the one the test's chain layer declares, 4,096
/// (`MineWithALeavesLimit`). HyperEVM's layer leaves the constant not set until it is measured
/// on that chain, and what is measured here chooses nothing for it.
///
/// Each measured call is a transaction of its own (forge's `isolate` setting, on by default),
/// so a figure includes the 21,000 gas every transaction pays, the call data, the event and
/// the storage of a new root. The test checks that this is how it was run. Every commitment is
/// a hash, as a real one is, so that the call data costs what real call data costs. The local
/// node prices everything as Ethereum does at Cancun; nothing here is a measurement of HyperEVM
/// or Elysium.
///
/// The planning figure is not a limit the contract enforces. The test holds the long lists
/// under it, so that a change which makes a commitment dearer is noticed.
contract PrrpMineLeavesGasTest {
    event log_named_uint(string key, uint256 val);

    uint256 constant T0 = 1_000_000;
    uint256 constant LIMIT = 4096;
    uint256 constant PLANNED_PER_COMMITMENT = 1100;

    PrrpMine mine;

    function setUp() public {
        vm.chainId(31337);
        bytes memory modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        mine = new MineWithALeavesLimit(modulus, [uint256(1000), 1000, 1000, 41_666_666666666666666666, 3, 8, T0]);
        vm.roll(500);
        vm.warp(T0);
        mine.advance();
        miningVm.setBlockhash(500, keccak256("starting block of epoch 1"));
        vm.roll(501);
        mine.advance();
    }

    function testTheGasOfAListOfLeavesIsPrintedBesideThePlanningFigure() public {
        require(mine.maxLeaves() == LIMIT, "the compiled limit this test measures at");
        uint256[4] memory counts = [uint256(1), 64, 1024, LIMIT];
        uint256[4] memory used;
        for (uint256 i = 0; i < 4; i++) {
            used[i] = _record(_hashes(counts[i], i));
        }
        // A direct commitment, the alternative the planning figure is compared with.
        mine.recordCommitment(1, keccak256("a direct commitment"));
        uint256 direct = gasVm.lastFrameGas().gasTotalUsed;
        // A repeat of the longest list: no storage is written and the event is emitted again.
        uint256 repeat = _record(_hashes(LIMIT, 3));
        require(repeat == _record(_hashes(LIMIT, 3)), "run with forge's isolate setting on: one transaction a call");
        require(repeat < used[3] && repeat > 21_000, "a repeat pays for the list and not for a new root");

        emit log_named_uint("planning figure, gas for each commitment in a long list", PLANNED_PER_COMMITMENT);
        emit log_named_uint("recordCommitment, one direct commitment", direct);
        emit log_named_uint("recordLeaves, 1 commitment", used[0]);
        emit log_named_uint("recordLeaves, 64 commitments", used[1]);
        emit log_named_uint("  for each commitment", used[1] / 64);
        emit log_named_uint("recordLeaves, 1,024 commitments", used[2]);
        emit log_named_uint("  for each commitment", used[2] / 1024);
        emit log_named_uint("recordLeaves, 4,096 commitments (the compiled limit of this test's chain layer)", used[3]);
        emit log_named_uint("  for each commitment", used[3] / LIMIT);
        emit log_named_uint("  for each commitment added between 1,024 and 4,096", (used[3] - used[2]) / (LIMIT - 1024));
        emit log_named_uint("recordLeaves, the 4,096 again (root already recorded)", repeat);

        require(used[2] / 1024 <= PLANNED_PER_COMMITMENT, "at 1,024 a commitment costs more than its planning figure");
        require(used[3] / LIMIT <= PLANNED_PER_COMMITMENT, "at the limit a commitment costs more than its planning figure");
    }

    /// The gas of one `recordLeaves` for epoch 1.
    function _record(bytes32[] memory list) internal returns (uint256 used) {
        mine.recordLeaves(1, list);
        used = gasVm.lastFrameGas().gasTotalUsed;
    }

    /// `count` distinct hashes; another `salt` gives another list, so another root.
    function _hashes(uint256 count, uint256 salt) internal pure returns (bytes32[] memory list) {
        list = new bytes32[](count);
        for (uint256 i = 0; i < count; i++) {
            list[i] = keccak256(abi.encode(salt, i));
        }
    }
}
