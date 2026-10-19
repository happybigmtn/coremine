// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {MineOnALayerTheTestSets} from "./AdvanceMine.sol";

/// @notice A cheatcode these tests need beyond `test/Vm.sol` and `MiningVm.sol`: reading a storage
/// slot of the mine. Same cheatcode address.
interface SlotVm {
    function load(address target, bytes32 slot) external view returns (bytes32 value);
}

SlotVm constant slotVm = SlotVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Advance (specification annex `token-and-mining.md`, section 3.2, and annex
/// `decentralized-operation.md`, sections 4.1 and 9.3): the step every state-changing entry point
/// of the mine runs first, which starts the epoch that is due or fixes the seed that is waiting,
/// never fails the call that carried it, and is undone with a single-item call that is refused.
///
/// The mine is built over a chain layer whose block reference and block hash the test sets, and
/// is placed at the address the published vectors use
/// (`docs/specs/perp-mining-vectors/vectors.json`, chain 31337), so expected seeds and digests
/// are the published ones. The layer's references are far from the local node's block numbers.
/// Short test values; the modulus is the test modulus, whose factors are published, and a test on
/// it never validates the setup assumption.
contract PrrpMineAdvanceTest {
    address constant VECTOR_MINE = 0xA1A2A3a4A5A6A7A8a9aAabaCAdaEaFB0B1b2B3B4;

    uint256 constant T0 = 1_000_000;
    uint256 constant NODE_BLOCK = 500;
    uint256 constant LAYER_BLOCK = 9_000_000;

    address constant ANYONE = address(0xA11CE);
    address constant SOMEONE_ELSE = address(0xB0B);

    // vectors.json, epochs[0] and epochs[1]: starting-block hashes, seeds and initial digests.
    bytes32 constant HASH_ONE = 0x773a9888ae2b0be2587f518d84d6db6e0802fbed0d75341f640f303fce3572a3;
    bytes32 constant HASH_TWO = 0xfec2577a35c34f831916468a8b60f8b688d5777a4b25832297cc9481c6515aa1;
    bytes32 constant SEED_ONE = 0x6d33ee1a3146c315881bedec8b9f531b68e960bb9af31ee673bff2f89d10dfa6;
    bytes32 constant DIGEST_ONE = 0x354d7b1f0b62e090abe3a51ccbc7fc5e8ad8f90553dfabc95564a61976ef0b96;
    bytes32 constant DIGEST_TWO = 0xb4e84fa852758496adb8d540a9237c403df536f93990bb27a4da0b24d0365c13;
    // Reference model: seed(mine, 2, SEED_ONE, initial_digest(mine, 1), HASH_TWO), as in `CoreMine.t.sol`.
    bytes32 constant SEED_TWO_AFTER_AN_EMPTY_EPOCH = 0x0b2116437944d04f1ebc23750ab1e8cfadc1e87ffe231f719cba5baf559ef3b9;

    // vectors.json, epochs[0].records: two arbitrary values and the digest of epoch 1 after the
    // first is recorded as a direct commitment.
    bytes32 constant VALUE_A = 0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa;
    bytes32 constant VALUE_B = 0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb;
    bytes32 constant AFTER_DIRECT_A = 0xd7170c2b09e3da5842f0308d0cd283c2dc0cce6f721d94fd2faa06ea083847bc;

    bytes32 constant EPOCH_STARTED = keccak256("EpochStarted(uint256,uint256,uint256,uint256,uint256)");
    bytes32 constant SEED_FIXED = keccak256("SeedFixed(uint256,bytes32)");

    MineOnALayerTheTestSets mine;

    function setUp() public {
        vm.chainId(31337);
        bytes memory modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        uint256[7] memory values = [uint256(1000), 1000, 1000, 41_666_666666666666666666, 3, 8, T0];
        MineOnALayerTheTestSets built = new MineOnALayerTheTestSets(modulus, values);
        vm.etch(VECTOR_MINE, address(built).code);
        mine = MineOnALayerTheTestSets(VECTOR_MINE);
        vm.roll(NODE_BLOCK);
        vm.warp(T0);
        mine.setLayerReference(LAYER_BLOCK);
    }

    // ------------------------------------------------------------------ advance()

    function testAdvanceStartsTheEpochThatIsDueAndTheStartStands() public {
        miningVm.recordLogs();
        vm.prank(ANYONE);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance reports the start");
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(mine.latestEpoch() == 1, "epoch 1 exists");
        require(mine.stateOf(1) == CoreMine.State.SeedPending, "and waits for its seed");
        require(logs.length == 1 && logs[0].topics[0] == EPOCH_STARTED, "one event: the start");
        require(logs[0].topics[1] == bytes32(uint256(1)), "of epoch 1");
        require(
            keccak256(logs[0].data) == keccak256(abi.encode(uint256(9_000_000), T0, T0 + 1000, T0 + 2000)),
            "with the layer's reference, the start and both deadlines"
        );
    }

    // ------------------------------------------------------------------ a commitment or a root sent alone

    /// Epoch 1 has its seed and its commitment deadline has passed; nobody has started epoch 2.
    function testACommitmentSentAloneWhenAStartIsDueIsRefusedAndNoEpochStarts() public {
        _seedEpochOneAndPassItsCommitmentDeadline();
        _requireRefusedAndNothingStarted(abi.encodeCall(CoreMine.recordCommitment, (2, VALUE_A)));
        require(!mine.commitmentRecorded(2, VALUE_A), "nothing recorded");
    }

    function testARootSentAloneWhenAStartIsDueIsRefusedAndNoEpochStarts() public {
        _seedEpochOneAndPassItsCommitmentDeadline();
        _requireRefusedAndNothingStarted(abi.encodeCall(CoreMine.recordRoot, (2, VALUE_B)));
        require(!mine.rootRecorded(2, VALUE_B), "nothing recorded");
    }

    /// The rule (annex `decentralized-operation.md`, section 4.1, "A refused single-item call
    /// undoes its advance"): a refused single-item call undoes the advance it carried. A build
    /// in which a refused `recordCommitment` leaves a started epoch behind, or a fixed seed,
    /// fails here, whether it fails the call and keeps the start or reports the refusal without
    /// failing.
    function testARefusedSingleItemCallUndoesTheAdvanceItCarried() public {
        // The start it carried. Whatever epoch the refused call names: the one that would have
        // started, the one that is over, one far ahead, or none.
        _seedEpochOneAndPassItsCommitmentDeadline();
        bytes32 before = _everythingStored();
        uint256[4] memory named = [uint256(2), 1, 7, 0];
        for (uint256 i = 0; i < named.length; i++) {
            (bool ok,) = address(mine).call(abi.encodeCall(CoreMine.recordCommitment, (named[i], VALUE_A)));
            require(!ok, "the refused call fails as a whole");
            require(mine.latestEpoch() == 1, "the start it carried is undone");
            require(_everythingStored() == before, "a refused call changes nothing");
            (ok,) = address(mine).call(abi.encodeCall(CoreMine.recordRoot, (named[i], VALUE_B)));
            require(!ok, "the refused root fails as a whole");
            require(_everythingStored() == before, "a refused root changes nothing");
        }

        // The seed fix it carried. Epoch 2 is started by `advance()` and waits for its seed; a
        // call in a later block that names another epoch would fix that seed and is then refused.
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 2");
        mine.setLayerHash(layerBlock, HASH_TWO);
        _nextLayerBlock();
        before = _everythingStored();
        named = [uint256(1), 3, 0, 99];
        for (uint256 i = 0; i < named.length; i++) {
            (bool ok,) = address(mine).call(abi.encodeCall(CoreMine.recordCommitment, (named[i], VALUE_A)));
            require(!ok, "the refused call fails as a whole");
            require(mine.epoch(2).seed == bytes32(0) && mine.seededCount() == 1, "the seed fix it carried is undone");
            require(_everythingStored() == before, "a refused call changes nothing");
        }

        // The same call for the epoch that is waiting succeeds, and then the seed fix lasts.
        mine.recordCommitment(2, VALUE_A);
        require(mine.epoch(2).seed == SEED_TWO_AFTER_AN_EMPTY_EPOCH && mine.seededCount() == 2, "the seed stands");
    }

    function testAfterAdvanceStartsTheEpochACommitmentInTheSameBlockIsRefusedAndTheStartStays() public {
        _seedEpochOneAndPassItsCommitmentDeadline();
        vm.prank(ANYONE);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 2");

        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 2));
        vm.prank(SOMEONE_ELSE);
        mine.recordCommitment(2, VALUE_A);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 2));
        mine.recordRoot(2, VALUE_B);

        require(mine.latestEpoch() == 2, "the start made by advance() stays");
        CoreMine.Epoch memory second = mine.epoch(2);
        require(second.start == T0 + 1000 && second.startBlock == layerBlock, "as it was stored");
        require(second.seed == bytes32(0) && second.digest == DIGEST_TWO, "no seed, the initial digest");
        require(!mine.commitmentRecorded(2, VALUE_A) && !mine.rootRecorded(2, VALUE_B), "nothing recorded");
    }

    function testACommitmentSentAloneInALaterBlockFixesTheWaitingSeedAndRecords() public {
        mine.advance();
        mine.setLayerHash(layerBlock, HASH_ONE);
        _nextLayerBlock();
        require(mine.stateOf(1) == CoreMine.State.SeedPending && mine.seededCount() == 0, "the seed is waiting");

        miningVm.recordLogs();
        vm.prank(ANYONE);
        mine.recordCommitment(1, VALUE_A);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(mine.epoch(1).seed == SEED_ONE && mine.seededCount() == 1, "the published seed, counted once");
        require(mine.commitmentRecorded(1, VALUE_A), "the commitment is recorded");
        require(mine.epoch(1).digest == AFTER_DIRECT_A, "with the published digest");
        require(logs.length == 2, "two events");
        require(logs[0].topics[0] == SEED_FIXED, "advance first: the seed");
        require(logs[1].topics[0] == keccak256("CommitmentRecorded(uint256,bytes32,bytes32)"), "then the record");
    }

    function testARootSentAloneInALaterBlockFixesTheWaitingSeedAndRecords() public {
        mine.advance();
        mine.setLayerHash(layerBlock, HASH_ONE);
        _nextLayerBlock();

        miningVm.recordLogs();
        vm.prank(SOMEONE_ELSE);
        mine.recordRoot(1, VALUE_B);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(mine.epoch(1).seed == SEED_ONE && mine.seededCount() == 1, "the published seed, counted once");
        require(mine.rootRecorded(1, VALUE_B) && !mine.commitmentRecorded(1, VALUE_B), "the root is recorded as a root");
        // Reference model: Records(mine, 1), record_root(bb..bb).
        require(
            mine.epoch(1).digest == 0xbdc1a602763a1ec08a11ff833edb6e41638b401ec14b2f06797f5ad17af27036,
            "with the reference model's digest"
        );
        require(logs.length == 2, "two events");
        require(logs[0].topics[0] == SEED_FIXED, "advance first: the seed");
        require(logs[1].topics[0] == keccak256("RootRecorded(uint256,bytes32,bytes32)"), "then the record");
    }

    /// The second block after the commitment deadline: the first carried `advance()`, which
    /// started epoch 2, and in this one a commitment fixes the seed of epoch 2 and is recorded.
    function testACommitmentInTheBlockAfterTheStartFixesTheSeedOfTheNewEpochAndRecordsInOneCall() public {
        _seedEpochOneAndPassItsCommitmentDeadline();
        mine.advance();
        mine.setLayerHash(layerBlock, HASH_TWO);
        _nextLayerBlock();

        mine.recordCommitment(2, VALUE_A);
        require(mine.epoch(2).seed == SEED_TWO_AFTER_AN_EMPTY_EPOCH, "the reference model's seed of epoch 2");
        require(mine.commitmentRecorded(2, VALUE_A) && mine.stateOf(2) == CoreMine.State.WorkWindow, "recorded");
    }

    // ------------------------------------------------------------------ a hash the chain layer cannot give

    bytes32 constant ADVANCE_SKIPPED = keccak256("AdvanceSkipped(uint8)");

    function testAZeroHashIsSkippedWithItsReasonAndTheCallCompletes() public {
        _requireSkipped(MineOnALayerTheTestSets.Reply.Hash, CoreMine.SkipReason.ZeroHash);
    }

    function testAHashTheLayerCannotReadIsSkippedWithItsReasonAndTheCallCompletes() public {
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);
        _requireSkipped(MineOnALayerTheTestSets.Reply.Fails, CoreMine.SkipReason.NoHash);
    }

    function testAnEmptyReplyIsSkippedAsNoHashAndTheCallCompletes() public {
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);
        _requireSkipped(MineOnALayerTheTestSets.Reply.Empty, CoreMine.SkipReason.NoHash);
    }

    function testAMalformedReplyIsSkippedWithItsReasonAndTheCallCompletes() public {
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);
        _requireSkipped(MineOnALayerTheTestSets.Reply.FiveBytes, CoreMine.SkipReason.MalformedReply);
    }

    /// An unreadable hash stops only the seed. A commitment for the waiting epoch goes on to its
    /// own check and is refused there, with the refusal of an epoch that has no seed.
    function testWithNoUsableHashACommitmentGoesOnToItsOwnWorkAndIsRefusedThere() public {
        mine.advance();
        mine.setLayerReply(MineOnALayerTheTestSets.Reply.Fails);
        _nextLayerBlock();
        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 1));
        mine.recordCommitment(1, VALUE_A);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 1));
        mine.recordRoot(1, VALUE_B);
        require(mine.epoch(1).seed == bytes32(0) && mine.epoch(1).digest == DIGEST_ONE, "nothing stored");
    }

    /// A hash that becomes readable in time is used: a skip stops nothing later.
    function testASkippedSeedIsFixedByALaterCallOnceTheHashCanBeRead() public {
        mine.advance();
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);
        mine.setLayerReply(MineOnALayerTheTestSets.Reply.Fails);
        _nextLayerBlock();
        require(mine.advance() == CoreMine.Step.Nothing, "skipped");

        mine.setLayerReply(MineOnALayerTheTestSets.Reply.Hash);
        _nextLayerBlock();
        mine.recordCommitment(1, VALUE_A);
        require(mine.epoch(1).seed == SEED_ONE && mine.epoch(1).digest == AFTER_DIRECT_A, "the published seed and digest");
    }

    /// A layer whose reference number is below the starting block's fails no call either: the
    /// executing block is not later than the starting block, so there is nothing to do.
    function testAReferenceBelowTheStartingBlocksFailsNoCall() public {
        mine.advance();
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);
        mine.setLayerReference(LAYER_BLOCK - 1);

        (bool ok, bytes memory answer) = address(mine).call(abi.encodeCall(CoreMine.advance, ()));
        require(ok && abi.decode(answer, (CoreMine.Step)) == CoreMine.Step.Nothing, "advance completes and does nothing");
        require(mine.stateOf(1) == CoreMine.State.SeedPending, "the state read answers");
        (,,,,,, CoreMine.Step due) = mine.latest();
        require(due == CoreMine.Step.Nothing, "and so does latest()");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 1));
        mine.recordCommitment(1, VALUE_A);
    }

    /// Epoch 1 is started and its starting block's hash is answered as `reply` says. A later
    /// `advance()` completes, emits `AdvanceSkipped` with `reason` and fixes nothing, as often as
    /// it is sent; the epoch then becomes void by the existing rule, and the next call starts
    /// epoch 2, whose seed is the reference model's for an epoch after no seeded epoch.
    function _requireSkipped(MineOnALayerTheTestSets.Reply reply, CoreMine.SkipReason reason) internal {
        mine.advance();
        mine.setLayerReply(reply);
        bytes32 before = _everythingStored();

        for (uint256 call = 0; call < 3; call++) {
            _nextLayerBlock();
            (,,,,, CoreMine.State state, CoreMine.Step due) = mine.latest();
            require(state == CoreMine.State.SeedPending, "the seed is still waiting");
            require(due == CoreMine.Step.Nothing, "latest() reports that advance would do nothing");

            miningVm.recordLogs();
            vm.prank(call == 0 ? ANYONE : SOMEONE_ELSE);
            (bool ok, bytes memory answer) = address(mine).call(abi.encodeCall(CoreMine.advance, ()));
            MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

            require(ok, "the call completes");
            require(abi.decode(answer, (CoreMine.Step)) == CoreMine.Step.Nothing, "and reports that nothing was done");
            require(logs.length == 1 && logs[0].emitter == address(mine), "one event from the mine");
            require(logs[0].topics.length == 1 && logs[0].topics[0] == ADVANCE_SKIPPED, "AdvanceSkipped");
            require(keccak256(logs[0].data) == keccak256(abi.encode(reason)), "with the reason");
            require(_everythingStored() == before, "nothing is fixed and nothing else changes");
        }

        // The existing rule: no seed once more than 256 blocks have passed since the start.
        mine.setLayerReference(LAYER_BLOCK + 256);
        require(mine.stateOf(1) == CoreMine.State.SeedPending, "pending in the last block that could read the hash");
        mine.setLayerReference(LAYER_BLOCK + 257);
        layerBlock = LAYER_BLOCK + 257;
        require(mine.stateOf(1) == CoreMine.State.Void, "void by the existing rule");

        miningVm.recordLogs();
        require(mine.advance() == CoreMine.Step.StartEpoch, "the next call starts a new epoch");
        MiningVm.Log[] memory started = miningVm.getRecordedLogs();
        require(started.length == 1 && started[0].topics[0] == EPOCH_STARTED, "one event: the start, no skip");
        require(mine.latestEpoch() == 2 && mine.seededCount() == 0, "epoch 2, and the void epoch is not counted");

        mine.setLayerReply(MineOnALayerTheTestSets.Reply.Hash);
        mine.setLayerHash(layerBlock, HASH_TWO);
        _nextLayerBlock();
        require(mine.advance() == CoreMine.Step.FixSeed, "the new epoch's seed is fixed");
        // Reference model: seed(mine, 2, zero, initial_digest(mine, 0), HASH_TWO), as in `CoreMine.t.sol`.
        require(
            mine.epoch(2).seed == 0x1a869ceb20e96185b349d7a42f9de02948b1b31ea453f5f390d4ee3d3ff455d8,
            "the seed of epoch 2 after a void epoch 1"
        );
    }

    // ------------------------------------------------------------------ what an epoch stores, and the reads

    /// Annex `decentralized-operation.md`, section 9.3: the start is a 64-bit time and the
    /// starting block's reference number is kept in 64 bits. The reference here is above 2^32
    /// (Elysium passes 2^32 after about 21.8 years), and so is the time.
    function testTheStartAndTheBlockReferenceAreStoredIn64Bits() public {
        uint256 atReference = 1_000_000_000_000; // about 2^39.9
        uint256 time = 20_000_000_000; // about 2^34.2
        mine.setLayerReference(atReference);
        vm.warp(time);

        miningVm.record();
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 1");
        (, bytes32[] memory written) = miningVm.accesses(address(mine));

        // The two fields are 64 bits wide in what the mine returns: these lines do not compile
        // against a wider field.
        CoreMine.Epoch memory first = mine.epoch(1);
        uint64 startBlock = first.startBlock;
        uint64 start = first.start;
        require(startBlock == 1_000_000_000_000, "the reference number above 2^32, whole");
        require(start == 20_000_000_000, "the start above 2^32, whole");
        require(first.commitDeadline == 20_000_001_000, "commitment deadline is start + W");
        require(first.proofDeadline == 20_000_002_000, "proof deadline is start + W + P");

        // And in what the mine stores: one storage slot written by the start holds both, each in
        // 64 bits, and nothing else.
        bool together;
        for (uint256 i = 0; i < written.length; i++) {
            uint256 held = uint256(slotVm.load(address(mine), written[i]));
            if (held == (atReference | (time << 64)) || held == (time | (atReference << 64))) together = true;
        }
        require(together, "the start and the reference share one slot, 64 bits each");

        // The rules that use them hold at this height: the seed in a later block, void after 256.
        uint256 started = miningVm.snapshotState();
        mine.setLayerHash(atReference, HASH_ONE);
        mine.setLayerReference(atReference + 256);
        require(mine.advance() == CoreMine.Step.FixSeed && mine.epoch(1).seed == SEED_ONE, "the published seed");
        miningVm.revertToState(started);
        mine.setLayerReference(atReference + 257);
        require(mine.stateOf(1) == CoreMine.State.Void, "void once 257 blocks have passed");
    }

    function testLatestReportsWhatAdvanceWouldDoNow() public {
        vm.warp(T0 - 1);
        _requireDue(0, CoreMine.State.NotStarted, CoreMine.Step.Nothing);
        require(mine.advance() == CoreMine.Step.Nothing && mine.latestEpoch() == 0, "and advance does nothing");
        vm.warp(T0);
        _requireDue(0, CoreMine.State.NotStarted, CoreMine.Step.StartEpoch);
        require(mine.advance() == CoreMine.Step.StartEpoch, "and advance starts epoch 1");

        // The starting block: the seed cannot be fixed yet.
        mine.setLayerHash(layerBlock, HASH_ONE);
        _requireDue(1, CoreMine.State.SeedPending, CoreMine.Step.Nothing);
        require(mine.advance() == CoreMine.Step.Nothing && mine.seededCount() == 0, "and advance does nothing");
        _nextLayerBlock();
        _requireDue(1, CoreMine.State.SeedPending, CoreMine.Step.FixSeed);
        require(mine.advance() == CoreMine.Step.FixSeed, "and advance fixes the seed");

        // The work window, to its last second.
        _nextLayerBlock();
        vm.warp(T0 + 999);
        _requireDue(1, CoreMine.State.WorkWindow, CoreMine.Step.Nothing);
        require(mine.advance() == CoreMine.Step.Nothing && mine.latestEpoch() == 1, "and advance does nothing");
        vm.warp(T0 + 1000);
        _requireDue(1, CoreMine.State.ProofWindow, CoreMine.Step.StartEpoch);
        vm.warp(T0 + 2000);
        _requireDue(1, CoreMine.State.Final, CoreMine.Step.StartEpoch);
        require(mine.advance() == CoreMine.Step.StartEpoch, "and advance starts epoch 2");

        // Epoch 2 is left without a seed until it is void: a start is due at once.
        mine.setLayerHash(layerBlock, HASH_TWO);
        mine.setLayerReference(layerBlock + 256);
        _requireDue(2, CoreMine.State.SeedPending, CoreMine.Step.FixSeed);
        mine.setLayerReference(layerBlock + 257);
        _requireDue(2, CoreMine.State.Void, CoreMine.Step.StartEpoch);
        require(mine.advance() == CoreMine.Step.StartEpoch && mine.latestEpoch() == 3, "and advance starts epoch 3");
    }

    /// The version a miner, a client or a relayer compares with the one it was built for.
    function testTheInterfaceVersionReadsBackAsTheCompiledConstant() public view {
        require(mine.INTERFACE_VERSION() == 2, "interface version 2");
        (bool ok, bytes memory answer) = address(mine).staticcall(abi.encodeWithSignature("INTERFACE_VERSION()"));
        require(ok && answer.length == 32 && abi.decode(answer, (uint256)) == 2, "read by its name from the chain");
    }

    function _requireDue(uint256 number, CoreMine.State state, CoreMine.Step due) internal view {
        (uint256 latestNumber,,,,, CoreMine.State latestState, CoreMine.Step latestDue) = mine.latest();
        require(latestNumber == number, "latest: number");
        require(latestState == state, "latest: state");
        require(latestDue == due, "latest: what advance would do now");
    }

    // ------------------------------------------------------------------ helpers

    uint256 layerBlock = LAYER_BLOCK;

    function _nextLayerBlock() internal {
        layerBlock += 1;
        mine.setLayerReference(layerBlock);
    }

    /// Epoch 1 is started and seeded with the published hash, records nothing, and its
    /// commitment deadline is reached in a later block. Nobody has started epoch 2.
    function _seedEpochOneAndPassItsCommitmentDeadline() internal {
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 1");
        mine.setLayerHash(layerBlock, HASH_ONE);
        _nextLayerBlock();
        require(mine.advance() == CoreMine.Step.FixSeed, "advance fixes the seed of epoch 1");
        require(mine.epoch(1).seed == SEED_ONE, "the published seed");
        _nextLayerBlock();
        vm.warp(T0 + 1000);
    }

    /// `call` is refused with `seed_not_available` for epoch 2 and fails as a whole; afterwards
    /// no new epoch exists, `latest()` still reports epoch 1 and that a start is due, and the
    /// transaction emitted no `EpochStarted` event.
    function _requireRefusedAndNothingStarted(bytes memory call) internal {
        bytes32 before = _everythingStored();
        vm.prank(ANYONE);
        (bool ok, bytes memory reply) = address(mine).call(call);

        // The call is the whole transaction and it failed, so the chain keeps none of its events:
        // no `EpochStarted` is in its receipt. (The test node's log recorder cannot show this,
        // because it also returns what a failed call emitted before it failed.
        // `scripts/perp_mine_advance_local_receipts.sh` sends the same transaction on a local
        // chain and prints its receipt: status 0 and no events.)
        require(!ok, "the whole call fails");
        require(
            keccak256(reply) == keccak256(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 2)),
            "refused with seed_not_available for the epoch that would have started"
        );

        require(mine.latestEpoch() == 1, "no new epoch exists");
        (uint256 number, bytes32 seed,,,, CoreMine.State state, CoreMine.Step due) = mine.latest();
        require(number == 1 && seed == SEED_ONE, "latest() still reports epoch 1");
        require(state == CoreMine.State.ProofWindow, "in its proof window");
        require(due == CoreMine.Step.StartEpoch, "and that a start is due");
        require(mine.stateOf(2) == CoreMine.State.NotStarted, "epoch 2 is not started");
        require(_everythingStored() == before, "the refused call changed nothing");
    }

    /// A fingerprint of what the mine stores for the epochs up to the fourth and of its counts.
    function _everythingStored() internal view returns (bytes32) {
        return keccak256(
            abi.encode(
                mine.latestEpoch(), mine.seededCount(), mine.epoch(1), mine.epoch(2), mine.epoch(3), mine.epoch(4)
            )
        );
    }
}
