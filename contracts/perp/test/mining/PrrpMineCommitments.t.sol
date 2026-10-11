// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpMine} from "../../src/mining/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";

/// @notice Commitments (specification annex `token-and-mining.md`, section 3.5): recording a
/// direct commitment or an aggregator's root during the work window, the digest each record
/// extends, and the seed a first commitment fixes.
///
/// Same short test values and the same placement as `PrrpMine.t.sol`: the mine's code sits at the
/// address the published vectors use (`docs/specs/perp-mining-vectors/vectors.json`, chain 31337),
/// so expected digests are the published ones or, where a vector does not cover the sequence,
/// values computed with the reference model `perp_reference.mining` (`Records`, `commitment`,
/// `seed`) for that chain and address. No expected value is computed here the way the contract
/// computes it. The modulus is the test modulus, whose factors are published.
contract PrrpMineCommitmentsTest {
    address constant VECTOR_MINE = 0xA1A2A3a4A5A6A7A8a9aAabaCAdaEaFB0B1b2B3B4;

    uint256 constant T = 1000;
    uint256 constant W = 1000;
    uint256 constant P = 1000;
    uint256 constant B = 41_666_666666666666666666;
    uint256 constant H = 3;
    uint256 constant R = 8;
    uint256 constant T0 = 1_000_000;
    uint256 constant FIRST_BLOCK = 500;

    address constant ANYONE = address(0xA11CE);
    address constant SOMEONE_ELSE = address(0xB0B);

    // vectors.json, epochs[0] and epochs[1]: starting-block hashes, seeds and initial digests.
    bytes32 constant HASH_ONE = 0x773a9888ae2b0be2587f518d84d6db6e0802fbed0d75341f640f303fce3572a3;
    bytes32 constant HASH_TWO = 0xfec2577a35c34f831916468a8b60f8b688d5777a4b25832297cc9481c6515aa1;
    bytes32 constant SEED_ONE = 0x6d33ee1a3146c315881bedec8b9f531b68e960bb9af31ee673bff2f89d10dfa6;
    bytes32 constant SEED_TWO = 0xb43772a057a9247ef135eaffa090420e481f5dbe641ddb973ab80ae93b9d7c44;
    bytes32 constant DIGEST_ONE = 0x354d7b1f0b62e090abe3a51ccbc7fc5e8ad8f90553dfabc95564a61976ef0b96;
    bytes32 constant DIGEST_TWO = 0xb4e84fa852758496adb8d540a9237c403df536f93990bb27a4da0b24d0365c13;

    // vectors.json, epochs[0].records: the two arbitrary values and the digest after each record.
    bytes32 constant VALUE_A = 0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa;
    bytes32 constant VALUE_B = 0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb;
    bytes32 constant AFTER_DIRECT_A = 0xd7170c2b09e3da5842f0308d0cd283c2dc0cce6f721d94fd2faa06ea083847bc;
    bytes32 constant AFTER_ROOT_B = 0x253ecded004e5245bd548ade31b29e381a1dff6dcf4175e94f4e423e2bfe580f;
    bytes32 constant AFTER_ROOT_A = 0x57e8fadac412f50d1d17da97738b7e26dba541c236bd1e449d78813f97604320;

    PrrpMine mine;

    function setUp() public {
        vm.chainId(31337);
        bytes memory modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        PrrpMine built = new PrrpMine(modulus, T, W, P, B, H, R, T0);
        vm.etch(VECTOR_MINE, address(built).code);
        mine = PrrpMine(VECTOR_MINE);
        vm.roll(FIRST_BLOCK);
        vm.warp(T0);
    }

    // ------------------------------------------------------------------ recording

    function testADirectCommitmentIsRecordedInTheWorkWindowAndReadableAfterwards() public {
        _startAndFixSeed(HASH_ONE);
        require(!mine.commitmentRecorded(1, VALUE_A), "not recorded before the call");

        vm.prank(ANYONE);
        mine.recordCommitment(1, VALUE_A);

        require(mine.commitmentRecorded(1, VALUE_A), "recorded");
        require(mine.epoch(1).digest == AFTER_DIRECT_A, "the digest is the published one, kind byte 0x00");

        vm.warp(T0 + 5000);
        require(mine.commitmentRecorded(1, VALUE_A), "still readable when the epoch is final");
        require(mine.epoch(1).digest == AFTER_DIRECT_A, "and the digest is frozen");
    }

    function testARootIsRecordedInTheWorkWindowAndReadableAfterwards() public {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        require(!mine.rootRecorded(1, VALUE_B), "not recorded before the call");

        vm.prank(SOMEONE_ELSE);
        mine.recordRoot(1, VALUE_B);

        require(mine.rootRecorded(1, VALUE_B), "recorded as a root");
        require(!mine.commitmentRecorded(1, VALUE_B), "and not as a direct commitment");
        require(mine.epoch(1).digest == AFTER_ROOT_B, "the digest is the published one, kind byte 0x01");

        vm.warp(T0 + 5000);
        require(mine.rootRecorded(1, VALUE_B), "still readable when the epoch is final");
        require(mine.epoch(1).digest == AFTER_ROOT_B, "and the digest is frozen");
    }

    // ------------------------------------------------------------------ repeats and kinds

    function testARepeatUnderTheSameKindSucceedsAndLeavesTheDigestUnchanged() public {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);

        // vectors.json, epochs[0].records[2]: the repeat changes nothing.
        vm.prank(SOMEONE_ELSE);
        mine.recordCommitment(1, VALUE_A);
        require(mine.epoch(1).digest == AFTER_ROOT_B, "a repeated direct commitment leaves the digest");
        require(mine.commitmentRecorded(1, VALUE_A), "and the record stays");

        vm.prank(ANYONE);
        mine.recordRoot(1, VALUE_B);
        require(mine.epoch(1).digest == AFTER_ROOT_B, "a repeated root leaves the digest");
        require(mine.rootRecorded(1, VALUE_B), "and the record stays");
    }

    function testARepeatWritesNothingAndEmitsNothing() public {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);

        miningVm.record();
        miningVm.recordLogs();
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        (, bytes32[] memory written) = miningVm.accesses(address(mine));
        require(written.length == 0, "no storage slot written");
        require(miningVm.getRecordedLogs().length == 0, "no event");
    }

    function testTheSameValueUnderTheOtherKindIsANewRecord() public {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordCommitment(1, VALUE_A);

        // vectors.json, epochs[0].records[3] and final_digest.
        mine.recordRoot(1, VALUE_A);
        require(mine.rootRecorded(1, VALUE_A) && mine.commitmentRecorded(1, VALUE_A), "recorded under both kinds");
        require(mine.epoch(1).digest == AFTER_ROOT_A, "the digest is the published final digest of epoch 1");
    }

    function testARootCopiedIntoADirectCommitmentFirstDoesNotStopTheRoot() public {
        _startAndFixSeed(HASH_ONE);

        // An outsider sees the pending root and records its bytes as a direct commitment.
        vm.prank(SOMEONE_ELSE);
        mine.recordCommitment(1, VALUE_B);
        require(!mine.rootRecorded(1, VALUE_B), "a direct record does not count as a root");
        // reference model: Records(epoch 1), record_direct(bb..bb)
        require(
            mine.epoch(1).digest == 0x6113c372cba120959613a0712e7de49bbe06f2b477b0cb5e51ac9e62e13c7230,
            "digest after the copy"
        );

        vm.prank(ANYONE);
        mine.recordRoot(1, VALUE_B);
        require(mine.rootRecorded(1, VALUE_B), "the root is recorded as a root");
        // reference model: then record_root(bb..bb)
        require(
            mine.epoch(1).digest == 0xfd6d938ecddbdef5cc5f83508ec8a5a8eb7385c01576838010faa76edcddc3ee,
            "and extends the digest with kind byte 0x01"
        );
    }

    function testEachNewRecordIsAnnouncedWithItsEpochValueAndTheDigestAfterIt() public {
        _startAndFixSeed(HASH_ONE);

        miningVm.recordLogs();
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(logs.length == 2, "one event for each record");
        require(logs[0].emitter == address(mine) && logs[1].emitter == address(mine), "from the mine");
        require(logs[0].topics[0] == keccak256("CommitmentRecorded(uint256,bytes32,bytes32)"), "CommitmentRecorded");
        require(logs[0].topics[1] == bytes32(uint256(1)) && logs[0].topics[2] == VALUE_A, "epoch 1, the commitment");
        require(keccak256(logs[0].data) == keccak256(abi.encode(AFTER_DIRECT_A)), "and the digest after it");
        require(logs[1].topics[0] == keccak256("RootRecorded(uint256,bytes32,bytes32)"), "RootRecorded");
        require(logs[1].topics[1] == bytes32(uint256(1)) && logs[1].topics[2] == VALUE_B, "epoch 1, the root");
        require(keccak256(logs[1].data) == keccak256(abi.encode(AFTER_ROOT_B)), "and the digest after it");
    }

    // ------------------------------------------------------------------ when a record is accepted

    function testACommitmentInTheStartingBlockIsRefusedWithSeedNotAvailable() public {
        mine.advance();

        vm.expectRevert(abi.encodeWithSelector(PrrpMine.SeedNotAvailable.selector, 1));
        mine.recordCommitment(1, VALUE_A);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.SeedNotAvailable.selector, 1));
        mine.recordRoot(1, VALUE_B);

        require(!mine.commitmentRecorded(1, VALUE_A) && !mine.rootRecorded(1, VALUE_B), "nothing recorded");
        require(mine.epoch(1).digest == DIGEST_ONE, "the digest is the initial one");
    }

    function testACommitmentForAVoidEpochIsRefusedWithEpochVoid() public {
        mine.advance();
        // No seed by the commitment deadline: void by time.
        vm.roll(FIRST_BLOCK + 10);
        vm.warp(T0 + 1000);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.EpochVoid.selector, 1));
        mine.recordCommitment(1, VALUE_A);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.EpochVoid.selector, 1));
        mine.recordRoot(1, VALUE_B);

        // No seed and the starting block's hash out of reach: void by blocks, inside the work window.
        require(mine.advance() == PrrpMine.Step.StartEpoch && mine.latestEpoch() == 2, "epoch 2 starts at once after a void epoch");
        miningVm.setBlockhash(FIRST_BLOCK + 10, HASH_TWO);
        vm.roll(FIRST_BLOCK + 10 + 257);
        vm.warp(T0 + 1005);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.EpochVoid.selector, 2));
        mine.recordCommitment(2, VALUE_A);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.EpochVoid.selector, 2));
        mine.recordRoot(2, VALUE_B);

        require(mine.epoch(1).digest == DIGEST_ONE && mine.epoch(2).digest == DIGEST_TWO, "digests are the initial ones");
        require(mine.seededCount() == 0, "no seed was fixed");
    }

    function testACommitmentInTheLastSecondOfTheWorkWindowIsAcceptedAndInTheFirstOfTheProofWindowRefused() public {
        _startAndFixSeed(HASH_ONE);

        vm.warp(T0 + 999);
        require(mine.stateOf(1) == PrrpMine.State.WorkWindow, "second 999 is the last of the work window");
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        require(mine.epoch(1).digest == AFTER_ROOT_B, "both recorded");

        vm.warp(T0 + 1000);
        require(mine.stateOf(1) == PrrpMine.State.ProofWindow, "second 1,000 is the first of the proof window");
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.WorkWindowClosed.selector, 1, T0 + 1000));
        mine.recordRoot(1, VALUE_A);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.WorkWindowClosed.selector, 1, T0 + 1000));
        mine.recordCommitment(1, VALUE_B);
        // A repeat of a recorded value is refused too: nothing is accepted after the deadline.
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.WorkWindowClosed.selector, 1, T0 + 1000));
        mine.recordCommitment(1, VALUE_A);

        require(!mine.rootRecorded(1, VALUE_A) && !mine.commitmentRecorded(1, VALUE_B), "nothing added");
        require(mine.epoch(1).digest == AFTER_ROOT_B, "the digest is frozen at the commitment deadline");

        vm.warp(T0 + 2000);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.WorkWindowClosed.selector, 1, T0 + 1000));
        mine.recordRoot(1, VALUE_A);
    }

    function testACommitmentForAnEpochNotStartedIsRefused() public {
        // Before the earliest start nothing is due, and epoch 1 is not started.
        vm.warp(T0 - 1);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.EpochNotStarted.selector, 1));
        mine.recordCommitment(1, VALUE_A);
        // From the earliest start the call would start epoch 1, which has no seed in its starting
        // block: the refusal is `seed_not_available`, and the start is undone with the call.
        vm.warp(T0);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.SeedNotAvailable.selector, 1));
        mine.recordCommitment(1, VALUE_A);
        require(mine.latestEpoch() == 0, "a commitment starts no epoch");
        _startAndFixSeed(HASH_ONE);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.EpochNotStarted.selector, 2));
        mine.recordRoot(2, VALUE_B);
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.EpochNotStarted.selector, 0));
        mine.recordCommitment(0, VALUE_A);
    }

    // ------------------------------------------------------------------ the seed a first commitment fixes

    function testTheFirstCommitmentOfAnEpochWithNoSeedFixesTheSeedInTheSameTransaction() public {
        mine.advance();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 1);
        require(mine.stateOf(1) == PrrpMine.State.SeedPending && mine.seededCount() == 0, "no seed yet");

        miningVm.recordLogs();
        vm.prank(ANYONE);
        mine.recordCommitment(1, VALUE_A);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(mine.epoch(1).seed == SEED_ONE, "the seed is the published first seed");
        require(mine.seededCount() == 1, "counted once");
        require(mine.stateOf(1) == PrrpMine.State.WorkWindow, "the work window is open");
        require(mine.commitmentRecorded(1, VALUE_A), "and the commitment is recorded");
        require(mine.epoch(1).digest == AFTER_DIRECT_A, "with the published digest");
        require(logs.length == 2, "two events");
        require(logs[0].topics[0] == keccak256("SeedFixed(uint256,bytes32)"), "the seed first");
        require(keccak256(logs[0].data) == keccak256(abi.encode(SEED_ONE)), "with the seed");
        require(logs[1].topics[0] == keccak256("CommitmentRecorded(uint256,bytes32,bytes32)"), "then the record");
    }

    function testTheFirstRootOfAnEpochWithNoSeedFixesTheSeedInTheLastBlockThatReadsTheHash() public {
        mine.advance();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 256);
        vm.warp(T0 + 999);

        vm.prank(SOMEONE_ELSE);
        mine.recordRoot(1, VALUE_B);

        require(mine.epoch(1).seed == SEED_ONE && mine.seededCount() == 1, "the published seed, counted once");
        require(mine.rootRecorded(1, VALUE_B), "the root is recorded");
    }

    function testAFirstCommitmentIsRefusedWhenTheStartingBlocksHashIsZero() public {
        mine.advance();
        miningVm.setBlockhash(FIRST_BLOCK, bytes32(0));
        vm.roll(FIRST_BLOCK + 1);

        // Advance fixes nothing from a zero hash and does not fail; the commitment itself is
        // then refused, because the epoch has no seed.
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.SeedNotAvailable.selector, 1));
        mine.recordCommitment(1, VALUE_A);
        require(!mine.commitmentRecorded(1, VALUE_A) && mine.epoch(1).seed == bytes32(0), "nothing stored");
    }

    function testACommitmentForAnEpochThatHasItsSeedLeavesTheSeedAndTheCountUntouched() public {
        _startAndFixSeed(HASH_ONE);
        // Were the seed computed again, this hash would give another one.
        miningVm.setBlockhash(FIRST_BLOCK, HASH_TWO);

        miningVm.recordLogs();
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordCommitment(1, VALUE_A);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(mine.epoch(1).seed == SEED_ONE, "the seed is unchanged");
        require(mine.seededCount() == 1, "the count is unchanged");
        require(logs.length == 2, "two records and no other event");
        require(logs[0].topics[0] != keccak256("SeedFixed(uint256,bytes32)"), "no SeedFixed");
        require(logs[1].topics[0] != keccak256("SeedFixed(uint256,bytes32)"), "no SeedFixed");
    }

    // ------------------------------------------------------------------ records and the next epoch

    function testTheNextSeedUsesTheDigestFrozenAtTheCommitmentDeadline() public {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_A);

        vm.warp(T0 + 1000);
        _startAndFixSeed(HASH_TWO);

        // vectors.json, epochs[1]: previous_digest, seed and initial_digest.
        require(mine.epoch(2).prevDigest == AFTER_ROOT_A, "epoch 2 copies the final digest of epoch 1");
        require(mine.epoch(2).seed == SEED_TWO, "and its seed is the published chained seed");
        require(mine.epoch(2).digest == DIGEST_TWO, "its own digest starts as the initial one");

        // Epoch 1 is in its proof window while epoch 2 is in its work window.
        vm.expectRevert(abi.encodeWithSelector(PrrpMine.WorkWindowClosed.selector, 1, T0 + 1000));
        mine.recordCommitment(1, VALUE_B);
        require(mine.epoch(1).digest == AFTER_ROOT_A, "epoch 1 stays frozen");
    }

    function testRecordsBelongToTheirEpoch() public {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        vm.warp(T0 + 1000);
        _startAndFixSeed(HASH_TWO);

        require(!mine.commitmentRecorded(2, VALUE_A) && !mine.rootRecorded(2, VALUE_B), "not recorded for epoch 2");
        mine.recordCommitment(2, VALUE_A);
        require(mine.commitmentRecorded(2, VALUE_A), "the same value is a new record in epoch 2");
        require(mine.epoch(2).digest != DIGEST_TWO, "and extends the digest of epoch 2");
        require(mine.epoch(1).digest == AFTER_ROOT_B, "and not that of epoch 1");
    }

    function testThePublishedRecordsOfEpochTwoGiveThePublishedDigests() public {
        _recordThePublishedEpochOne();
        vm.warp(T0 + 1000);
        _startAndFixSeed(HASH_TWO);

        // vectors.json, epochs[1].records: four commitments, then the root built by position, the
        // root built by size and the root that is a single leaf, with the digest after each.
        mine.recordCommitment(2, 0x4ca788ed3dad1dfb9fbcc6bfe75204acfbe32c763700dccd9b2161a14c0a8ef8);
        require(mine.epoch(2).digest == 0x92f6e0211821730f6fc5bfb1733b28c804899b699ef4017636466d4582e013b4, "1");
        mine.recordCommitment(2, 0xaa62ad6c834fa65df07222d41847fb69167ae293100fdcc7fc9e6b9d66b8bda8);
        require(mine.epoch(2).digest == 0xc86bd471cc4a1d363846816ee0658c2bc424df4e7a79cea58275539516dff322, "2");
        mine.recordCommitment(2, 0x55936ca7b3c07b4e4d9a8a790b9ec108140aa65e9f7ac8771ed008dafa9d53d2);
        require(mine.epoch(2).digest == 0x8f59d18a1c77d0046b70117a293652d34966e52a814d0103ab710805e9e87522, "3");
        mine.recordCommitment(2, TRUE_COMMITMENT);
        require(mine.epoch(2).digest == 0xade7824e144b92eebb0355b61883de09735df1a093fec4e4cd68f4b0251b9c05, "4");
        mine.recordRoot(2, ROOT_BY_POSITION);
        require(mine.epoch(2).digest == 0xa663c1043996d1130c9fbf98a1c17c72833ac039a166ae06e67505e2a8103643, "5");
        mine.recordRoot(2, 0xff7d3be46b733e46fa7ac330c63bf9c30447105c16701e18c71bed3d7b36c0a0);
        require(mine.epoch(2).digest == 0x87c33a16b60146da6aeacb75119f987e617ef6f4070676638ee7df49ab734c98, "6");
        mine.recordRoot(2, 0xb16bc190b2fccb0356a670ecd5c2f864b7e9d27bd10314f4fa7e13795cbb2562);
        require(mine.epoch(2).digest == 0x2b1f6f0f1edb289f4586c4e5d084efdf4f8e43a50d127fcaafe51ed06b77dd4f, "final");
    }

    // ------------------------------------------------------------------ many commitments for one recipient

    // vectors.json, accepted[0] (`sequential-direct`): the commitment of recipient
    // 0x03088c86ad5146f58a0cb1035b90baf385eb9f2b for epoch 2, made from the result it computed.
    bytes32 constant TRUE_COMMITMENT = 0xc48c646d1099c0ed3774b2b8368e468c9c081fa9069953cf44b6bf2443b1f710;
    // vectors.json, trees.built_by_position: a root whose tree holds that commitment as a leaf.
    bytes32 constant ROOT_BY_POSITION = 0x31ea95b10de31470c4a43755aa472720405612226d17d6fd95cf6cc1c0d73ec1;
    // reference model, `commitment(mine, 2, that recipient, y)` for results it did not compute:
    // y = 2, y = 3, and the true result minus one.
    bytes32 constant FALSE_ONE = 0x8d73b15cc6e6ec97e537fba38d8f3f093b2d8b4ebdf5c63a9859a7a27e528844;
    bytes32 constant FALSE_TWO = 0x998f2f94120e9a255e3f2573d08a6f13d70007f73342d189a2bc9c88cca6b0ad;
    bytes32 constant FALSE_THREE = 0x964341eea551ee3f1397f477dd5e9edbd238ba4aee730af69ac6098c8da9dfb7;

    function testTrueAndFalseCommitmentsForOneRecipientCoexist() public {
        _recordThePublishedEpochOne();
        vm.warp(T0 + 1000);
        _startAndFixSeed(HASH_TWO);

        // Someone records a false commitment in the recipient's name before the recipient's own.
        vm.prank(SOMEONE_ELSE);
        mine.recordCommitment(2, FALSE_ONE);
        // The recipient's own commitment is recorded all the same, by anyone.
        vm.prank(ANYONE);
        mine.recordCommitment(2, TRUE_COMMITMENT);
        // More false ones afterwards, and an aggregator's root that covers the true one.
        vm.prank(SOMEONE_ELSE);
        mine.recordCommitment(2, FALSE_TWO);
        vm.prank(ANYONE);
        mine.recordRoot(2, ROOT_BY_POSITION);
        vm.prank(SOMEONE_ELSE);
        mine.recordCommitment(2, FALSE_THREE);

        require(mine.commitmentRecorded(2, TRUE_COMMITMENT), "the recipient's own commitment is recorded");
        require(
            mine.commitmentRecorded(2, FALSE_ONE) && mine.commitmentRecorded(2, FALSE_TWO)
                && mine.commitmentRecorded(2, FALSE_THREE),
            "beside three false ones"
        );
        require(mine.rootRecorded(2, ROOT_BY_POSITION), "and a root");
        // reference model: Records(epoch 2) after these five records in this order.
        require(
            mine.epoch(2).digest == 0x47f8f0d76dd35d4f208371aac0972ffbc78dd697114dca8c86016ee701150cf0,
            "the digest covers all five"
        );
    }

    // ------------------------------------------------------------------ helpers

    /// Epoch 1 as the vectors record it, so that epoch 2 gets the published seed.
    function _recordThePublishedEpochOne() internal {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordRoot(1, VALUE_A);
    }

    function _startAndFixSeed(bytes32 startingBlockHash) internal returns (uint256 number) {
        require(mine.advance() == PrrpMine.Step.StartEpoch, "advance starts the next epoch");
        number = mine.latestEpoch();
        miningVm.setBlockhash(miningVm.getBlockNumber(), startingBlockHash);
        vm.roll(miningVm.getBlockNumber() + 1);
        require(mine.advance() == PrrpMine.Step.FixSeed, "advance fixes the waiting seed");
    }
}
