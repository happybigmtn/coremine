// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpChainRules} from "../../src/chains/common/PrrpChainRules.sol";
import {PrrpMine} from "../../src/mining/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {PUBLIC_CHAIN} from "prrp-chain-facts/ChainFacts.sol";

/// @notice Mining epochs (specification annex `token-and-mining.md`, sections 2, 3.1 and 3.2):
/// starting, fixing the seed, void epochs, the state read and the count of seeded epochs.
///
/// Short test values: a work window of 1,000 seconds, a proof window of 1,000 seconds, earliest
/// start at 1,000,000. The modulus is the test modulus, whose factors are published; a test on it
/// never validates the setup assumption. Time and block numbers are moved through the local node.
///
/// The mine is placed at the address the published vectors use
/// (`docs/specs/perp-mining-vectors/vectors.json`, chain 31337), so that expected seeds are the
/// published ones or, where a vector does not cover the case, values computed with the reference
/// model `perp_reference.mining` for that chain and address. No expected value is computed here
/// the way the contract computes it.
contract PrrpMineTest {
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

    // vectors.json: the starting-block hashes of epochs[0] and epochs[1], the seed of epochs[0],
    // and the initial digests of epoch numbers 0, 1 and 2.
    bytes32 constant HASH_ONE = 0x773a9888ae2b0be2587f518d84d6db6e0802fbed0d75341f640f303fce3572a3;
    bytes32 constant HASH_TWO = 0xfec2577a35c34f831916468a8b60f8b688d5777a4b25832297cc9481c6515aa1;
    bytes32 constant SEED_ONE = 0x6d33ee1a3146c315881bedec8b9f531b68e960bb9af31ee673bff2f89d10dfa6;
    bytes32 constant DIGEST_ZERO = 0x32f098c97a8c83d2bbc3f6c35af309ffecae1211cfb6037c7803bf8c61af5068;
    bytes32 constant DIGEST_ONE = 0x354d7b1f0b62e090abe3a51ccbc7fc5e8ad8f90553dfabc95564a61976ef0b96;
    bytes32 constant DIGEST_TWO = 0xb4e84fa852758496adb8d540a9237c403df536f93990bb27a4da0b24d0365c13;

    PrrpMine mine;
    bytes modulus;

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        PrrpMine built = new PrrpMine(modulus, T, W, P, B, H, R, T0, bytes32(0));
        vm.etch(VECTOR_MINE, address(built).code);
        mine = PrrpMine(VECTOR_MINE);
        vm.roll(FIRST_BLOCK);
        vm.warp(T0);
    }

    // ------------------------------------------------------------------ fixed values

    function testTheFixedValuesAreTheConstructorArguments() public view {
        require(keccak256(mine.modulus()) == keccak256(modulus), "N");
        require(mine.modulus().length == 256, "N is 256 bytes");
        // vectors.json, modulus.modulus_identifier
        require(mine.modulusId() == 0x0e63b2c38d2744de4e4a2032212d664e7368bdfffc26833283e07a8aea3ee947, "identifier");
        require(mine.squarings() == 1000, "T");
        require(mine.workWindow() == 1000, "W");
        require(mine.proofWindow() == 1000, "P");
        require(mine.epochBudget() == 41_666_666666666666666666, "B");
        require(mine.eraLength() == 3, "H");
        require(mine.primalityRounds() == 8, "R");
        require(mine.earliestStart() == 1_000_000, "t0");
    }

    function testAnyValuesAreAcceptedOnALocalChain() public {
        PrrpMine other = new PrrpMine(modulus, 1, 7, 9, 5, 2, 0, 0, bytes32(0));
        require(other.workWindow() == 7 && other.proofWindow() == 9, "a proof window that differs from W");
        require(other.squarings() == 1 && other.primalityRounds() == 0, "T = 1 and R = 0");
        require(other.epochBudget() == 5 && other.eraLength() == 2 && other.earliestStart() == 0, "B, H and t0");
    }

    function testAModulusThatIsNot256BytesIsRefused() public {
        bytes memory short = new bytes(255);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.ModulusNot256Bytes.selector, 255));
        new PrrpMine(short, T, W, P, B, H, R, T0, bytes32(0));
    }

    function testAPublicChainRefusesTheMineWhileNoConfigurationIsApproved() public {
        vm.chainId(PUBLIC_CHAIN);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpMine(modulus, T, W, P, B, H, R, T0, bytes32(0));
        vm.chainId(999);
        vm.expectRevert(abi.encodeWithSelector(PrrpChainRules.ChainNotListed.selector, 999));
        new PrrpMine(modulus, T, W, P, B, H, R, T0, bytes32(0));
    }

    // ------------------------------------------------------------------ starting

    function testAdvanceBeforeTheEarliestStartStartsNothing() public {
        vm.warp(T0 - 1);
        vm.prank(ANYONE);
        require(mine.advance() == CoreMine.Step.Nothing, "nothing is due before t0");
        require(mine.latestEpoch() == 0, "no epoch started");
    }

    function testAnyoneCanStartEpochOneFromTheEarliestStart() public {
        vm.prank(ANYONE);
        require(_start() == 1, "the first epoch is number 1");
        require(mine.latestEpoch() == 1, "one epoch started");

        CoreMine.Epoch memory epoch = mine.epoch(1);
        require(epoch.startBlock == FIRST_BLOCK, "starting block");
        require(epoch.start == T0, "start");
        require(epoch.commitDeadline == T0 + 1000, "commitment deadline is start + W");
        require(epoch.proofDeadline == T0 + 2000, "proof deadline is start + W + P");
    }

    function testTheStartIsAnnouncedWithItsBlockAndDeadlines() public {
        miningVm.recordLogs();
        mine.advance();
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        require(logs.length == 1 && logs[0].emitter == address(mine), "one event from the mine");
        require(logs[0].topics[0] == keccak256("EpochStarted(uint256,uint256,uint256,uint256,uint256)"), "EpochStarted");
        require(logs[0].topics[1] == bytes32(uint256(1)), "for epoch 1");
        require(
            keccak256(logs[0].data) == keccak256(abi.encode(FIRST_BLOCK, T0, T0 + 1000, T0 + 2000)),
            "with the starting block, the start and both deadlines"
        );
    }

    function testNoEpochStartsWhileThePreviousWorkWindowIsOpen() public {
        _startAndFixSeed(HASH_ONE);

        vm.warp(T0 + 999);
        vm.prank(SOMEONE_ELSE);
        require(mine.advance() == CoreMine.Step.Nothing, "nothing is due in the work window");
        require(mine.latestEpoch() == 1, "epoch 2 has not started");

        vm.warp(T0 + 1000);
        vm.prank(SOMEONE_ELSE);
        require(_start() == 2, "epoch 2 starts at the commitment deadline of epoch 1");
    }

    function testNoEpochStartsWhileThePreviousSeedCanStillBeFixed() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 256);
        vm.warp(T0 + 999);
        require(mine.advance() == CoreMine.Step.FixSeed, "the waiting seed is fixed and nothing else");
        require(mine.latestEpoch() == 1, "epoch 2 has not started");
    }

    function testDeadlinesAreSetAtTheStartAndALateStartOfTheNextEpochLeavesThemUnchanged() public {
        _startAndFixSeed(HASH_ONE);

        // Epoch 2 is started 700 seconds after the commitment deadline of epoch 1.
        vm.warp(T0 + 1700);
        vm.roll(FIRST_BLOCK + 40);
        _start();

        CoreMine.Epoch memory first = mine.epoch(1);
        require(first.start == T0, "start of epoch 1 unchanged");
        require(first.commitDeadline == T0 + 1000, "commitment deadline of epoch 1 unchanged");
        require(first.proofDeadline == T0 + 2000, "proof deadline of epoch 1 unchanged");

        CoreMine.Epoch memory second = mine.epoch(2);
        require(second.startBlock == FIRST_BLOCK + 40, "starting block of epoch 2");
        require(second.start == T0 + 1700, "start of epoch 2");
        require(second.commitDeadline == T0 + 2700, "commitment deadline of epoch 2");
        require(second.proofDeadline == T0 + 3700, "proof deadline of epoch 2");

        // Nothing later moves them either.
        vm.warp(T0 + 9000);
        vm.roll(FIRST_BLOCK + 900);
        _start();
        second = mine.epoch(2);
        require(second.commitDeadline == T0 + 2700 && second.proofDeadline == T0 + 3700, "deadlines of epoch 2 fixed");
    }

    // ------------------------------------------------------------------ the seed

    function testTheFirstSeedIsThePublishedVector() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 1);
        vm.prank(ANYONE);
        _fix();

        // vectors.json, epochs[0]: chain 31337, this mine address, epoch 1, starting-block hash HASH_ONE.
        CoreMine.Epoch memory first = mine.epoch(1);
        require(first.prevSeed == bytes32(0), "no earlier seed: previous seed is zero");
        require(first.prevDigest == DIGEST_ZERO, "no earlier seed: previous digest is the initial digest of epoch 0");
        require(first.seed == SEED_ONE, "published seed of epoch 1");
        require(first.digest == DIGEST_ONE, "published initial digest of epoch 1");
    }

    function testADifferentStartingBlockHashGivesADifferentSeed() public {
        _startAndFixSeed(HASH_TWO);
        // Reference model: first_seed(mine, HASH_TWO).
        bytes32 seed = mine.epoch(1).seed;
        require(seed == 0x2d7549d894f8538a809a6fc0246354424a384f141de7e4807f555ac7f365c4b7, "seed for the other hash");
        require(seed != SEED_ONE, "not the seed of the first hash");
    }

    function testTheNextSeedChainsOnThePreviousSeedAndDigest() public {
        _startAndFixSeed(HASH_ONE);
        vm.warp(T0 + 1000);
        _startAndFixSeed(HASH_TWO);

        CoreMine.Epoch memory second = mine.epoch(2);
        require(second.prevSeed == SEED_ONE, "previous seed is the seed of epoch 1");
        require(second.prevDigest == DIGEST_ONE, "previous digest is the digest of epoch 1, which recorded nothing");
        // Reference model: seed(mine, 2, SEED_ONE, initial_digest(mine, 1), HASH_TWO).
        require(
            second.seed == 0x0b2116437944d04f1ebc23750ab1e8cfadc1e87ffe231f719cba5baf559ef3b9, "chained seed of epoch 2"
        );
        require(second.digest == DIGEST_TWO, "published initial digest of epoch 2");
    }

    function testNoSeedIsFixedInTheStartingBlock() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        require(mine.advance() == CoreMine.Step.Nothing, "nothing to do in the starting block");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed in the starting block");
    }

    function testTheSeedIsFixedInTheLastSecondBeforeTheCommitmentDeadlineAndNotAtIt() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 1);

        uint256 beforeDeadline = miningVm.snapshotState();
        vm.warp(T0 + 999);
        _fix();
        require(mine.epoch(1).seed == SEED_ONE, "fixed one second before the commitment deadline");
        miningVm.revertToState(beforeDeadline);

        vm.warp(T0 + 1000);
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 1 is void: advance starts epoch 2 instead");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed at the commitment deadline");
    }

    function testTheSeedIsFixedInTheLastBlockThatReadsTheHashAndNotInTheNext() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);

        uint256 early = miningVm.snapshotState();
        vm.roll(FIRST_BLOCK + 256);
        _fix();
        require(mine.epoch(1).seed == SEED_ONE, "fixed 256 blocks after the starting block");
        miningVm.revertToState(early);

        vm.roll(FIRST_BLOCK + 257);
        require(blockhash(FIRST_BLOCK) == bytes32(0), "the local node no longer returns the starting block's hash");
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 1 is void: advance starts epoch 2 instead");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed once the hash is gone");
    }

    function testAZeroBlockHashFixesNoSeed() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, bytes32(0));
        vm.roll(FIRST_BLOCK + 1);
        require(blockhash(FIRST_BLOCK) == bytes32(0), "the node returns a zero hash for the starting block");
        require(mine.advance() == CoreMine.Step.Nothing, "advance does nothing and does not fail");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed from a zero hash");
    }

    // ------------------------------------------------------------------ void epochs

    function testAnEpochWhoseSeedIsNeverFixedIsVoidAndAcceptsNoSeedAfterwards() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 2);
        vm.warp(T0 + 1000);

        require(mine.stateOf(1) == CoreMine.State.Void, "void at the commitment deadline");
        // Advance does not fix the void epoch's seed, though the hash is still readable: it
        // starts epoch 2.
        require(_start() == 2, "epoch 2 starts");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed for the void epoch");

        // Still void long after, whatever advance does for later epochs.
        vm.warp(T0 + 5000);
        vm.roll(FIRST_BLOCK + 3);
        require(_start() == 3, "epoch 3 starts");
        vm.roll(FIRST_BLOCK + 4);
        mine.advance();
        require(mine.stateOf(1) == CoreMine.State.Void, "void for good");
        require(mine.epoch(1).seed == bytes32(0), "a void epoch has no seed");
    }

    function testAVoidEpochLetsTheNextEpochStartAtOnce() public {
        _start();
        // 257 blocks pass in five seconds: the hash is gone long before the commitment deadline.
        vm.roll(FIRST_BLOCK + 256);
        vm.warp(T0 + 5);
        require(!_startIsDue(), "not void yet: the next epoch cannot start");
        vm.roll(FIRST_BLOCK + 257);
        require(mine.stateOf(1) == CoreMine.State.Void, "void once the hash is gone");
        require(_startIsDue(), "the next epoch can start");

        vm.prank(ANYONE);
        require(_start() == 2, "epoch 2 starts 995 seconds before epoch 1's commitment deadline");
        CoreMine.Epoch memory second = mine.epoch(2);
        require(second.start == T0 + 5 && second.commitDeadline == T0 + 1005, "epoch 2 has its own window");

        // No epoch has a seed, so epoch 2 chains on nothing.
        // Reference model: seed(mine, 2, zero, initial_digest(mine, 0), HASH_TWO).
        miningVm.setBlockhash(FIRST_BLOCK + 257, HASH_TWO);
        vm.roll(FIRST_BLOCK + 258);
        _fix();
        require(
            mine.epoch(2).seed == 0x1a869ceb20e96185b349d7a42f9de02948b1b31ea453f5f390d4ee3d3ff455d8,
            "seed of epoch 2 after a void epoch 1"
        );
    }

    function testAHaltLongerThanTheWorkWindowVoidsTheEpochThoughFewBlocksPassed() public {
        _startAndFixSeed(HASH_ONE);
        vm.warp(T0 + 1000);
        _start();
        uint256 startBlock = miningVm.getBlockNumber();
        miningVm.setBlockhash(startBlock, HASH_TWO);

        // The chain halts: the next block comes 1,200 seconds later. Three blocks have passed,
        // and the starting block's hash can still be read.
        vm.roll(startBlock + 3);
        vm.warp(T0 + 2200);
        require(blockhash(startBlock) == HASH_TWO, "the starting block's hash is still readable");
        require(mine.stateOf(2) == CoreMine.State.Void, "void: the commitment deadline passed during the halt");

        // Advance starts epoch 3 and leaves the void epoch without a seed. Epoch 3 copies, at its
        // start, the seed and digest of epoch 1, the last seeded epoch.
        require(_start() == 3, "epoch 3 starts");
        require(mine.epoch(2).seed == bytes32(0) && mine.seededCount() == 1, "the void epoch is not counted");
        CoreMine.Epoch memory third = mine.epoch(3);
        require(third.prevSeed == SEED_ONE, "previous seed copied from epoch 1");
        require(third.prevDigest == DIGEST_ONE, "previous digest copied from epoch 1");
        miningVm.setBlockhash(startBlock + 3, HASH_TWO);
        vm.roll(startBlock + 4);
        _fix();
        // Reference model: seed(mine, 3, SEED_ONE, initial_digest(mine, 1), HASH_TWO).
        require(
            mine.epoch(3).seed == 0xb2599e5e11fa621501237d64e3295e8b179af46a693dba0f761fa4985297e8e0,
            "seed of epoch 3 uses the seed and digest of epoch 1"
        );
    }

    // ------------------------------------------------------------------ the state read

    function testBeforeEpochOneTheMineIsNotStarted() public {
        vm.warp(T0 - 1);
        _expectLatest(0, bytes32(0), 0, 0, 0, CoreMine.State.NotStarted, false);
        vm.warp(T0);
        _expectLatest(0, bytes32(0), 0, 0, 0, CoreMine.State.NotStarted, true);
        require(mine.stateOf(1) == CoreMine.State.NotStarted, "an epoch not yet started");
    }

    function testAnEpochWithoutASeedIsSeedPendingUntilEitherLimitAndVoidFromIt() public {
        _start();
        // The starting block itself.
        _expectLatest(1, bytes32(0), T0, T0 + 1000, T0 + 2000, CoreMine.State.SeedPending, false);

        // The last block and the last second in which the seed can be fixed.
        vm.roll(FIRST_BLOCK + 256);
        vm.warp(T0 + 999);
        _expectLatest(1, bytes32(0), T0, T0 + 1000, T0 + 2000, CoreMine.State.SeedPending, false);

        uint256 lastMoment = miningVm.snapshotState();
        vm.roll(FIRST_BLOCK + 257);
        _expectLatest(1, bytes32(0), T0, T0 + 1000, T0 + 2000, CoreMine.State.Void, true);
        miningVm.revertToState(lastMoment);

        vm.warp(T0 + 1000);
        _expectLatest(1, bytes32(0), T0, T0 + 1000, T0 + 2000, CoreMine.State.Void, true);
        vm.warp(T0 + 2000);
        _expectLatest(1, bytes32(0), T0, T0 + 1000, T0 + 2000, CoreMine.State.Void, true);
    }

    function testAnEpochWithASeedPassesThroughWorkWindowProofWindowAndFinal() public {
        _startAndFixSeed(HASH_ONE);
        // start <= now < commitDeadline
        _expectLatest(1, SEED_ONE, T0, T0 + 1000, T0 + 2000, CoreMine.State.WorkWindow, false);
        vm.warp(T0 + 999);
        _expectLatest(1, SEED_ONE, T0, T0 + 1000, T0 + 2000, CoreMine.State.WorkWindow, false);
        // commitDeadline <= now < proofDeadline
        vm.warp(T0 + 1000);
        _expectLatest(1, SEED_ONE, T0, T0 + 1000, T0 + 2000, CoreMine.State.ProofWindow, true);
        vm.warp(T0 + 1999);
        _expectLatest(1, SEED_ONE, T0, T0 + 1000, T0 + 2000, CoreMine.State.ProofWindow, true);
        // now >= proofDeadline
        vm.warp(T0 + 2000);
        _expectLatest(1, SEED_ONE, T0, T0 + 1000, T0 + 2000, CoreMine.State.Final, true);
        // Many blocks later the seeded epoch is still final, never void.
        vm.roll(FIRST_BLOCK + 5000);
        vm.warp(T0 + 900_000);
        _expectLatest(1, SEED_ONE, T0, T0 + 1000, T0 + 2000, CoreMine.State.Final, true);
    }

    function testTheReadFollowsTheLatestEpochWhileAnEarlierOneIsStillInItsProofWindow() public {
        _startAndFixSeed(HASH_ONE);
        vm.warp(T0 + 1000);
        _start();
        _expectLatest(2, bytes32(0), T0 + 1000, T0 + 2000, T0 + 3000, CoreMine.State.SeedPending, false);
        require(mine.stateOf(1) == CoreMine.State.ProofWindow, "epoch 1 is in its proof window");
        require(mine.stateOf(3) == CoreMine.State.NotStarted, "epoch 3 is not started");
    }

    // ------------------------------------------------------------------ the count of seeded epochs

    function testTheCountRisesByExactlyOneWhenASeedIsFirstFixed() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 1);
        require(mine.seededCount() == 0, "nothing seeded yet");

        miningVm.recordLogs();
        vm.prank(ANYONE);
        mine.advance();
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(mine.seededCount() == 1, "one seeded epoch");
        require(logs.length == 1, "one event");
        require(logs[0].emitter == address(mine), "from the mine");
        require(logs[0].topics[0] == keccak256("SeedFixed(uint256,bytes32)"), "SeedFixed");
        require(logs[0].topics[1] == bytes32(uint256(1)), "for epoch 1");
        require(keccak256(logs[0].data) == keccak256(abi.encode(SEED_ONE)), "with the seed");

        vm.warp(T0 + 1000);
        _startAndFixSeed(HASH_TWO);
        require(mine.seededCount() == 2, "two seeded epochs");
    }

    function testASecondAndAHundredthAdvanceForASeededEpochSucceedAndChangeNothing() public {
        _startAndFixSeed(HASH_ONE);
        bytes32 stored = keccak256(abi.encode(mine.epoch(1)));

        for (uint256 call = 2; call <= 100; call++) {
            // Later blocks, later times and other block hashes make no difference. The calls run
            // through the work window, in which advance has nothing else to do; from the
            // commitment deadline on it starts epoch 2, which the next test covers.
            miningVm.setBlockhash(FIRST_BLOCK, bytes32(call));
            vm.roll(FIRST_BLOCK + call * 2);
            vm.warp(T0 + call * 9);

            miningVm.recordLogs();
            miningVm.record();
            vm.prank(address(uint160(0xC000 + call)));
            require(mine.advance() == CoreMine.Step.Nothing, "nothing to do");
            (, bytes32[] memory written) = miningVm.accesses(address(mine));

            require(written.length == 0, "a repeated call writes no storage");
            require(miningVm.getRecordedLogs().length == 0, "a repeated call emits no event");
            require(mine.seededCount() == 1, "the count stays at one");
            require(mine.epoch(1).seed == SEED_ONE, "the seed stays as first fixed");
            require(keccak256(abi.encode(mine.epoch(1))) == stored, "nothing stored for the epoch changed");
        }
        require(mine.latestEpoch() == 1, "still one epoch");
    }

    function testFurtherAdvancesChangeNoSeededEpochOnceLaterEpochsExist() public {
        _startAndFixSeed(HASH_ONE);
        vm.warp(T0 + 1000);
        _startAndFixSeed(HASH_TWO);
        bytes32 second = keccak256(abi.encode(mine.epoch(2)));

        // Were either seed computed again, these hashes would give other ones.
        miningVm.setBlockhash(FIRST_BLOCK, HASH_TWO);
        miningVm.setBlockhash(FIRST_BLOCK + 1, HASH_ONE);
        vm.roll(FIRST_BLOCK + 9);
        miningVm.recordLogs();
        miningVm.record();
        mine.advance();
        mine.advance();
        (, bytes32[] memory written) = miningVm.accesses(address(mine));

        require(written.length == 0 && miningVm.getRecordedLogs().length == 0, "nothing written, nothing emitted");
        require(mine.seededCount() == 2, "the count stays at two");
        require(mine.epoch(1).seed == SEED_ONE && keccak256(abi.encode(mine.epoch(2))) == second, "seeds unchanged");
    }

    function testAVoidEpochNeverAddsToTheCount() public {
        _start();
        miningVm.setBlockhash(FIRST_BLOCK, HASH_ONE);
        vm.roll(FIRST_BLOCK + 1);
        vm.warp(T0 + 1000);
        require(mine.stateOf(1) == CoreMine.State.Void && mine.seededCount() == 0, "a void epoch is not counted");

        _startAndFixSeed(HASH_TWO);
        require(mine.seededCount() == 1, "only the seeded epoch is counted");

        // The void epoch's starting block still has a readable hash, and no later call uses it.
        for (uint256 attempt = 0; attempt < 5; attempt++) {
            vm.roll(FIRST_BLOCK + 3 + attempt);
            vm.warp(T0 + 1000 + attempt * 200);
            mine.advance();
            require(mine.epoch(1).seed == bytes32(0), "the void epoch has no seed");
            require(mine.seededCount() == 1, "the void epoch still is not counted");
        }
    }

    // ------------------------------------------------------------------ helpers

    /// Start the next epoch in the current block, give that block the hash `startingBlockHash`,
    /// move one block on and fix the seed. Time does not move.
    function _startAndFixSeed(bytes32 startingBlockHash) internal returns (uint256 number) {
        number = _start();
        miningVm.setBlockhash(miningVm.getBlockNumber(), startingBlockHash);
        vm.roll(miningVm.getBlockNumber() + 1);
        _fix();
    }

    /// Send `advance()` where a start is due, and return the number of the epoch it started.
    function _start() internal returns (uint256 number) {
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts the next epoch");
        return mine.latestEpoch();
    }

    /// Send `advance()` where the latest epoch's seed is waiting.
    function _fix() internal {
        require(mine.advance() == CoreMine.Step.FixSeed, "advance fixes the waiting seed");
    }

    /// Whether advance would start the next epoch in the executing block.
    function _startIsDue() internal view returns (bool) {
        (,,,,,, CoreMine.Step due) = mine.latest();
        return due == CoreMine.Step.StartEpoch;
    }

    struct Latest {
        uint256 number;
        bytes32 seed;
        uint256 start;
        uint256 commitDeadline;
        uint256 proofDeadline;
        CoreMine.State state;
        CoreMine.Step due;
    }

    function _expectLatest(
        uint256 number,
        bytes32 seed,
        uint256 start,
        uint256 commitDeadline,
        uint256 proofDeadline,
        CoreMine.State state,
        bool nextCanStart
    ) internal view {
        Latest memory read;
        (read.number, read.seed, read.start, read.commitDeadline, read.proofDeadline, read.state, read.due) =
            mine.latest();
        require(read.number == number, "latest: number");
        require(read.seed == seed, "latest: seed");
        require(read.start == start, "latest: start");
        require(read.commitDeadline == commitDeadline, "latest: commitment deadline");
        require(read.proofDeadline == proofDeadline, "latest: proof deadline");
        require(read.state == state, "latest: state");
        require((read.due == CoreMine.Step.StartEpoch) == nextCanStart, "latest: whether the next epoch can start");
        require(mine.stateOf(number) == state, "stateOf agrees");
        require(_startIsDue() == nextCanStart, "the read of what is due agrees");
    }
}
