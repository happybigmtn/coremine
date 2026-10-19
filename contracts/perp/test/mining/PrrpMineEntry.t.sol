// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {MineEntry} from "./MineEntry.sol";

/// @notice `mine(commitment, proof, collections)`: one transaction that collects, proves and
/// commits (specification annex `token-and-mining.md`, section 3.8; annex
/// `decentralized-operation.md`, sections 9.1 and 9.4). In order: advance; each collection; the
/// proof; the commitment. Each part is optional, and each item succeeds or is skipped by itself.
///
/// The mine is the HyperEVM build, at the address the published vectors use, with its token.
/// Epoch 2 holds four verified claims, each made with a tip of 20 PRRP for a payee of its own,
/// so its reward is the first-era budget of 41,666.666666666666666666 PRRP divided by four:
/// 10,416.666666666666666666 PRRP, of which 10,396.666666666666666666 for the recipient. The
/// proofs are of short computations on the test modulus. Nothing here says anything about the
/// real modulus, the real workload or the setup assumption.
contract PrrpMineEntryTest is MineEntry {
    uint256 constant REWARD_OF_FOUR = 10_416_666666666666666666;
    uint256 constant TO_RECIPIENT_OF_FOUR = 10_396_666666666666666666;

    Short short;
    Later later;

    function setUp() public {
        _readVectors();
        _build(SHORT_SQUARINGS, SHORT_ROUNDS, B, H);
        short = _readShortProofs();
        Later memory read = _reachEpochThree("short", SHORT_SQUARINGS, SHORT_ROUNDS, _shortEarlier(short));
        later.recipients = read.recipients;
        later.results = read.results;
        later.proofValues = read.proofValues;
        later.hints = read.hints;
        later.fingerprints = read.fingerprints;
        for (uint256 i = 0; i < read.earlier.length; i++) {
            later.earlier.push(read.earlier[i]);
        }
    }

    /// Epoch 3 with the commitment of its proof `index` recorded, then the first second after
    /// its commitment deadline: epoch 2 is final, epoch 3 is in its proof window, and the start
    /// of epoch 4 is due and has not happened.
    function _reachTheProofWindowOfEpochThree(uint256 index, uint256 tip, address payee)
        internal
        returns (CoreMine.Proof memory proof)
    {
        bytes32 commitment;
        (proof, commitment) = _later(later, index, tip, payee);
        mine.recordCommitment(PROVEN, commitment);
        vm.warp(THREE_PROOFS_OPEN);
        require(mine.latestEpoch() == PROVEN, "epoch 4 has not started");
    }

    /// The same, then epoch 4 started and seeded: it is in its work window.
    function _threeEpochsSideBySide(uint256 index, uint256 tip, address payee)
        internal
        returns (CoreMine.Proof memory proof)
    {
        proof = _reachTheProofWindowOfEpochThree(index, tip, payee);
        _startAndFixSeed(HASH_FOUR);
        require(mine.stateOf(EPOCH) == CoreMine.State.Final, "epoch 2 is final");
        require(mine.stateOf(PROVEN) == CoreMine.State.ProofWindow, "epoch 3 is in its proof window");
        require(mine.stateOf(LATEST) == CoreMine.State.WorkWindow, "epoch 4 is in its work window");
    }

    function _aCommitmentForEpochFour() internal pure returns (CoreMine.Commitment memory) {
        return CoreMine.Commitment(LATEST, keccak256("a commitment for epoch 4"));
    }

    /// The file's first proof for epoch 3 with no tip and no payee.
    function _firstLater() internal view returns (CoreMine.Proof memory proof) {
        (proof,) = _later(later, 0, 0, address(0));
    }

    function _paidOfEpochTwo(uint256 i) internal view returns (bool) {
        return token.balanceOf(later.earlier[i].recipient) == TO_RECIPIENT_OF_FOUR
            && token.balanceOf(_payeeOf(i)) == EARLIER_TIP
            && _stateOfClaim(EPOCH, later.earlier[i].recipient) == CoreMine.ClaimState.Collected;
    }

    function _unpaidOfEpochTwo(uint256 i) internal view returns (bool) {
        return token.balanceOf(later.earlier[i].recipient) == 0 && token.balanceOf(_payeeOf(i)) == 0
            && _stateOfClaim(EPOCH, later.earlier[i].recipient) == CoreMine.ClaimState.Verified;
    }

    function _verifiedInEpochThree(address recipient) internal view returns (bool) {
        return _stateOfClaim(PROVEN, recipient) == CoreMine.ClaimState.Verified;
    }

    // ------------------------------------------------------------------ all three parts

    /// One call near the end of the work window of the latest epoch, 4: a collection for epoch
    /// 2, a proof for epoch 3 and a commitment for epoch 4. All three complete.
    function testOneCallCollectsForAnOlderEpochProvesForThePreviousOneAndCommitsForTheLatest() public {
        CoreMine.Proof memory proof = _threeEpochsSideBySide(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();

        Parts memory parts = _mine(commitment, proof, _oneCollection(EPOCH, later.earlier[0].recipient), 0);

        require(parts.succeeded, "the call succeeds");
        require(_isDone(parts.collections[0]) && _paidOfEpochTwo(0), "the reward of epoch 2 is collected");
        require(token.totalSupply() == REWARD_OF_FOUR, "one reward was created, in its two parts");
        require(_isDone(parts.proof) && _verifiedInEpochThree(proof.recipient), "the proof for epoch 3 is verified");
        require(mine.epoch(PROVEN).count == 1, "one verified claim in epoch 3");
        require(
            _isDone(parts.commitment) && mine.commitmentRecorded(LATEST, commitment.commitment),
            "the commitment for epoch 4 is recorded"
        );
    }

    /// The same call with each part left out in turn: the other two complete, and the part left
    /// out is neither run nor reported. Then each part by itself.
    function testWithEachPartOmittedInTurnTheOthersComplete() public {
        CoreMine.Proof memory proof = _threeEpochsSideBySide(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();
        CoreMine.Collection[] memory items = _oneCollection(EPOCH, later.earlier[0].recipient);
        bytes32 digest = mine.epoch(LATEST).digest;

        uint256 state = miningVm.snapshotState();
        Parts memory parts = _mine(commitment, proof, _noCollections(), 0);
        require(parts.succeeded && _isDone(parts.proof) && _isDone(parts.commitment), "without a collection");
        require(_verifiedInEpochThree(proof.recipient), "the proof is verified");
        require(mine.commitmentRecorded(LATEST, commitment.commitment), "the commitment is recorded");
        require(_unpaidOfEpochTwo(0) && token.totalSupply() == 0, "and nothing is collected");
        miningVm.revertToState(state);

        state = miningVm.snapshotState();
        parts = _mine(commitment, _noProof(), items, 0);
        require(parts.succeeded && _isDone(parts.collections[0]) && _isDone(parts.commitment), "without a proof");
        require(_paidOfEpochTwo(0), "the reward is collected");
        require(mine.commitmentRecorded(LATEST, commitment.commitment), "the commitment is recorded");
        require(_isAbsent(parts.proof) && mine.epoch(PROVEN).count == 0, "and no proof is run or reported");
        miningVm.revertToState(state);

        state = miningVm.snapshotState();
        parts = _mine(_noCommitment(), proof, items, 0);
        require(parts.succeeded && _isDone(parts.collections[0]) && _isDone(parts.proof), "without a commitment");
        require(_paidOfEpochTwo(0) && _verifiedInEpochThree(proof.recipient), "collected and verified");
        require(_isAbsent(parts.commitment), "and no commitment is run or reported");
        require(mine.epoch(LATEST).digest == digest, "nothing was recorded for epoch 4");
        miningVm.revertToState(state);

        state = miningVm.snapshotState();
        parts = _mine(_noCommitment(), _noProof(), items, 0);
        require(parts.succeeded && _paidOfEpochTwo(0) && mine.epoch(PROVEN).count == 0, "a collection alone");
        require(mine.epoch(LATEST).digest == digest, "with nothing proven and nothing recorded");
        miningVm.revertToState(state);

        state = miningVm.snapshotState();
        parts = _mine(_noCommitment(), proof, _noCollections(), 0);
        require(parts.succeeded && _verifiedInEpochThree(proof.recipient), "a proof alone");
        require(token.totalSupply() == 0 && mine.epoch(LATEST).digest == digest, "with nothing else done");
        miningVm.revertToState(state);

        parts = _mine(commitment, _noProof(), _noCollections(), 0);
        require(parts.succeeded && mine.commitmentRecorded(LATEST, commitment.commitment), "a commitment alone");
        require(token.totalSupply() == 0 && mine.epoch(PROVEN).count == 0, "with nothing else done");
    }

    /// The order of the call, read from the mine's events: advance, here the seed fix of epoch
    /// 4; then the collection; then the proof; then the commitment.
    function testThePartsRunInOrderAdvanceThenCollectionsThenTheProofThenTheCommitment() public {
        CoreMine.Proof memory proof = _reachTheProofWindowOfEpochThree(0, 0, address(0));
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 4 starts");
        miningVm.setBlockhash(miningVm.getBlockNumber(), HASH_FOUR);
        vm.roll(miningVm.getBlockNumber() + 1);

        miningVm.recordLogs();
        mine.mine(_aCommitmentForEpochFour(), proof, _oneCollection(EPOCH, later.earlier[0].recipient));
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        bytes32[4] memory expected = [SEED_FIXED, COLLECTED, CLAIM_VERIFIED, COMMITMENT_RECORDED];
        uint256 next;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].emitter != address(mine)) continue;
            require(next < 4 && logs[i].topics[0] == expected[next], "the mine's events, in the order of the call");
            next++;
        }
        require(next == 4, "all four");
    }

    /// A call with no part is advance and nothing else.
    function testACallWithNoPartAdvancesAndDoesNothingElse() public {
        _reachTheProofWindowOfEpochThree(0, 0, address(0));
        miningVm.recordLogs();
        mine.mine(_noCommitment(), _noProof(), _noCollections());
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        require(logs.length == 1 && logs[0].topics[0] == EPOCH_STARTED, "one event: the start of epoch 4");
        require(mine.latestEpoch() == LATEST, "epoch 4 started");
    }

    // ------------------------------------------------------------------ a part that fails

    /// Collections that cannot be paid, between two that can: each is skipped for the reason a
    /// single `collect` refuses it for, and the others, the proof and the commitment stand.
    function testAFailingCollectionIsSkippedWithItsReasonAndEveryOtherPartStands() public {
        CoreMine.Proof memory proof = _threeEpochsSideBySide(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, later.earlier[1].recipient);
        CoreMine.Collection[] memory items = new CoreMine.Collection[](5);
        items[0] = CoreMine.Collection(EPOCH, STRANGER);
        items[1] = CoreMine.Collection(EPOCH, later.earlier[0].recipient);
        items[2] = CoreMine.Collection(EPOCH, later.earlier[1].recipient);
        items[3] = CoreMine.Collection(PROVEN, proof.recipient);
        items[4] = CoreMine.Collection(EPOCH, later.earlier[2].recipient);

        Parts memory parts = _mine(commitment, proof, items, 0);

        require(parts.succeeded, "the call succeeds");
        require(_isSkippedFor(parts.collections[0], CoreMine.NoVerifiedClaim.selector), "no verified claim");
        require(_isSkippedFor(parts.collections[2], CoreMine.AlreadyCollected.selector), "collected before");
        require(_isSkippedFor(parts.collections[3], CoreMine.EpochNotFinal.selector), "an epoch not yet final");
        require(_isDone(parts.collections[1]) && _paidOfEpochTwo(0), "the first good collection is paid");
        require(_isDone(parts.collections[4]) && _paidOfEpochTwo(2), "and the last");
        require(token.totalSupply() == 3 * REWARD_OF_FOUR, "the one collected before and these two");
        require(_isDone(parts.proof) && _verifiedInEpochThree(proof.recipient), "the proof is verified");
        require(
            _isDone(parts.commitment) && mine.commitmentRecorded(LATEST, commitment.commitment),
            "the commitment is recorded"
        );
    }

    /// A proof that fails, in three ways: its collection and its commitment complete as they do
    /// beside a good proof, and the proof is skipped for the reason a single `prove` gives.
    function testAFailingProofIsSkippedWithItsReasonAndTheCollectionAndTheCommitmentStand() public {
        CoreMine.Proof memory good = _threeEpochsSideBySide(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();
        CoreMine.Collection[] memory items = _oneCollection(EPOCH, later.earlier[0].recipient);

        for (uint256 way = 0; way < 3; way++) {
            uint256 state = miningVm.snapshotState();
            CoreMine.Proof memory proof = _firstLater();
            bytes4 reason;
            uint256 verified;
            if (way == 0) {
                proof.proofValue = _two();
                reason = CoreMine.ProofEquationNotSatisfied.selector;
            } else if (way == 1) {
                proof.result = new bytes(255);
                reason = CoreMine.ResultNot256Bytes.selector;
            } else {
                mine.prove(good);
                reason = CoreMine.ClaimAlreadyVerified.selector;
                verified = 1;
            }
            Parts memory parts = _mine(commitment, proof, items, 0);
            require(parts.succeeded, "the call succeeds though its proof fails");
            require(_isSkippedFor(parts.proof, reason), "the proof is reported as skipped, with the reason");
            require(mine.epoch(PROVEN).count == verified, "and leaves no claim");
            require(_isDone(parts.collections[0]) && _paidOfEpochTwo(0), "the collection is paid");
            require(token.totalSupply() == REWARD_OF_FOUR, "once");
            require(
                _isDone(parts.commitment) && mine.commitmentRecorded(LATEST, commitment.commitment),
                "the commitment is recorded"
            );
            miningVm.revertToState(state);
        }
    }

    /// A commitment that is refused, for an epoch whose work window has closed and for an epoch
    /// not started: the collection and the proof complete, and the commitment is skipped for
    /// the reason a single `recordCommitment` gives.
    function testARefusedCommitmentIsSkippedWithItsReasonAndTheCollectionAndTheProofStand() public {
        CoreMine.Proof memory proof = _threeEpochsSideBySide(0, 0, address(0));
        CoreMine.Collection[] memory items = _oneCollection(EPOCH, later.earlier[0].recipient);
        bytes32 value = keccak256("a commitment that is refused");

        uint256[2] memory epochs = [PROVEN, 9];
        bytes4[2] memory reasons = [CoreMine.WorkWindowClosed.selector, CoreMine.EpochNotStarted.selector];
        for (uint256 way = 0; way < 2; way++) {
            uint256 state = miningVm.snapshotState();
            bytes32 digest = mine.epoch(epochs[way]).digest;
            Parts memory parts = _mine(CoreMine.Commitment(epochs[way], value), proof, items, 0);
            require(parts.succeeded, "the call succeeds though its commitment is refused");
            require(_isSkippedFor(parts.commitment, reasons[way]), "the commitment is skipped, with the reason");
            require(!mine.commitmentRecorded(epochs[way], value), "and is not recorded");
            require(mine.epoch(epochs[way]).digest == digest, "the digest is as it was");
            require(_isDone(parts.collections[0]) && _paidOfEpochTwo(0), "the collection is paid");
            require(_isDone(parts.proof) && _verifiedInEpochThree(proof.recipient), "the proof is verified");
            require(mine.epoch(PROVEN).count == 1, "one verified claim");
            miningVm.revertToState(state);
        }
    }

    /// A commitment already recorded for the epoch is taken again and changes nothing, as a
    /// single `recordCommitment` does: it is not skipped and emits no event.
    function testACommitmentAlreadyRecordedSucceedsAndChangesNothing() public {
        _threeEpochsSideBySide(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();
        mine.recordCommitment(LATEST, commitment.commitment);
        bytes32 digest = mine.epoch(LATEST).digest;

        Parts memory parts = _mine(commitment, _noProof(), _noCollections(), 0);
        require(parts.succeeded && _isAbsent(parts.commitment), "neither recorded anew nor skipped");
        require(mine.epoch(LATEST).digest == digest, "the digest is as it was");
    }

    /// The call with every amount of gas from where all three parts complete down to where none
    /// can start. It never fails; a part is either done or reported as not started for want of
    /// gas, and a part that was not started leaves the parts before it as they were.
    function testAtAnyGasForTheCallEachPartIsDoneOrReportedAsNotStartedAndTheCallNeverFails() public {
        CoreMine.Proof memory proof = _threeEpochsSideBySide(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();
        CoreMine.Collection[] memory items = _oneCollection(EPOCH, later.earlier[0].recipient);
        (uint256 least,) = mine.itemGas();
        uint256 enoughToReport = 3 * mine.itemReserveGas() + 100_000;
        uint256[4] memory seen;
        for (uint256 gasGiven = 3 * least + enoughToReport; gasGiven >= enoughToReport; gasGiven -= 5_000) {
            uint256 state = miningVm.snapshotState();
            Parts memory parts = _mine(commitment, proof, items, gasGiven);
            require(parts.succeeded, "the call does not fail");
            uint256 done;
            if (_isDone(parts.collections[0])) {
                require(_paidOfEpochTwo(0), "a collection reported as paid is paid");
                done++;
            } else {
                require(_isSkippedFor(parts.collections[0], CoreMine.ItemGasBelowMinimum.selector), "not started");
                require(_unpaidOfEpochTwo(0) && token.totalSupply() == 0, "and nothing is created");
            }
            if (_isDone(parts.proof)) {
                require(_verifiedInEpochThree(proof.recipient), "a proof reported as verified has its claim");
                done++;
            } else {
                require(_isSkippedFor(parts.proof, CoreMine.ItemGasBelowMinimum.selector), "not started");
                require(mine.epoch(PROVEN).count == 0, "and no claim is left");
            }
            if (_isDone(parts.commitment)) {
                require(mine.commitmentRecorded(LATEST, commitment.commitment), "a commitment reported is recorded");
                done++;
            } else {
                require(_isSkippedFor(parts.commitment, CoreMine.ItemGasBelowMinimum.selector), "not started");
                require(!mine.commitmentRecorded(LATEST, commitment.commitment), "and nothing is recorded");
            }
            seen[done]++;
            miningVm.revertToState(state);
        }
        require(seen[0] != 0 && seen[1] != 0 && seen[2] != 0 && seen[3] != 0, "from all three done down to none");
    }

    // ------------------------------------------------------------------ advance first

    /// The first call after the commitment deadline of epoch 3. A `recordCommitment` for epoch 4
    /// sent alone is refused and starts nothing. The same commitment inside `mine` is skipped
    /// for the same reason, and the start of epoch 4 stands, with the collection and the proof.
    function testAsTheFirstCallAfterACommitmentDeadlineItStartsTheNextEpochAndItsCommitmentIsSkipped() public {
        CoreMine.Proof memory proof = _reachTheProofWindowOfEpochThree(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();

        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, LATEST));
        mine.recordCommitment(LATEST, commitment.commitment);
        require(mine.latestEpoch() == PROVEN, "a refused commitment sent alone starts no epoch");

        Parts memory parts = _mine(commitment, proof, _oneCollection(EPOCH, later.earlier[0].recipient), 0);

        require(parts.succeeded && parts.epochStarted, "the call starts the next epoch");
        require(mine.latestEpoch() == LATEST, "epoch 4 is the latest");
        require(mine.stateOf(LATEST) == CoreMine.State.SeedPending, "and waits for its seed");
        require(mine.epoch(LATEST).start == THREE_PROOFS_OPEN, "started in this call");
        require(_isDone(parts.collections[0]) && _paidOfEpochTwo(0), "the collection is paid");
        require(_isDone(parts.proof) && _verifiedInEpochThree(proof.recipient), "the proof is verified");
        require(
            _isSkippedFor(parts.commitment, CoreMine.SeedNotAvailable.selector),
            "the commitment is skipped for the new epoch: seed_not_available"
        );
        require(!mine.commitmentRecorded(LATEST, commitment.commitment), "and is not recorded");
    }

    /// A call whose every part is refused, sent when a start is due, still starts the epoch.
    function testACallWhoseEveryPartIsRefusedStillStartsTheEpoch() public {
        _reachTheProofWindowOfEpochThree(0, 0, address(0));
        CoreMine.Proof memory proof = _firstLater();
        proof.proofValue = _two();
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();

        Parts memory parts = _mine(commitment, proof, _oneCollection(EPOCH, STRANGER), 0);

        require(parts.succeeded, "the call succeeds");
        require(_isSkippedFor(parts.collections[0], CoreMine.NoVerifiedClaim.selector), "the collection is skipped");
        require(_isSkippedFor(parts.proof, CoreMine.ProofEquationNotSatisfied.selector), "the proof is skipped");
        require(_isSkippedFor(parts.commitment, CoreMine.SeedNotAvailable.selector), "the commitment is skipped");
        require(token.totalSupply() == 0 && mine.epoch(PROVEN).count == 0, "nothing is created or verified");
        require(parts.epochStarted && mine.latestEpoch() == LATEST, "and the start the call carried stands");
    }

    /// Sent in a block after the start, the call fixes the waiting seed and then records its
    /// commitment for that epoch.
    function testInABlockAfterTheStartItFixesTheWaitingSeedAndItsCommitmentIsRecorded() public {
        CoreMine.Proof memory proof = _reachTheProofWindowOfEpochThree(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 4 starts");
        miningVm.setBlockhash(miningVm.getBlockNumber(), HASH_FOUR);
        vm.roll(miningVm.getBlockNumber() + 1);

        Parts memory parts = _mine(commitment, proof, _oneCollection(EPOCH, later.earlier[0].recipient), 0);

        require(parts.succeeded && parts.seedFixed, "the call fixes the seed of epoch 4");
        require(mine.stateOf(LATEST) == CoreMine.State.WorkWindow, "whose work window is open");
        require(_isDone(parts.collections[0]) && _isDone(parts.proof), "the collection and the proof complete");
        require(
            _isDone(parts.commitment) && mine.commitmentRecorded(LATEST, commitment.commitment),
            "and the commitment for epoch 4 is recorded"
        );
    }

    /// Epoch 4 has started and the hash of its starting block cannot be read. Advance fixes
    /// nothing and says so; the collection for epoch 2 and the proof for epoch 3 still complete,
    /// and the commitment for epoch 4, which has no seed, is skipped. Once the hash can be read,
    /// a later call fixes the seed and records the commitment.
    function testWithTheStartingBlocksHashUnreadableTheCollectionAndTheProofStillComplete() public {
        CoreMine.Proof memory proof = _reachTheProofWindowOfEpochThree(0, 0, address(0));
        CoreMine.Commitment memory commitment = _aCommitmentForEpochFour();
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 4 starts");
        uint256 startBlock = miningVm.getBlockNumber();
        miningVm.setBlockhash(startBlock, bytes32(0));
        vm.roll(startBlock + 1);

        Parts memory parts = _mine(commitment, proof, _oneCollection(EPOCH, later.earlier[0].recipient), 0);

        require(parts.succeeded, "the call succeeds");
        require(parts.advanceSkipped && !parts.seedFixed, "advance fixed nothing and said so");
        require(mine.stateOf(LATEST) == CoreMine.State.SeedPending, "the seed still waits");
        require(_isDone(parts.collections[0]) && _paidOfEpochTwo(0), "the collection for epoch 2 is paid");
        require(_isDone(parts.proof) && _verifiedInEpochThree(proof.recipient), "the proof for epoch 3 is verified");
        require(_isSkippedFor(parts.commitment, CoreMine.SeedNotAvailable.selector), "the commitment is skipped");

        miningVm.setBlockhash(startBlock, HASH_FOUR);
        parts = _mine(commitment, _noProof(), _noCollections(), 0);
        require(parts.succeeded && parts.seedFixed && _isDone(parts.commitment), "then fixed, and recorded");
    }

    // ------------------------------------------------------------------ the tip named in the proof

    /// A proof with a tip of 7 PRRP and no payee, sent inside `mine`: the address to pay is the
    /// sender of that call. Epoch 3 has this one claim, so its reward is the whole budget, and a
    /// collection sent later by someone else creates the tip for that sender and the rest,
    /// 41,659.666666666666666666 PRRP, for the recipient.
    function testAnOpenTipNamedInTheProofPartIsPaidAtTheLaterCollectionToTheSenderOfTheCall() public {
        CoreMine.Proof memory proof = _threeEpochsSideBySide(1, 7 ether, address(0));

        Parts memory parts = _mine(_noCommitment(), proof, _noCollections(), 0);

        require(parts.succeeded && _isDone(parts.proof), "the proof is verified");
        (CoreMine.ClaimState state, uint256 tip, address paidTo) = mine.claim(PROVEN, proof.recipient);
        require(state == CoreMine.ClaimState.Verified && tip == 7 ether, "a verified claim with its tip");
        require(paidTo == SENDER, "the address to pay is the sender of the call, not the mine");

        vm.warp(THREE_PROOFS_CLOSED);
        vm.prank(COLLECTOR);
        mine.collect(PROVEN, proof.recipient);
        require(token.balanceOf(SENDER) == 7 ether, "the tip is created for the sender of the mine call");
        require(token.balanceOf(proof.recipient) == 41_659_666666666666666666, "and the rest for the recipient");
        require(token.balanceOf(COLLECTOR) == 0 && token.balanceOf(address(mine)) == 0, "nobody else is paid");
    }

    /// The same, collected inside a later `mine` sent by a third address: the tip still goes to
    /// the address stored with the claim.
    function testTheTipIsPaidToTheStoredAddressWhoeverSendsTheCollectingCall() public {
        CoreMine.Proof memory proof = _threeEpochsSideBySide(1, 7 ether, address(0));
        _mine(_noCommitment(), proof, _noCollections(), 0);
        vm.warp(THREE_PROOFS_CLOSED);

        vm.prank(COLLECTOR);
        mine.mine(_noCommitment(), _noProof(), _oneCollection(PROVEN, proof.recipient));

        require(token.balanceOf(SENDER) == 7 ether, "the tip is created for the sender of the proving call");
        require(token.balanceOf(proof.recipient) == 41_659_666666666666666666, "and the rest for the recipient");
        require(token.balanceOf(COLLECTOR) == 0, "the sender of the collection receives nothing");
    }

    /// With a payee named, the tip is stored for the payee whoever sends the call; with no tip
    /// and no payee, the zero address is stored and the recipient is paid the whole reward.
    function testANamedPayeeIsStoredAsNamedAndNoTipStoresTheZeroAddress() public {
        uint256 state = miningVm.snapshotState();
        CoreMine.Proof memory proof = _threeEpochsSideBySide(1, 7 ether, PAYEE);
        _mine(_noCommitment(), proof, _noCollections(), 0);
        (, uint256 tip, address paidTo) = mine.claim(PROVEN, proof.recipient);
        require(tip == 7 ether && paidTo == PAYEE, "the named payee");
        vm.warp(THREE_PROOFS_CLOSED);
        mine.collect(PROVEN, proof.recipient);
        require(token.balanceOf(PAYEE) == 7 ether && token.balanceOf(SENDER) == 0, "is paid, and the sender is not");
        miningVm.revertToState(state);
        vm.warp(PROOFS_OPEN);

        proof = _threeEpochsSideBySide(1, 0, address(0));
        _mine(_noCommitment(), proof, _noCollections(), 0);
        (, tip, paidTo) = mine.claim(PROVEN, proof.recipient);
        require(tip == 0 && paidTo == address(0), "no tip and nobody to pay");
        vm.warp(THREE_PROOFS_CLOSED);
        mine.collect(PROVEN, proof.recipient);
        require(token.balanceOf(proof.recipient) == B && token.balanceOf(SENDER) == 0, "the whole reward");
    }

    // ------------------------------------------------------------------ the limit, and the inner call

    /// The largest number of collections is the chain layer's. A call with one more is refused
    /// as a whole, before advance, so it starts no epoch; a call at the limit is taken.
    function testACallWithOneCollectionOverTheLimitIsRefusedAsAWhole() public {
        CoreMine.Proof memory proof = _reachTheProofWindowOfEpochThree(0, 0, address(0));
        uint256 limit = mine.maxCollections();
        require(limit != 0, "the HyperEVM layer sets the limit");

        vm.expectRevert(abi.encodeWithSelector(CoreMine.TooManyItems.selector, limit + 1, limit));
        mine.mine(_aCommitmentForEpochFour(), proof, new CoreMine.Collection[](limit + 1));
        require(mine.latestEpoch() == PROVEN, "a refused call leaves no start behind");
        require(mine.epoch(PROVEN).count == 0, "and no claim");

        CoreMine.Collection[] memory items = new CoreMine.Collection[](limit);
        for (uint256 i = 0; i < limit; i++) {
            items[i] = CoreMine.Collection(EPOCH, address(uint160(1000 + i)));
        }
        items[limit - 1] = CoreMine.Collection(EPOCH, later.earlier[3].recipient);
        Parts memory parts = _mine(_noCommitment(), proof, items, 0);
        require(parts.succeeded && parts.collections[0].skipped, "a call at the limit is taken");
        require(_isDone(parts.collections[limit - 1]) && _paidOfEpochTwo(3), "to its last collection");
        require(_isDone(parts.proof) && mine.latestEpoch() == LATEST, "with its proof and its advance");
    }

    function testTheCommitmentsInnerEntryPointRefusesAnyCallerButTheMineItself() public {
        _threeEpochsSideBySide(0, 0, address(0));
        bytes32 value = keccak256("a commitment for epoch 4");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.OnlyTheMineItself.selector, address(this)));
        mine.commitItem(LATEST, value);
        vm.prank(STRANGER);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.OnlyTheMineItself.selector, STRANGER));
        mine.commitItem(LATEST, value);
        require(!mine.commitmentRecorded(LATEST, value), "nothing was recorded");
    }
}
