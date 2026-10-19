// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {eraVm} from "./PrrpMineEras.t.sol";

/// @notice Properties of eras and stored budgets over arbitrary sequences of calls
/// (specification, Testing Decisions, "Properties that must hold", 3, 5 and 6):
///
/// 3. no sequence of calls by any address changes `B` or `H`, or any other fixed value;
/// 5. the count of seeded epochs rises by exactly one when a seed is fixed, and no repeated call
///    changes it, so no repeated call moves the era;
/// 6. an era advances only on epochs whose seed was fixed; epochs assigned to the seventy-seventh
///    era or a later one have a budget of zero; a stored budget never changes.
///
/// A sequence is 96 steps drawn from one fuzzed number. A step moves time, moves the block
/// number, sends `advance()` (which starts the next epoch or fixes the waiting seed), records a
/// commitment or a root (which run advance first), or sends the mine arbitrary call data; every call comes from a
/// different address. After each step the test compares the mine with its own record.
///
/// The test keeps its record by counting: it watches seeds appear and steps through the eras one
/// seeded epoch at a time, with no division and no shift. The budget it expects for an era is
/// the row of that era in the published table (`docs/specs/prrp-emission-vectors/vectors.json`,
/// `eras`), and zero past the table's end. The era is one seeded epoch long, so that a sequence
/// passes many halvings.
///
/// Short test values; the modulus is the test modulus, and nothing here validates the setup
/// assumption.
contract PrrpMineErasPropertiesTest {
    event log_named_uint(string key, uint256 val);

    uint256 constant T = 1000;
    uint256 constant W = 1000;
    uint256 constant P = 600;
    uint256 constant B = 41_666_666666666666666666;
    uint256 constant H = 1;
    uint256 constant R = 8;
    uint256 constant T0 = 1_000_000;
    uint256 constant STEPS = 96;

    PrrpMine mine;
    bytes modulus;
    bytes32 codeAtStart;
    uint256[] table;

    // The test's own record after the previous step.
    uint256 knownEpochs;
    uint256 knownEra; // the era of the most recently seeded epoch; 1 before any
    bool anySeeded;
    mapping(uint256 number => bool) knownHasSeed;
    mapping(uint256 number => uint256) knownBudget;

    // What the sequences reached, for the test that they reach anything.
    uint256 reachedHalvings;
    uint256 reachedVoid;
    uint256 reachedZeroBudgets;
    uint256 reachedEnd;

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        string memory vectors = vm.readFile("../../docs/specs/prrp-emission-vectors/vectors.json");
        for (uint256 row = 0; row < 76; row++) {
            table.push(vm.parseJsonUint(vectors, string.concat(".eras[", eraVm.toString(row), "].budget")));
        }
        require(table[0] == B && table[75] == 1, "the published table: B first, one base unit last");
        mine = new PrrpMine(modulus, T, W, P, B, H, R, T0, bytes32(0));
        codeAtStart = address(mine).codehash;
        knownEra = 1;
        vm.roll(500);
        vm.warp(T0);
    }

    function testFuzzNoSequenceOfCallsChangesBOrHOrAStoredBudgetOrMovesTheEraWithoutASeed(uint256 draw) public {
        _run(draw);
    }

    /// The same sequences from seventy-four seeded epochs on, so that they cross the end of emission.
    /// The count is written into the mine, as in `PrrpMineErasTest`; everything after it is calls.
    function testFuzzTheSamePropertiesHoldAcrossTheEndOfEmission(uint256 draw) public {
        _beginAtSeventyFourSeededEpochs();
        _run(draw);
    }

    /// The properties above say little unless the sequences get somewhere.
    function testTheSequencesReachHalvingsVoidEpochsAndTheEndOfEmission() public {
        uint256 start = miningVm.snapshotState();
        uint256 halvings;
        uint256 void_;
        for (uint256 draw = 1; draw <= 8; draw++) {
            _run(draw);
            halvings += reachedHalvings;
            void_ += reachedVoid;
            miningVm.revertToState(start);
        }
        _beginAtSeventyFourSeededEpochs();
        start = miningVm.snapshotState();
        uint256 zeroBudgets;
        uint256 ends;
        for (uint256 draw = 1; draw <= 8; draw++) {
            _run(draw);
            zeroBudgets += reachedZeroBudgets;
            ends += reachedEnd;
            miningVm.revertToState(start);
        }
        emit log_named_uint("halvings", halvings);
        emit log_named_uint("void epochs", void_);
        emit log_named_uint("epochs started with a budget of zero", zeroBudgets);
        emit log_named_uint("sequences that passed the end of emission", ends);
        require(halvings >= 24, "eras advanced");
        require(void_ >= 24, "epochs were left void");
        require(zeroBudgets >= 24, "epochs of the seventy-seventh era and later were started");
        require(ends >= 6, "sequences passed the end of emission");
    }

    // ------------------------------------------------------------------ the sequence

    function _beginAtSeventyFourSeededEpochs() internal {
        miningVm.record();
        mine.seededCount();
        (bytes32[] memory read,) = miningVm.accesses(address(mine));
        require(read.length == 1, "the count is one storage slot");
        eraVm.store(address(mine), read[0], bytes32(uint256(74)));
        require(mine.seededCount() == 74 && mine.currentEra() == 74, "seventy-four seeded epochs");
        knownEra = 74;
        anySeeded = true;
    }

    function _run(uint256 draw) internal {
        bool ended;
        for (uint256 step = 0; step < STEPS; step++) {
            uint256 r = uint256(keccak256(abi.encode(draw, step)));
            uint256 kind = r % 16;
            uint256 amount = r >> 128;
            address caller = address(uint160(r >> 8));
            if (caller == address(vm)) caller = address(1);

            if (kind == 0) {
                vm.warp(miningVm.getBlockTimestamp() + amount % 200);
            } else if (kind < 4) {
                vm.warp(miningVm.getBlockTimestamp() + 1000 + amount % 1500);
            } else if (kind == 4) {
                vm.roll(miningVm.getBlockNumber() + 1 + amount % 4);
            } else if (kind == 5) {
                vm.roll(miningVm.getBlockNumber() + amount % 300);
            } else if (kind < 10) {
                vm.prank(caller);
                (bool ok,) = address(mine).call(abi.encodeCall(CoreMine.advance, ()));
                require(ok, "advance succeeds whatever there is to do");
                if (mine.latestEpoch() != knownEpochs) {
                    // One starting block in six has a hash the node returns as zero.
                    miningVm.setBlockhash(miningVm.getBlockNumber(), amount % 6 == 0 ? bytes32(0) : bytes32(r | 1));
                    vm.roll(miningVm.getBlockNumber() + 1);
                }
            } else if (kind < 13) {
                // Advance again: it fixes the waiting seed, starts the next epoch, or, as often as
                // not, finds nothing to do.
                vm.roll(miningVm.getBlockNumber() + amount % 2);
                vm.prank(caller);
                (bool ok,) = address(mine).call(abi.encodeCall(CoreMine.advance, ()));
                require(ok, "advance succeeds whatever there is to do");
            } else if (kind == 13) {
                vm.prank(caller);
                (bool ok,) = address(mine).call(abi.encodeCall(CoreMine.recordCommitment, (knownEpochs, bytes32(r))));
                ok;
            } else if (kind == 14) {
                vm.prank(caller);
                (bool ok,) = address(mine).call(abi.encodeCall(CoreMine.recordRoot, (knownEpochs, bytes32(r))));
                ok;
            } else {
                vm.prank(caller);
                (bool ok,) = address(mine).call(abi.encodePacked(bytes4(uint32(amount)), r, amount));
                ok;
            }
            _checkAgainstTheRecord();
            if (!ended && mine.emissionEnded()) {
                ended = true;
                reachedEnd++;
            }
        }
    }

    function _checkAgainstTheRecord() internal {
        // Property 3, with the literals the mine was built with.
        require(mine.epochBudget() == 41_666_666666666666666666, "B changed");
        require(mine.eraLength() == 1, "H changed");
        require(mine.LAST_ERA() == 76, "the last era changed");
        require(keccak256(mine.modulus()) == keccak256(modulus), "N changed");
        require(mine.squarings() == 1000 && mine.workWindow() == 1000 && mine.proofWindow() == 600, "T, W or P changed");
        require(mine.primalityRounds() == 8 && mine.earliestStart() == 1_000_000, "R or t0 changed");
        require(address(mine).codehash == codeAtStart, "the mine's code changed");

        uint256 epochs = mine.latestEpoch();
        require(epochs == knownEpochs || epochs == knownEpochs + 1, "at most one epoch starts in a step");
        // With an era of one seeded epoch the count of seeded epochs is the era of the last one.
        uint256 countBefore = anySeeded ? knownEra : 0;

        if (epochs > knownEpochs) {
            // The era of the place the new epoch would take: the first era before any seed,
            // otherwise the one after the era of the last seeded epoch, eras being one epoch long.
            uint256 era = anySeeded ? knownEra + 1 : 1;
            uint256 expected = era <= 76 ? table[era - 1] : 0;
            uint256 stored = mine.epoch(epochs).budget;
            require(stored == expected, "the budget stored at the start is the published one of the era");
            if (era > 76) {
                require(stored == 0, "an epoch of the seventy-seventh era or later has a budget");
                reachedZeroBudgets++;
            }
            if (knownEpochs != 0 && !knownHasSeed[knownEpochs]) reachedVoid++;
            knownBudget[epochs] = stored;
        }

        // Property 6: only a new seed moves the era, and by one seeded epoch.
        uint256 newlySeeded;
        for (uint256 number = 1; number <= epochs; number++) {
            CoreMine.Epoch memory stored = mine.epoch(number);
            require(stored.budget == knownBudget[number], "a stored budget changed");
            if (!knownHasSeed[number] && stored.seed != bytes32(0)) {
                knownHasSeed[number] = true;
                newlySeeded++;
            }
        }
        require(newlySeeded <= 1, "one seed at most in a step");
        if (newlySeeded == 1) {
            if (anySeeded) {
                knownEra++;
                reachedHalvings++;
            }
            anySeeded = true;
        }
        knownEpochs = epochs;

        require(mine.currentEra() == knownEra, "the era read is the era of the most recently seeded epoch");
        require(mine.seededCount() == countBefore + newlySeeded, "the count rose without a new seed, or not by one");
        // After the seventy-sixth era: the last seeded epoch is of era 76 or later.
        require(mine.emissionEnded() == (anySeeded && knownEra >= 76), "the report that emission has ended");
    }
}
