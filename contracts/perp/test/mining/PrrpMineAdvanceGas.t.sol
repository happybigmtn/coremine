// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";

/// @notice A cheatcode this test needs beyond `test/Vm.sol` and `MiningVm.sol`: the gas the last
/// call used. Same cheatcode address.
interface GasVm {
    struct Gas {
        uint64 gasLimit;
        uint64 gasTotalUsed;
        uint64 gasMemoryUsed;
        int64 gasRefunded;
        uint64 gasRemaining;
    }

    function lastFrameGas() external view returns (Gas memory gas);
}

GasVm constant gasVm = GasVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice The gas of the two steps of advance, printed beside the planning figures of annex
/// `decentralized-operation.md`, section 4.1: about 200,000 for a call that starts an epoch and
/// about 50,000 for one that fixes a seed, once an hour for the whole network. Run with `-vv` to
/// see the figures.
///
/// The mine is the HyperEVM build, on the local node. Each measured call is `advance()` sent as
/// a transaction of its own: forge runs every call a test makes that way (its `isolate` setting,
/// which is on by default), so a figure includes the 21,000 gas every transaction pays, the call
/// data, and storage that no earlier call has touched. The test checks that this is how it was
/// run. The local node prices storage as Ethereum does; nothing here is a measurement of
/// HyperEVM or Elysium, which later tickets take on those chains.
///
/// The planning figures are not limits the contract enforces. A start costs less than its
/// figure. A seed fix costs more than its figure, and the test holds it under twice the figure
/// so that a change which makes it dearer still is noticed.
contract PrrpMineAdvanceGasTest {
    event log_named_uint(string key, uint256 val);

    uint256 constant T0 = 1_000_000;
    uint256 constant PLANNED_START = 200_000;
    uint256 constant PLANNED_SEED = 50_000;

    PrrpMine mine;

    function setUp() public {
        vm.chainId(31337);
        bytes memory modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        mine = new PrrpMine(modulus, 1000, 1000, 1000, 41_666_666666666666666666, 3, 8, T0, bytes32(0));
        vm.roll(500);
        vm.warp(T0);
    }

    function testTheGasOfAStartAndOfASeedFixIsPrintedBesideThePlanningFigures() public {
        // Epoch 1: the first start and the first seed the mine ever stores.
        uint256 firstStart = _advance(CoreMine.Step.StartEpoch);
        miningVm.setBlockhash(500, keccak256("starting block of epoch 1"));
        vm.roll(501);
        uint256 firstSeed = _advance(CoreMine.Step.FixSeed);

        // Epoch 2, started at the commitment deadline of epoch 1: what every later hour costs.
        vm.warp(T0 + 1000);
        vm.roll(900);
        uint256 laterStart = _advance(CoreMine.Step.StartEpoch);
        miningVm.setBlockhash(900, keccak256("starting block of epoch 2"));
        vm.roll(901);
        uint256 laterSeed = _advance(CoreMine.Step.FixSeed);

        // A call that finds nothing to do, twice: the second costs what the first did only if
        // each was a transaction of its own.
        vm.roll(902);
        uint256 nothing = _advance(CoreMine.Step.Nothing);
        uint256 nothingAgain = _advance(CoreMine.Step.Nothing);
        require(nothing == nothingAgain && nothing > 21_000, "run with forge's isolate setting on: one transaction a call");

        emit log_named_uint("planning figure, a transaction that starts an epoch", PLANNED_START);
        emit log_named_uint("advance() that starts epoch 1", firstStart);
        emit log_named_uint("advance() that starts a later epoch", laterStart);
        emit log_named_uint("planning figure, a transaction that fixes a seed", PLANNED_SEED);
        emit log_named_uint("advance() that fixes the seed of epoch 1", firstSeed);
        emit log_named_uint("advance() that fixes the seed of a later epoch", laterSeed);
        emit log_named_uint("advance() with nothing to do", nothing);

        require(firstStart <= PLANNED_START && laterStart <= PLANNED_START, "a start costs more than its planning figure");
        require(firstSeed > PLANNED_SEED && laterSeed > PLANNED_SEED, "a seed fix is within its planning figure: say so above");
        require(laterSeed <= 2 * PLANNED_SEED, "a later seed fix costs more than twice its planning figure");
        require(firstSeed <= 3 * PLANNED_SEED, "the first seed fix costs more than three times its planning figure");
    }

    /// The gas of one `advance()`, which must do `expected`.
    function _advance(CoreMine.Step expected) internal returns (uint256 used) {
        CoreMine.Step done = mine.advance();
        used = gasVm.lastFrameGas().gasTotalUsed;
        require(done == expected, "advance did something else");
    }
}
