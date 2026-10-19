// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {HostileChain} from "./HostileChain.sol";

/// @notice The hostile-chain case of a halt: the chain stops while an epoch's commitment deadline
/// passes and the next epoch's start falls due, and its next block comes a day later. During
/// the halt the hash of the last block is public. The epoch that starts in the first block after
/// the halt takes its seed from the hash of that block itself, which did not exist during the
/// halt, so nothing computed during the halt is usable (specification annex
/// `decentralized-operation.md`, section 4.1).
///
/// Each expected seed is a constant computed with the reference model, `perp_reference.mining`,
/// and the comment beside it names the call; none is computed here the way the mine computes it.
///
/// THE TESTS OF THIS CONTRACT ARE ALSO RUN AGAINST TWO DELIBERATELY BROKEN BUILDS OF THE MINE,
/// one that takes the seed from the block before the start and one that fixes the seed in the
/// starting block, and must fail on each: `scripts/perp_hostile_chain_broken_builds.py`, with the
/// two faults as patches under `test/mining/broken-builds/`. So that a broken build fails a test
/// on what the test states and not on the way to it, the two epochs before the halt are brought
/// about in a way that gives the published seeds on those builds too, and in each test the
/// statement that holds on any chain of seeds comes before the comparison with a constant.
///
/// See `HostileChain.sol` for what these cases do not show.
contract PrrpMineHaltSeedTest is HostileChain {
    /// The halt: the last block before it is dated 100 seconds into the work window of epoch 2,
    /// and the next block 86,400 seconds later.
    uint256 constant LAST_BEFORE_HALT = START_TWO + 100;
    uint256 constant FIRST_AFTER_HALT = LAST_BEFORE_HALT + 86_400;

    bytes32 constant HASH_X = 0xc1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1;
    bytes32 constant HASH_Y = 0xc2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2c2;
    /// Two hashes for the block before a start: the block whose hash is public during the halt.
    bytes32 constant BEFORE_P = 0xd1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1;
    bytes32 constant BEFORE_Q = 0xd2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2;

    // Reference model, with `two = initial_digest(mine, 2)`, the digest of an epoch 2 in which
    // nothing was recorded: `seed(mine, 3, SEED_TWO, two, HASH_X)` and the same with `HASH_Y`.
    bytes32 constant SEED_THREE_X = 0xb9e0d575d6d2ab3df2f0f26821363936006de687000d6d54ff5c07ba9b9075f2;
    bytes32 constant SEED_THREE_Y = 0x095775d1e09fb16f1e984c2761e4d5fe10ce5f69ca1f31d823a599c3ae07bd1f;
    // Reference model: `seed(mine, 4, SEED_TWO, two, HASH_X)` and the same with `HASH_Y`.
    bytes32 constant SEED_FOUR_X = 0x9b7b1d17d434abb111891cc4f628dc57e20dda7b925efc3261bd7819277c4969;
    bytes32 constant SEED_FOUR_Y = 0x7bbf1e726eb39780cf67072e8df7d0d93ecb8b402e7f8d798a05d25654fa7c44;

    function setUp() public {
        _readVectors();
        _buildWithWindowsOfAnHour();
        _startAndSeedOnAnyBuild(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordRoot(1, VALUE_A);
        vm.warp(START_TWO);
        _startAndSeedOnAnyBuild(HASH_TWO);
        require(mine.epoch(EPOCH).seed == SEED_TWO, "epoch 2 has the published seed");
    }

    /// Start the next epoch and, a block later, leave it with a seed made from `blockHash`,
    /// without saying which call fixed the seed or which block's hash it read: the starting
    /// block and the block before it are both given that hash.
    function _startAndSeedOnAnyBuild(bytes32 blockHash) internal {
        uint256 startBlock = miningVm.getBlockNumber();
        miningVm.setBlockhash(startBlock - 1, blockHash);
        mine.advance();
        miningVm.setBlockhash(startBlock, blockHash);
        vm.roll(startBlock + 1);
        mine.advance();
    }

    /// The chain halts across the commitment deadline of epoch 2 and the moment the start of
    /// epoch 3 falls due. On return the executing block is the first after the halt, and the
    /// block before it, the last before the halt, has the hash `before`.
    function _haltAcrossTheCommitmentDeadline(bytes32 before) internal returns (uint256 firstAfter) {
        _nextBlock(LAST_BEFORE_HALT);
        miningVm.setBlockhash(miningVm.getBlockNumber(), before);
        _nextBlock(FIRST_AFTER_HALT);
        require(mine.stateOf(EPOCH) == CoreMine.State.Final, "epoch 2 ended during the halt");
        return miningVm.getBlockNumber();
    }

    /// The seed the latest epoch has after an advance in the block after its starting block,
    /// when the starting block has the hash `ofStart`.
    function _seedInTheNextBlock(bytes32 ofStart) internal returns (bytes32) {
        uint256 number = mine.latestEpoch();
        miningVm.setBlockhash(mine.epoch(number).startBlock, ofStart);
        _nextBlock(miningVm.getBlockTimestamp());
        mine.advance();
        return mine.epoch(number).seed;
    }

    // ------------------------------------------------------------------ a halt across a deadline and a start

    function testAfterAHaltTheNextEpochStartsInTheFirstBlockAndItsWorkWindowIsCountedFromThatBlock() public {
        uint256 firstAfter = _haltAcrossTheCommitmentDeadline(BEFORE_P);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 3");
        CoreMine.Epoch memory third = mine.epoch(3);
        require(third.startBlock == firstAfter && third.start == 1_090_100, "in the first block after the halt");
        require(third.commitDeadline == 1_093_700, "an hour of work from that block's own time");
        require(third.prevSeed == SEED_TWO, "chained on the seed of epoch 2");
    }

    function testAfterAHaltTheSeedChangesWhenOnlyTheHashOfTheStartingBlockChanges() public {
        _haltAcrossTheCommitmentDeadline(BEFORE_P);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 3");
        uint256 state = miningVm.snapshotState();
        bytes32 withX = _seedInTheNextBlock(HASH_X);
        miningVm.revertToState(state);
        bytes32 withY = _seedInTheNextBlock(HASH_Y);

        require(withX != withY, "everything else equal, another hash of the starting block gives another seed");
        require(withX == SEED_THREE_X, "the seed of epoch 3 from the hash X of its starting block");
        require(withY == SEED_THREE_Y, "the seed of epoch 3 from the hash Y of its starting block");
    }

    function testAfterAHaltTheSeedDoesNotDependOnTheHashThatWasPublicDuringTheHalt() public {
        uint256 state = miningVm.snapshotState();
        _haltAcrossTheCommitmentDeadline(BEFORE_P);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 3");
        bytes32 afterP = _seedInTheNextBlock(HASH_X);

        miningVm.revertToState(state);
        _haltAcrossTheCommitmentDeadline(BEFORE_Q);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 3");
        bytes32 afterQ = _seedInTheNextBlock(HASH_X);

        require(afterP == afterQ, "the same seed whatever the hash of the block before the start");
        require(afterP == SEED_THREE_X, "the seed of epoch 3 from the hash X of its starting block");
    }

    function testASeedFixInTheStartingBlockIsRefused() public {
        _haltAcrossTheCommitmentDeadline(BEFORE_P);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 3");

        // The same block. The hash of the block before it can be read, and nothing is made of it.
        require(mine.advance() == CoreMine.Step.Nothing, "a second advance in the starting block does nothing");
        require(mine.epoch(3).seed == bytes32(0) && mine.seededCount() == 2, "epoch 3 has no seed");
        require(mine.stateOf(3) == CoreMine.State.SeedPending, "and waits for one");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 3));
        mine.recordCommitment(3, VALUE_A);
        require(mine.epoch(3).seed == bytes32(0), "a commitment in the starting block fixes no seed either");

        miningVm.setBlockhash(mine.epoch(3).startBlock, HASH_X);
        _nextBlock(miningVm.getBlockTimestamp());
        require(mine.advance() == CoreMine.Step.FixSeed, "advance fixes the seed in the block after the start");
        require(mine.epoch(3).seed == SEED_THREE_X, "from the hash of the starting block");
    }

    // ------------------------------------------------------------------ a halt between a start and its seed

    /// Epoch 3 starts, and the chain halts before any block in which its seed could be fixed,
    /// for longer than the work window. Epoch 3 is void though its starting block's hash can
    /// still be read, and epoch 4 takes its seed from its own starting block: the hash of epoch
    /// 3's starting block, public for the whole halt, changes nothing.
    function testAHaltBetweenAStartAndItsSeedFixLeavesTheEpochVoidAndTheNextSeedFromItsOwnStartingBlock() public {
        _nextBlock(START_TWO + HOUR);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 3");
        uint256 startOfThree = miningVm.getBlockNumber();
        uint256 state = miningVm.snapshotState();

        bytes32[2] memory duringTheHalt = [BEFORE_P, BEFORE_Q];
        for (uint256 i = 0; i < 2; i++) {
            miningVm.revertToState(state);
            miningVm.setBlockhash(startOfThree, duringTheHalt[i]);
            _nextBlock(START_TWO + HOUR + 86_400);
            require(mine.layerBlockHash(startOfThree) == duringTheHalt[i], "the starting block's hash is readable");
            require(mine.stateOf(3) == CoreMine.State.Void, "void: its commitment deadline passed during the halt");

            require(mine.advance() == CoreMine.Step.StartEpoch && mine.latestEpoch() == 4, "advance starts epoch 4");
            require(mine.epoch(3).seed == bytes32(0) && mine.seededCount() == 2, "the void epoch has no seed");
            require(mine.epoch(4).startBlock == startOfThree + 1, "epoch 4 starts in the first block after the halt");
            uint256 started = miningVm.snapshotState();
            bytes32 withX = _seedInTheNextBlock(HASH_X);
            miningVm.revertToState(started);
            bytes32 withY = _seedInTheNextBlock(HASH_Y);
            require(withX != withY, "another hash of epoch 4's starting block gives another seed");
            require(withX == SEED_FOUR_X, "the seed of epoch 4 from the hash X of its starting block");
            require(withY == SEED_FOUR_Y, "the seed of epoch 4 from the hash Y of its starting block");
        }
    }
}
