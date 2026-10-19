// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";

/// @notice Properties of the mining epochs over arbitrary sequences of calls (specification,
/// Testing Decisions, "Properties that must hold", 3 and 5):
///
/// 3. no sequence of calls by any address changes `N`, `T`, `W`, `P`, `B`, `H`, `R` or `t0`;
/// 5. a seed is never fixed in its epoch's starting block, after the commitment deadline or after
///    the starting block's hash is gone; it is fixed at most once for an epoch, and the count of
///    seeded epochs rises by exactly one when it is; no repeated call changes either.
///
/// A sequence is 96 steps drawn from one fuzzed number. A step moves time, moves the block
/// number, sends `advance()` (which starts the next epoch or fixes the waiting seed), records a
/// commitment or a root for any epoch number (which run advance first), or sends the mine
/// arbitrary call data; every call comes from a different address. After each
/// step the test compares the mine with what it recorded before the step. The rules are restated
/// here from the specification's wording, with literal test values.
///
/// Short test values; the modulus is the test modulus, and nothing here validates the setup
/// assumption.
contract PrrpMinePropertiesTest {
    event log_named_uint(string key, uint256 val);

    uint256 constant T = 1000;
    uint256 constant W = 1000;
    uint256 constant P = 600;
    uint256 constant B = 41_666_666666666666666666;
    uint256 constant H = 3;
    uint256 constant R = 8;
    uint256 constant T0 = 1_000_000;
    uint256 constant STEPS = 96;

    PrrpMine mine;
    bytes modulus;
    bytes32 codeAtStart;

    // What the test saw after the previous step.
    uint256 knownEpochs;
    uint256 knownCount;
    mapping(uint256 number => bytes32) knownSeed;
    mapping(uint256 number => bytes32) knownStartRecord;

    // What the sequences reached, for the test that they reach anything.
    uint256 reachedSeeded;
    uint256 reachedVoid;
    uint256 reachedRepeats;
    uint256 reachedArbitrary;

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        mine = new PrrpMine(modulus, T, W, P, B, H, R, T0, bytes32(0));
        codeAtStart = address(mine).codehash;
        vm.roll(500);
        vm.warp(T0 - 100);
    }

    function testFuzzNoSequenceOfCallsChangesAFixedValueOrBreaksTheSeedRules(uint256 draw) public {
        _run(draw);
    }

    /// The property above says little unless the sequences get somewhere. Over twenty fixed draws
    /// they fix seeds, leave epochs void, repeat calls for seeded epochs and send arbitrary data.
    function testTheSequencesReachSeededEpochsVoidEpochsAndRepeatedCalls() public {
        uint256 start = miningVm.snapshotState();
        uint256 seeded;
        uint256 void_;
        uint256 repeats;
        uint256 arbitrary;
        for (uint256 draw = 1; draw <= 20; draw++) {
            _run(draw);
            seeded += reachedSeeded;
            void_ += reachedVoid;
            repeats += reachedRepeats;
            arbitrary += reachedArbitrary;
            miningVm.revertToState(start);
        }
        emit log_named_uint("seeds fixed", seeded);
        emit log_named_uint("void epochs", void_);
        emit log_named_uint("repeated calls for a seeded epoch", repeats);
        emit log_named_uint("arbitrary calls", arbitrary);
        require(seeded >= 20, "seeds were fixed");
        require(void_ >= 20, "epochs were left void");
        require(repeats >= 20, "calls were repeated for seeded epochs");
        require(arbitrary >= 20, "arbitrary call data was sent");
    }

    // ------------------------------------------------------------------ the sequence

    function _run(uint256 draw) internal {
        for (uint256 step = 0; step < STEPS; step++) {
            uint256 r = uint256(keccak256(abi.encode(draw, step)));
            uint256 kind = r % 16;
            uint256 amount = r >> 128;
            address caller = address(uint160(r >> 8));
            if (caller == address(vm)) caller = address(1);

            if (kind < 2) {
                vm.warp(miningVm.getBlockTimestamp() + amount % 200);
            } else if (kind == 2) {
                vm.warp(miningVm.getBlockTimestamp() + amount % 2500);
            } else if (kind < 6) {
                vm.roll(miningVm.getBlockNumber() + 1 + amount % 4);
            } else if (kind == 6) {
                vm.roll(miningVm.getBlockNumber() + amount % 300);
            } else if (kind < 10) {
                _advance(caller);
                // One starting block in six has a hash the node returns as zero.
                if (mine.latestEpoch() != knownEpochs) {
                    miningVm.setBlockhash(miningVm.getBlockNumber(), amount % 6 == 0 ? bytes32(0) : bytes32(r | 1));
                }
            } else if (kind < 13) {
                _advance(caller);
            } else if (kind == 13) {
                vm.prank(caller);
                (bool ok,) = address(mine).call(
                    abi.encodeCall(CoreMine.recordCommitment, (amount % (knownEpochs + 2), bytes32(r)))
                );
                ok;
            } else if (kind == 14) {
                vm.prank(caller);
                (bool ok,) =
                    address(mine).call(abi.encodeCall(CoreMine.recordRoot, (amount % (knownEpochs + 2), bytes32(r))));
                ok;
            } else {
                vm.prank(caller);
                (bool ok,) = address(mine).call(abi.encodePacked(bytes4(uint32(amount)), r, amount));
                ok;
                reachedArbitrary++;
            }
            _checkAgainstThePreviousStep();
        }
    }

    function _advance(address caller) internal {
        if (knownSeed[knownEpochs] != bytes32(0)) reachedRepeats++;
        vm.prank(caller);
        (bool ok,) = address(mine).call(abi.encodeCall(CoreMine.advance, ()));
        // Property 5: a repeated call for a seeded epoch succeeds. So does every other advance.
        require(ok, "advance succeeds whatever there is to do");
    }

    function _checkAgainstThePreviousStep() internal {
        // Property 3. The fixed values are compared with the literals the mine was built with.
        require(keccak256(mine.modulus()) == keccak256(modulus), "N changed");
        require(mine.squarings() == 1000, "T changed");
        require(mine.workWindow() == 1000, "W changed");
        require(mine.proofWindow() == 600, "P changed");
        require(mine.epochBudget() == 41_666_666666666666666666, "B changed");
        require(mine.eraLength() == 3, "H changed");
        require(mine.primalityRounds() == 8, "R changed");
        require(mine.earliestStart() == 1_000_000, "t0 changed");
        require(address(mine).codehash == codeAtStart, "the mine's code changed");

        uint256 epochs = mine.latestEpoch();
        require(epochs == knownEpochs || epochs == knownEpochs + 1, "at most one epoch starts in a step");

        uint256 seeded;
        uint256 newlySeeded;
        for (uint256 number = 1; number <= epochs; number++) {
            CoreMine.Epoch memory stored = mine.epoch(number);
            bytes32 startRecord = keccak256(
                abi.encode(
                    stored.startBlock,
                    stored.start,
                    stored.commitDeadline,
                    stored.proofDeadline,
                    stored.prevSeed,
                    stored.prevDigest
                )
            );
            if (number > knownEpochs) {
                _checkAStart(number, stored);
                knownStartRecord[number] = startRecord;
            } else {
                require(startRecord == knownStartRecord[number], "what the start stored changed");
            }

            if (knownSeed[number] != bytes32(0)) {
                require(stored.seed == knownSeed[number], "a fixed seed changed");
            } else if (stored.seed != bytes32(0)) {
                newlySeeded++;
                reachedSeeded++;
                require(number == epochs, "only the latest epoch can receive a seed");
                require(miningVm.getBlockNumber() > stored.startBlock, "seed fixed in the starting block");
                require(miningVm.getBlockNumber() - stored.startBlock <= 256, "seed fixed after the hash was gone");
                require(blockhash(stored.startBlock) != bytes32(0), "seed fixed from a zero block hash");
                require(miningVm.getBlockTimestamp() < stored.commitDeadline, "seed fixed at or after the commitment deadline");
                knownSeed[number] = stored.seed;
            }
            if (stored.seed != bytes32(0)) seeded++;
        }

        require(newlySeeded <= 1, "one seed at most in a step");
        require(newlySeeded + (epochs - knownEpochs) <= 1, "a start and a seed in one call");
        require(mine.seededCount() == knownCount + newlySeeded, "the count rises by one exactly when a seed is fixed");
        require(mine.seededCount() == seeded, "the count is the number of epochs with a seed");
        knownEpochs = epochs;
        knownCount = seeded;
    }

    /// The rule for starting, restated: epoch 1 from `t0`; a later epoch once the previous
    /// commitment deadline has passed, or at once if the previous epoch is void.
    function _checkAStart(uint256 number, CoreMine.Epoch memory stored) internal {
        require(stored.seed == bytes32(0), "a new epoch has no seed");
        require(stored.startBlock == miningVm.getBlockNumber() && stored.start == miningVm.getBlockTimestamp(), "start is here and now");
        require(stored.commitDeadline == miningVm.getBlockTimestamp() + 1000, "commitment deadline is start + W");
        require(stored.proofDeadline == miningVm.getBlockTimestamp() + 1600, "proof deadline is start + W + P");
        if (number == 1) {
            require(miningVm.getBlockTimestamp() >= 1_000_000, "epoch 1 started before t0");
            return;
        }
        CoreMine.Epoch memory previous = mine.epoch(number - 1);
        bool deadlinePassed = miningVm.getBlockTimestamp() >= previous.commitDeadline;
        bool hashGone = previous.seed == bytes32(0) && miningVm.getBlockNumber() - previous.startBlock > 256;
        if (hashGone && !deadlinePassed) reachedVoid++;
        if (previous.seed == bytes32(0) && deadlinePassed) reachedVoid++;
        require(deadlinePassed || hashGone, "an epoch started while the previous work window was open");
    }
}
