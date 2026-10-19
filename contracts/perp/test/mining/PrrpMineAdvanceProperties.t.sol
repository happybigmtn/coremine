// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {MineOnALayerTheTestSets} from "./AdvanceMine.sol";

/// @notice Properties of advance over arbitrary sequences of every state-changing entry point the
/// mine has (`advance`, `recordCommitment`, `recordRoot`), with arbitrary callers, times and
/// block references (specification annex `token-and-mining.md`, section 3.2, and annex
/// `decentralized-operation.md`, section 4.1):
///
/// - advance never does two things in one call: a call starts one epoch, or fixes one seed, or
///   does neither;
/// - no epoch starts before the earliest start time;
/// - no seed is fixed in the epoch's starting block;
/// - no call of any entry point starts epoch `n + 1` while epoch `n` has a seed and its
///   commitment deadline has not passed, which is what limits emission to one epoch a work
///   window: two epochs with a seed never start less than `W` apart;
/// - no seed is fixed at or after the commitment deadline, after the starting block's hash is
///   gone, or from a hash the chain layer did not give;
/// - `advance()` never fails, and `latest()` says beforehand what it will do;
/// - a call that fails changes nothing: the start or the seed fix it carried is undone.
///
/// The mine is built over a chain layer the test sets. A sequence is 96 steps drawn from one
/// fuzzed number. A step moves time, moves the layer's block reference, changes how the layer
/// answers for a block's hash (a hash, a failed read, an empty reply, a reply of five bytes), or
/// calls the mine from another address: `advance()`, a commitment or a root for any epoch number,
/// or arbitrary call data. After each step the test compares the mine with what it recorded
/// before the step. The rules are restated here from the specification's wording, with literal
/// test values.
///
/// Short test values; the modulus is the test modulus, and nothing here validates the setup
/// assumption.
contract PrrpMineAdvancePropertiesTest {
    event log_named_uint(string key, uint256 val);

    uint256 constant T0 = 1_000_000;
    uint256 constant STEPS = 96;
    uint256 constant FIRST_REFERENCE = 7_000_000_000;

    bytes32 constant EPOCH_STARTED = keccak256("EpochStarted(uint256,uint256,uint256,uint256,uint256)");
    bytes32 constant SEED_FIXED = keccak256("SeedFixed(uint256,bytes32)");
    bytes32 constant ADVANCE_SKIPPED = keccak256("AdvanceSkipped(uint8)");

    MineOnALayerTheTestSets mine;

    // The layer as the test set it.
    uint256 layerReference = FIRST_REFERENCE;
    MineOnALayerTheTestSets.Reply layerReply;
    mapping(uint256 blockReference => bytes32) layerHash;

    // What the test saw after the previous step.
    uint256 knownEpochs;
    uint256 knownCount;
    uint256 lastSeededStart;
    bool anySeeded;
    mapping(uint256 number => bytes32) knownSeed;
    mapping(uint256 number => bytes32) knownStartRecord;

    // What the sequences reached, for the test that they reach anything.
    uint256 reachedStarts;
    uint256 reachedSeeded;
    uint256 reachedVoid;
    uint256 reachedSkips;
    uint256 reachedUndone;
    uint256 reachedCarried;

    function setUp() public {
        vm.chainId(31337);
        bytes memory modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        // T, W, P, B, H, R, t0
        uint256[7] memory values = [uint256(1000), 1000, 600, 41_666_666666666666666666, 3, 8, T0];
        mine = new MineOnALayerTheTestSets(modulus, values);
        mine.setLayerReference(FIRST_REFERENCE);
        vm.roll(500);
        vm.warp(T0 - 100);
    }

    function testFuzzNoSequenceOfCallsBreaksTheRulesOfAdvance(uint256 draw) public {
        _run(draw);
    }

    /// The property above says little unless the sequences get somewhere. Over twenty fixed draws
    /// they start epochs, fix seeds, leave epochs void, skip unusable hashes, and send calls that
    /// are refused while a start or a seed fix is due, and calls that succeed and carry one.
    function testTheSequencesReachStartsSeedsVoidEpochsSkipsAndRefusedCalls() public {
        uint256 start = miningVm.snapshotState();
        uint256[6] memory reached;
        for (uint256 draw = 1; draw <= 20; draw++) {
            _run(draw);
            reached[0] += reachedStarts;
            reached[1] += reachedSeeded;
            reached[2] += reachedVoid;
            reached[3] += reachedSkips;
            reached[4] += reachedUndone;
            reached[5] += reachedCarried;
            miningVm.revertToState(start);
        }
        emit log_named_uint("epochs started", reached[0]);
        emit log_named_uint("seeds fixed", reached[1]);
        emit log_named_uint("void epochs", reached[2]);
        emit log_named_uint("advances skipped for an unusable hash", reached[3]);
        emit log_named_uint("refused calls that carried a start or a seed fix", reached[4]);
        emit log_named_uint("commitments and roots that fixed the seed and recorded", reached[5]);
        require(reached[0] >= 60, "epochs were started");
        require(reached[1] >= 20, "seeds were fixed");
        require(reached[2] >= 20, "epochs were left void");
        require(reached[3] >= 20, "unusable hashes were skipped");
        require(reached[4] >= 20, "refused calls carried an advance");
        require(reached[5] >= 5, "single-item calls carried a seed fix that stood");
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
            } else if (kind < 5) {
                _setReference(layerReference + 1 + amount % 4);
            } else if (kind == 5) {
                _setReference(layerReference + amount % 300);
            } else if (kind == 6) {
                // The layer answers with a hash three times in four.
                layerReply = MineOnALayerTheTestSets.Reply(amount % 8 < 5 ? 0 : amount % 4);
                mine.setLayerReply(layerReply);
            } else if (kind < 11) {
                _call(caller, abi.encodeCall(CoreMine.advance, ()), true, r);
            } else if (kind < 13) {
                // The latest epoch as often as not, otherwise any epoch number.
                uint256 number = amount % 2 == 0 ? knownEpochs : amount % (knownEpochs + 3);
                _call(caller, abi.encodeCall(CoreMine.recordCommitment, (number, bytes32(r))), false, r);
            } else if (kind < 15) {
                uint256 number = amount % 2 == 0 ? knownEpochs : amount % (knownEpochs + 3);
                _call(caller, abi.encodeCall(CoreMine.recordRoot, (number, bytes32(r))), false, r);
            } else {
                _call(caller, abi.encodePacked(bytes4(uint32(amount)), r, amount), false, r);
            }
        }
    }

    function _setReference(uint256 blockReference) internal {
        layerReference = blockReference;
        mine.setLayerReference(blockReference);
    }

    /// One call of the mine, and every check on what it did.
    function _call(address caller, bytes memory data, bool isAdvance, uint256 r) internal {
        (,,,,,, CoreMine.Step due) = mine.latest();
        bytes32 before = _everythingStored();

        miningVm.recordLogs();
        vm.prank(caller);
        (bool ok, bytes memory answer) = address(mine).call(data);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        if (isAdvance) {
            require(ok, "advance() failed");
            require(abi.decode(answer, (CoreMine.Step)) == due, "advance() did not do what latest() said it would");
        }
        if (!ok) {
            require(_everythingStored() == before, "a call that failed changed something");
            if (due != CoreMine.Step.Nothing) reachedUndone++;
            return;
        }

        // What a call that succeeded announced: one start, or one seed, or one skip, or none.
        uint256 starts;
        uint256 seeds;
        uint256 skips;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].topics[0] == EPOCH_STARTED) starts++;
            if (logs[i].topics[0] == SEED_FIXED) seeds++;
            if (logs[i].topics[0] == ADVANCE_SKIPPED) skips++;
        }
        require(starts + seeds + skips <= 1, "advance did two things in one call");
        require(starts == (due == CoreMine.Step.StartEpoch ? 1 : 0), "a start that latest() did not report as due");
        require(seeds == (due == CoreMine.Step.FixSeed ? 1 : 0), "a seed fix that latest() did not report as due");
        if (skips == 1) {
            require(layerReply != MineOnALayerTheTestSets.Reply.Hash || layerHash[_latestStartBlock()] == bytes32(0), "a skip though the hash was usable");
            reachedSkips++;
        }
        if (seeds == 1 && !isAdvance) reachedCarried++;

        _checkAgainstThePreviousStep(starts, seeds);

        // The hash the layer will give for a new starting block: zero for one in six.
        if (starts == 1) {
            bytes32 blockHash = (r >> 64) % 6 == 0 ? bytes32(0) : bytes32(r | 1);
            layerHash[layerReference] = blockHash;
            mine.setLayerHash(layerReference, blockHash);
        }
    }

    function _latestStartBlock() internal view returns (uint256) {
        return mine.epoch(mine.latestEpoch()).startBlock;
    }

    function _checkAgainstThePreviousStep(uint256 starts, uint256 seeds) internal {
        uint256 epochs = mine.latestEpoch();
        require(epochs == knownEpochs + starts, "the number of epochs and the starts announced disagree");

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
                    stored.prevDigest,
                    stored.budget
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
                require(layerReference > stored.startBlock, "seed fixed in the starting block");
                require(layerReference - stored.startBlock <= 256, "seed fixed after the hash was gone");
                require(miningVm.getBlockTimestamp() < stored.commitDeadline, "seed fixed at or after the commitment deadline");
                require(layerReply == MineOnALayerTheTestSets.Reply.Hash, "seed fixed though the layer gave no hash");
                require(layerHash[stored.startBlock] != bytes32(0), "seed fixed from a zero block hash");
                // One epoch a work window: the previous epoch with a seed started at least W earlier.
                if (anySeeded) require(stored.start >= lastSeededStart + 1000, "two seeded epochs less than W apart");
                anySeeded = true;
                lastSeededStart = stored.start;
                knownSeed[number] = stored.seed;
            }
            if (stored.seed != bytes32(0)) seeded++;
        }

        require(newlySeeded == seeds, "the seeds stored and the seeds announced disagree");
        require(newlySeeded + (epochs - knownEpochs) <= 1, "a start and a seed in one call");
        require(mine.seededCount() == knownCount + newlySeeded, "the count rises by one exactly when a seed is fixed");
        require(mine.seededCount() == seeded, "the count is the number of epochs with a seed");
        knownEpochs = epochs;
        knownCount = seeded;
    }

    /// The rule for starting, restated: epoch 1 from `t0`; a later epoch once the previous
    /// commitment deadline has passed, or at once if the previous epoch is void.
    function _checkAStart(uint256 number, CoreMine.Epoch memory stored) internal {
        reachedStarts++;
        uint256 time = miningVm.getBlockTimestamp();
        require(stored.seed == bytes32(0), "a new epoch has no seed");
        require(stored.startBlock == layerReference && stored.start == time, "start is here and now");
        require(stored.commitDeadline == time + 1000, "commitment deadline is start + W");
        require(stored.proofDeadline == time + 1600, "proof deadline is start + W + P");
        require(time >= 1_000_000, "an epoch started before t0");
        if (number == 1) return;

        CoreMine.Epoch memory previous = mine.epoch(number - 1);
        bool deadlinePassed = time >= previous.commitDeadline;
        if (previous.seed != bytes32(0)) {
            require(deadlinePassed, "an epoch started while the previous one had a seed and its work window was open");
            return;
        }
        bool hashGone = layerReference - previous.startBlock > 256;
        require(deadlinePassed || hashGone, "an epoch started while the previous seed could still be fixed");
        reachedVoid++;
    }

    /// A fingerprint of everything the mine stores for its epochs, and of its counts.
    function _everythingStored() internal view returns (bytes32 fingerprint) {
        uint256 epochs = mine.latestEpoch();
        fingerprint = keccak256(abi.encode(epochs, mine.seededCount(), mine.currentEra()));
        for (uint256 number = 1; number <= epochs + 1; number++) {
            fingerprint = keccak256(abi.encode(fingerprint, mine.epoch(number), mine.stateOf(number)));
        }
    }
}
