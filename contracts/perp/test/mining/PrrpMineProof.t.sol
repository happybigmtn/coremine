// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {MineOnALayerTheTestSets} from "./AdvanceMine.sol";
import {vectorsVm, MineWithALeavesLimit} from "./PrrpMineCommitments.t.sol";
import {ProofVectors, proofVm, MineThatShowsItsTestValues} from "./ProofVectors.sol";

/// @notice The proof check (specification annex `token-and-mining.md`, section 3.6; annex
/// `decentralized-operation.md`, section 3.1): a valid proof makes its recipient a verified claim
/// of the epoch, once, with the tip and the address to pay that its commitment named, and
/// everything else is refused with nothing recorded.
///
/// The mine has the vectors' `T` of 1,000 and 64 primality rounds. `setUp` leaves the work window
/// of epoch 2 open, so that each test records what its case needs before the commitment deadline.
/// Where the expected values come from is said in `ProofVectors.sol`.
contract PrrpMineProofTest is ProofVectors {
    // reference model, `commitment(w, 0, zero address)` for the work fingerprint `w` that
    // vectors.json gives as `recorded.direct[0]` of `another-recipient`.
    bytes32 constant C_ANOTHER_RECIPIENT = 0x68f22771c33849fd48c60e218411dfeeacf59919f0a8e55d0019c8abaf819d1b;

    // vectors.json, accepted and refused, by index.
    uint256 constant FIRST_HINT_ABOVE_255 = 8;
    uint256 constant FIRST_COMMITMENT_NOT_RECORDED = 7;

    function setUp() public {
        _readVectors();
        _place(T, R);
        _openTheWorkWindowOfEpochTwo();
    }

    // ------------------------------------------------------------------ a valid proof, once

    function testAValidProofUnderADirectCommitmentIsVerifiedOnce() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        require(!_verified(proof.recipient), "no claim before the proof");
        vm.warp(PROOFS_OPEN);

        vm.prank(RELAYER);
        mine.prove(proof);

        require(_verified(proof.recipient), "the recipient has a verified claim for epoch 2");
        require(mine.epoch(EPOCH).count == 1, "and the epoch counts one verified claim");

        vm.expectRevert(abi.encodeWithSelector(CoreMine.ClaimAlreadyVerified.selector, EPOCH, proof.recipient));
        mine.prove(proof);
        require(mine.epoch(EPOCH).count == 1, "a second proof for the same recipient and epoch counts nothing");
    }

    function testALateCopyOfAProofIsRefusedAfterOneStorageRead() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);
        mine.prove(proof);
        // The next block: a seed is waiting for epoch 3, which the copy would fix if it went on.
        vm.roll(miningVm.getBlockNumber() + 1);

        miningVm.record();
        require(_refusal(proof) == CoreMine.ClaimAlreadyVerified.selector, "the copy is refused");
        (bytes32[] memory reads, bytes32[] memory writes) = miningVm.accesses(address(mine));
        require(reads.length == 1, "after one storage read");
        require(writes.length == 0, "and no write");

        // A submission for the same recipient that is wrong in other ways stops at the same place.
        proof.result = hex"00";
        proof.tip = B + 1;
        require(_refusal(proof) == CoreMine.ClaimAlreadyVerified.selector, "that check comes first");
    }

    function testAValidProofUnderARootRecordedWithRecordLeavesIsVerifiedOnce() public {
        // tip-vectors.json: leaves[2], [3] and [4] are the lists of 3, 5 and 8 commitments whose
        // roots the proofs `under-leaves-root-of-*` are under.
        for (uint256 list = 2; list < 5; list++) {
            mine.recordLeaves(EPOCH, vectorsVm.parseJsonBytes32Array(tips, _at("leaves", list, ".commitments")));
        }
        vm.warp(PROOFS_OPEN);

        for (uint256 index = UNDER_LEAVES_OF_3; index <= UNDER_LEAVES_OF_8; index++) {
            CoreMine.Proof memory proof = _published(index);
            require(proof.underRoot && mine.rootRecorded(EPOCH, proof.root), "recordLeaves recorded the published root");
            mine.prove(proof);
            require(_verified(proof.recipient), "a proof under that root is verified");
            require(_refusal(proof) == CoreMine.ClaimAlreadyVerified.selector, "once");
        }
        require(mine.epoch(EPOCH).count == 3, "three recipients, three verified claims");
    }

    function testAValidProofUnderARootRecordedWithRecordRootIsVerifiedOnce() public {
        CoreMine.Proof memory proof = _published(UNDER_LEAVES_OF_5);
        vm.prank(STRANGER);
        mine.recordRoot(EPOCH, proof.root);
        vm.warp(PROOFS_OPEN);

        mine.prove(proof);

        require(_verified(proof.recipient), "a proof under a bare root is verified");
        require(mine.epoch(EPOCH).count == 1, "and counted");
        require(_refusal(proof) == CoreMine.ClaimAlreadyVerified.selector, "once");
        require(mine.epoch(EPOCH).count == 1, "the second proof counts nothing");
    }

    function testAProofIsAcceptedInTheFirstAndTheLastSecondOfTheProofWindowOnly() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        CoreMine.Proof memory second = _firstAccepted(FIRST_PROOF_ABOVE_HALF);
        CoreMine.Proof memory third = _published(UNDER_LEAVES_OF_3);
        third.underRoot = false;
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        mine.recordCommitment(EPOCH, C_ABOVE_HALF);
        mine.recordCommitment(EPOCH, _commitment(UNDER_LEAVES_OF_3));

        // The work window: the result would be public while commitments can still be recorded.
        _refusedWithNothingRecorded(proof, CoreMine.NotInProofWindow.selector, "refused in the work window");
        vm.warp(PROOFS_OPEN - 1);
        vm.expectRevert(
            abi.encodeWithSelector(CoreMine.NotInProofWindow.selector, EPOCH, CoreMine.State.WorkWindow)
        );
        mine.prove(proof);

        vm.warp(PROOFS_OPEN);
        mine.prove(proof);
        require(_verified(proof.recipient), "accepted in the first second of the proof window");

        vm.warp(PROOFS_CLOSED - 1);
        mine.prove(second);
        require(_verified(second.recipient), "accepted in the last second of the proof window");

        vm.warp(PROOFS_CLOSED);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.NotInProofWindow.selector, EPOCH, CoreMine.State.Final));
        mine.prove(third);
        _refusedWithNothingRecorded(third, CoreMine.NotInProofWindow.selector, "refused once the epoch is final");
        require(mine.epoch(EPOCH).count == 2, "two verified claims, for good");
    }

    function testAProofForAnEpochThatHasNotStartedIsRefused() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);
        proof.number = 7;
        _refusedWithNothingRecorded(proof, CoreMine.NotInProofWindow.selector, "epoch 7 has not started");
    }

    function testAProofForTheZeroAddressIsRefused() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);
        // A claim of the zero address could never be collected (the token creates nothing for
        // it) yet would count in the epoch's divisor, so every other claim would be paid less.
        proof.recipient = address(0);
        _refusedWithNothingRecorded(proof, CoreMine.ZeroRecipient.selector, "the zero address is no recipient");
    }

    // ------------------------------------------------------------------ the tip and the address to pay

    function testANamedPayeeIsStoredWhoeverSubmits() public {
        CoreMine.Proof memory proof = _published(TIP_WITH_PAYEE);
        mine.recordCommitment(EPOCH, _commitment(TIP_WITH_PAYEE));
        vm.warp(PROOFS_OPEN);
        // tip-vectors.json, proofs[1]: 20 PRRP for the payee 0xd9aa...47f6.
        address payee = 0xd9aa8583b87c306bC42fF40eECDd8a3D85dd47f6;
        require(proof.tip == 20e18 && proof.payee == payee, "the published terms");

        miningVm.recordLogs();
        vm.prank(RELAYER);
        mine.prove(proof);

        (CoreMine.ClaimState state, uint256 tip, address paidTo) = mine.claim(EPOCH, proof.recipient);
        require(state == CoreMine.ClaimState.Verified, "verified");
        require(tip == 20e18, "the tip of the commitment is stored");
        require(paidTo == payee, "the address to pay is the named payee, not the sender");
        _claimVerifiedWas(proof.recipient, 20e18, payee, RELAYER);
    }

    function testATipForWhoeverSubmitsIsStoredForTheSenderOfTheProof() public {
        CoreMine.Proof memory proof = _published(TIP_FOR_WHOEVER_SUBMITS);
        mine.recordCommitment(EPOCH, _commitment(TIP_FOR_WHOEVER_SUBMITS));
        vm.warp(PROOFS_OPEN);
        require(proof.tip == 20e18 && proof.payee == address(0), "the published terms");

        miningVm.recordLogs();
        vm.prank(RELAYER);
        mine.prove(proof);

        (CoreMine.ClaimState state, uint256 tip, address paidTo) = mine.claim(EPOCH, proof.recipient);
        require(state == CoreMine.ClaimState.Verified && tip == 20e18, "verified with its tip");
        require(paidTo == RELAYER, "the address to pay is the sender of the proving transaction");
        _claimVerifiedWas(proof.recipient, 20e18, RELAYER, RELAYER);
    }

    function testATipOfZeroStoresTheZeroAddress() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);
        require(proof.tip == 0 && proof.payee == address(0), "the published terms");

        miningVm.recordLogs();
        vm.prank(RELAYER);
        mine.prove(proof);

        (CoreMine.ClaimState state, uint256 tip, address paidTo) = mine.claim(EPOCH, proof.recipient);
        require(state == CoreMine.ClaimState.Verified && tip == 0, "verified with no tip");
        require(paidTo == address(0), "nobody is to be paid, the sender included");
        _claimVerifiedWas(proof.recipient, 0, address(0), RELAYER);
    }

    function testATipOfTheFirstEraBudgetIsAcceptedAndOneBaseUnitMoreIsRefused() public {
        CoreMine.Proof memory largest = _published(TIP_OF_B);
        CoreMine.Proof memory above = _published(TIP_OF_B_PLUS_1);
        // Both commitments are recorded, as the vectors say: the larger tip is refused all the same.
        mine.recordCommitment(EPOCH, _commitment(TIP_OF_B));
        mine.recordCommitment(EPOCH, _commitment(TIP_OF_B_PLUS_1));
        vm.warp(PROOFS_OPEN);
        require(largest.tip == B && above.tip == B + 1 && mine.maxTip() == B, "the published tips");

        vm.expectRevert(abi.encodeWithSelector(CoreMine.TipAboveMaximum.selector, B + 1, B));
        mine.prove(above);
        _refusedWithNothingRecorded(above, CoreMine.TipAboveMaximum.selector, "a tip of B + 1 is refused");

        // The tip is tested before the lengths: a submission wrong in both ways is refused for its tip.
        above.result = hex"00";
        require(_refusal(above) == CoreMine.TipAboveMaximum.selector, "the tip comes first in step 2");

        mine.prove(largest);
        (CoreMine.ClaimState state, uint256 tip, address paidTo) = mine.claim(EPOCH, largest.recipient);
        require(state == CoreMine.ClaimState.Verified, "a tip of B is accepted");
        require(tip == B && paidTo == largest.payee, "and stored whole");
    }

    function testAProofResubmittedWithAnotherTipOrAnotherPayeeIsRefused() public {
        // tip-vectors.json, `another-payee` and `another-tip`: only the commitment of
        // `tip-with-payee` is recorded.
        mine.recordCommitment(EPOCH, _commitment(TIP_WITH_PAYEE));
        vm.warp(PROOFS_OPEN);

        CoreMine.Proof memory otherPayee = _published(ANOTHER_PAYEE);
        vm.expectRevert(
            abi.encodeWithSelector(CoreMine.CommitmentMissing.selector, EPOCH, _commitment(ANOTHER_PAYEE))
        );
        mine.prove(otherPayee);
        _refusedWithNothingRecorded(otherPayee, CoreMine.CommitmentMissing.selector, "another payee");
        _refusedWithNothingRecorded(_published(ANOTHER_TIP), CoreMine.CommitmentMissing.selector, "another tip");

        // The terms a sender would like: the same proof with the tip left open to whoever submits.
        CoreMine.Proof memory open = _published(TIP_WITH_PAYEE);
        open.payee = address(0);
        vm.prank(RELAYER);
        require(_refusal(open) == CoreMine.TipNotAuthorized.selector, "the signed payee cannot be opened up");

        mine.prove(_published(TIP_WITH_PAYEE));
        require(_verified(otherPayee.recipient), "the terms that were committed to are accepted");
    }

    // ------------------------------------------------------------------ the old encoding

    function testAWorkFingerprintRecordedWithoutTipTermsIsNotACommitment() public {
        // tip-vectors.json, `fingerprint-recorded-without-terms`: the fingerprint is recorded as
        // if it were the commitment, and submitted with a tip of zero and the zero address.
        CoreMine.Proof memory proof = _published(FINGERPRINT_WITHOUT_TERMS);
        bytes32 fingerprint =
            vectorsVm.parseJsonBytes32(tips, _at("proofs", FINGERPRINT_WITHOUT_TERMS, ".fingerprint.w"));
        mine.recordCommitment(EPOCH, fingerprint);
        mine.recordRoot(EPOCH, fingerprint);
        vm.warp(PROOFS_OPEN);

        _refusedWithNothingRecorded(proof, CoreMine.CommitmentMissing.selector, "the bare fingerprint is no commitment");
        proof.underRoot = true;
        proof.root = fingerprint;
        _refusedWithNothingRecorded(proof, CoreMine.CommitmentMissing.selector, "and no root");
    }

    function testNoProofOfTheFirstVectorsIsAcceptedAgainstWhatThoseVectorsRecorded() public {
        // vectors.json was written when the recorded value was the work fingerprint: each accepted
        // entry's `commitment.c` is a fingerprint, and the three roots are over fingerprints.
        // Everything that file records is recorded here, under both kinds.
        for (uint256 index = 0; index < 11; index++) {
            bytes32 fingerprint = vectorsVm.parseJsonBytes32(first, _at("accepted", index, ".commitment.c"));
            mine.recordCommitment(EPOCH, fingerprint);
            mine.recordRoot(EPOCH, fingerprint);
        }
        string[3] memory trees = ["built_by_position", "built_by_size", "single_leaf"];
        for (uint256 tree = 0; tree < 3; tree++) {
            bytes32 root = vectorsVm.parseJsonBytes32(first, string.concat(".trees.", trees[tree], ".root"));
            mine.recordRoot(EPOCH, root);
            mine.recordCommitment(EPOCH, root);
        }
        vm.warp(PROOFS_OPEN);

        for (uint256 index = 0; index < 11; index++) {
            CoreMine.Proof memory proof = _firstAccepted(index);
            _refusedWithNothingRecorded(proof, CoreMine.CommitmentMissing.selector, "the old encoding, as it was sent");
            proof.underRoot = !proof.underRoot;
            proof.root = vectorsVm.parseJsonBytes32(first, _at("accepted", index, ".commitment.c"));
            proof.position = 0;
            proof.path = new bytes32[](0);
            _refusedWithNothingRecorded(proof, CoreMine.CommitmentMissing.selector, "nor under the other kind");
        }
        require(mine.epoch(EPOCH).count == 0, "no claim was verified");
    }

    // ------------------------------------------------------------------ refused, with nothing recorded

    function testAnHonestProofWithNoCommitmentIsRefused() public {
        // vectors.json, `commitment-not-recorded`. Other recipients' commitments are on record.
        mine.recordCommitment(EPOCH, C_ABOVE_HALF);
        mine.recordCommitment(EPOCH, _commitment(TIP_WITH_PAYEE));
        vm.warp(PROOFS_OPEN);
        require(_firstRefused(FIRST_COMMITMENT_NOT_RECORDED) == CoreMine.CommitmentMissing.selector, "no commitment");

        // tip-vectors.json, `under-leaves-root-of-3-position-2`: a true path to a root that
        // nobody recorded.
        CoreMine.Proof memory proof = _published(UNDER_LEAVES_OF_3);
        require(!mine.rootRecorded(EPOCH, proof.root), "the root is not on record");
        _refusedWithNothingRecorded(proof, CoreMine.CommitmentMissing.selector, "no root");
    }

    function testEachPublishedRefusalIsRefusedForItsReasonWithNothingRecorded() public {
        // What each forger was allowed to record first, wrapped with a tip of zero.
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        mine.recordCommitment(EPOCH, C_ABOVE_HALF);
        mine.recordCommitment(EPOCH, C_ANOTHER_RECIPIENT);
        vm.warp(PROOFS_OPEN);

        // vectors.json, refused[0] to [6]: a result of zero with a proof value of zero; a proof
        // value of zero; a result of one; N - y in place of y; a proof value above half the
        // modulus; a result of 255 bytes; a proof value of 257 bytes.
        require(_firstRefused(0) == CoreMine.ResultOutOfRange.selector, "a result of zero");
        require(_firstRefused(1) == CoreMine.ProofValueOutOfRange.selector, "a proof value of zero");
        require(_firstRefused(2) == CoreMine.ResultOutOfRange.selector, "a result of one");
        require(_firstRefused(3) == CoreMine.ResultOutOfRange.selector, "a result not in canonical form");
        require(_firstRefused(4) == CoreMine.ProofValueOutOfRange.selector, "a proof value not in canonical form");
        require(_firstRefused(5) == CoreMine.ResultNot256Bytes.selector, "a result of the wrong length");
        require(_firstRefused(6) == CoreMine.ProofValueNot256Bytes.selector, "a proof value of the wrong length");
        // refused[10] to [12]: a hint that yields a composite; another hint whose candidate is
        // prime; a valid result and proof presented for a recipient that did not compute them.
        require(_firstRefused(10) == CoreMine.CandidateNotPrime.selector, "a hint that yields a composite");
        require(_firstRefused(11) == CoreMine.ProofEquationNotSatisfied.selector, "another prime");
        require(_firstRefused(12) == CoreMine.ProofEquationNotSatisfied.selector, "another recipient");
        require(mine.epoch(EPOCH).count == 0, "nothing was verified");

        // The same mine, the same records: the honest submissions are accepted.
        mine.prove(_published(NO_TIP));
        mine.prove(_firstAccepted(FIRST_PROOF_ABOVE_HALF));
        require(mine.epoch(EPOCH).count == 2, "the two honest proofs are verified");
    }

    function testAnyPassingHintIsAccepted() public {
        // vectors.json, `hint-above-255`: a hint that needs both of its bytes.
        mine.recordCommitment(EPOCH, C_ABOVE_HALF);
        vm.warp(PROOFS_OPEN);
        CoreMine.Proof memory proof = _firstAccepted(FIRST_HINT_ABOVE_255);
        require(proof.hint == 276, "the published hint");
        mine.prove(proof);
        require(_verified(proof.recipient), "verified");
    }

    // reference model, for the result `y` of tip-vectors.json `no-tip`, each wrapped with a tip
    // of zero and the zero address: the work fingerprint for epoch 3 of this mine; for epoch 2 of
    // the mine at this address on chain 31338; and for epoch 2 of a mine on this chain at the
    // address 0xb1b2...c4. `check_proof` refuses the `no-tip` submission in each of the three
    // with `candidate_not_prime`.
    bytes32 constant C_FOR_EPOCH_THREE = 0x9f679cbbc7b8aba1c70a8e4b2963dd2d9c9a1875f5813b7fc567499237e76fd1;
    bytes32 constant C_FOR_ANOTHER_CHAIN = 0xb3b9b4b6097bf26e1b7e23698daf90d9aabe79b4ebf7b757758a30f2efcce127;
    bytes32 constant C_FOR_ANOTHER_DEPLOYMENT = 0x9ca0200d3888e10f8855eb8159481540a530d4a57a4462ab8d67c50b21febae0;
    address constant ANOTHER_DEPLOYMENT = 0xb1b2b3b4B5b6b7b8B9BabbbcbDBEbFc0c1C2c3C4;
    // reference model: `seed(mine, 3, the seed of epoch 2, the digest of epoch 2 after the
    // `no-tip` commitment alone, HASH_THREE)`.
    bytes32 constant HASH_THREE = 0x3333333333333333333333333333333333333333333333333333333333333333;
    bytes32 constant SEED_THREE = 0x91f12043525263c33d0a411e1f2dad739ab4beff9997698d061abb2463e1f005;

    // Each of the next three is run twice. Without the forger's commitment, the commitment made
    // for the place the result was computed for is the only one on record, and the mine, which
    // computes another, finds none. With it, the proof reaches the candidate prime and fails there.

    function testAProofForAnotherEpochFindsNoCommitment() public {
        _aProofForAnotherEpoch(false, CoreMine.CommitmentMissing.selector);
    }

    function testAProofForAnotherEpochIsRefusedWhenTheForgerCommittedToIt() public {
        _aProofForAnotherEpoch(true, CoreMine.CandidateNotPrime.selector);
    }

    function testAProofForAnotherChainFindsNoCommitment() public {
        _aProofForAnotherChain(false, CoreMine.CommitmentMissing.selector);
    }

    function testAProofForAnotherChainIsRefusedWhenTheForgerCommittedToIt() public {
        _aProofForAnotherChain(true, CoreMine.CandidateNotPrime.selector);
    }

    function testAProofForAnotherDeploymentFindsNoCommitment() public {
        _aProofForAnotherDeployment(false, CoreMine.CommitmentMissing.selector);
    }

    function testAProofForAnotherDeploymentIsRefusedWhenTheForgerCommittedToIt() public {
        _aProofForAnotherDeployment(true, CoreMine.CandidateNotPrime.selector);
    }

    function _aProofForAnotherEpoch(bool forgerCommits, bytes4 reason) internal {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);
        require(_startAndFixSeed(HASH_THREE) == 3, "epoch 3");
        require(mine.epoch(3).seed == SEED_THREE, "with the seed the reference model gives");
        // The commitment of epoch 2 copied into epoch 3, and, from the forger, a commitment in
        // epoch 3 to the result that was computed for epoch 2.
        mine.recordCommitment(3, _commitment(NO_TIP));
        if (forgerCommits) mine.recordCommitment(3, C_FOR_EPOCH_THREE);
        vm.warp(PROOFS_OPEN + W);

        proof.number = 3;
        _refusedWithNothingRecorded(proof, reason, "the result of epoch 2 in epoch 3");
    }

    function _aProofForAnotherChain(bool forgerCommits, bytes4 reason) internal {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        if (forgerCommits) mine.recordCommitment(EPOCH, C_FOR_ANOTHER_CHAIN);
        vm.warp(PROOFS_OPEN);

        // The same mine with the same seed and records, read on another chain number: only the
        // chain number in the hashes differs.
        vm.chainId(31338);
        _refusedWithNothingRecorded(proof, reason, "a proof made for chain 31337");

        vm.chainId(31337);
        mine.prove(proof);
        require(_verified(proof.recipient), "on its own chain the proof is verified");
    }

    function _aProofForAnotherDeployment(bool forgerCommits, bytes4 reason) internal {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        // A second mine with the same code and a copy of everything the first one stores, the
        // seed of epoch 2 included: only its address differs.
        vm.etch(ANOTHER_DEPLOYMENT, VECTOR_MINE.code);
        proofVm.copyStorage(VECTOR_MINE, ANOTHER_DEPLOYMENT);
        PrrpMine home = mine;
        mine = PrrpMine(ANOTHER_DEPLOYMENT);
        require(mine.epoch(EPOCH).seed == SEED_TWO, "the other deployment holds the same seed");
        require(mine.commitmentRecorded(EPOCH, _commitment(NO_TIP)), "and the same records");
        if (forgerCommits) mine.recordCommitment(EPOCH, C_FOR_ANOTHER_DEPLOYMENT);
        vm.warp(PROOFS_OPEN);

        _refusedWithNothingRecorded(proof, reason, "a proof made for another mine");

        home.prove(proof);
        (CoreMine.ClaimState state,,) = home.claim(EPOCH, proof.recipient);
        require(state == CoreMine.ClaimState.Verified, "at its own mine the proof is verified");
    }

    // ------------------------------------------------------------------ paths

    function testAPathThatDoesNotPlaceTheCommitmentUnderARecordedRootIsRefused() public {
        // tip-vectors.json, leaves[4] and proofs[7]: commitment 7 of a list of 8, three siblings.
        CoreMine.Proof memory honest = _published(UNDER_LEAVES_OF_8);
        bytes32 commitment = _commitment(UNDER_LEAVES_OF_8);
        mine.recordLeaves(EPOCH, vectorsVm.parseJsonBytes32Array(tips, _at("leaves", 4, ".commitments")));
        require(honest.position == 7 && honest.path.length == 3, "the published position and path");
        require(honest.path[0] != honest.path[1] && honest.path[1] != honest.path[2], "unequal siblings");

        // Roots a builder made wrongly, each recorded: the commitment itself as a root, and the
        // commitment used as an inner node beside a sibling, without the leaf's own hash.
        bytes32 sibling = honest.path[0];
        bytes32 commitmentAsInnerNode = keccak256(abi.encodePacked(bytes1(0x01), commitment, sibling));
        mine.recordRoot(EPOCH, commitment);
        mine.recordRoot(EPOCH, commitmentAsInnerNode);
        // The honest root recorded as a direct commitment gives the direct kind nothing either.
        mine.recordCommitment(EPOCH, honest.root);
        vm.warp(PROOFS_OPEN);

        CoreMine.Proof memory proof = _published(UNDER_LEAVES_OF_8);
        proof.path[1] = bytes32(uint256(proof.path[1]) ^ 1);
        _refusedAtThePath(proof, "a wrong path");

        proof = _published(UNDER_LEAVES_OF_8);
        proof.position = 6;
        _refusedAtThePath(proof, "the path read in the wrong direction at the leaf");
        proof.position = 3;
        _refusedAtThePath(proof, "the path read in the wrong direction at the top");
        proof.position = 0;
        _refusedAtThePath(proof, "the path read in the wrong direction at every level");

        // The low three bits are those of position 7; the position is not below two to the third.
        proof.position = 15;
        _refusedAtThePath(proof, "a position not below two to the power of the number of siblings");
        proof.position = 7 + (1 << 255);
        _refusedAtThePath(proof, "a position far past the path");

        proof = _published(UNDER_LEAVES_OF_8);
        proof.root = commitment;
        proof.position = 0;
        proof.path = new bytes32[](0);
        _refusedAtThePath(proof, "the commitment recorded as a root is not a leaf");

        proof.root = commitmentAsInnerNode;
        proof.path = new bytes32[](1);
        proof.path[0] = sibling;
        _refusedAtThePath(proof, "a leaf presented as an inner node");

        proof = _published(UNDER_LEAVES_OF_8);
        proof.root = bytes32(uint256(proof.root) ^ 1);
        _refusedAtThePath(proof, "a root that is not recorded");

        proof = _published(UNDER_LEAVES_OF_8);
        proof.underRoot = false;
        _refusedAtThePath(proof, "a commitment under a root is not a direct commitment");

        proof = _published(UNDER_LEAVES_OF_8);
        proof.path = new bytes32[](25);
        for (uint256 level = 0; level < 3; level++) {
            proof.path[level] = honest.path[level];
        }
        _refusedAtThePath(proof, "a path of 25 siblings");

        require(mine.epoch(EPOCH).count == 0, "nothing was verified");
        mine.prove(honest);
        require(_verified(honest.recipient), "the published position and path are accepted");
    }

    function testACommitmentPresentedAtAPaddedPositionIsRefused() public {
        // tip-vectors.json, `at-the-padded-position`: commitment 2 of a list of 3, at position 3.
        mine.recordLeaves(EPOCH, vectorsVm.parseJsonBytes32Array(tips, _at("leaves", 2, ".commitments")));
        vm.warp(PROOFS_OPEN);
        _refusedAtThePath(_published(AT_THE_PADDED_POSITION), "the tree holds the zero node there");
        mine.prove(_published(UNDER_LEAVES_OF_3));
        require(mine.epoch(EPOCH).count == 1, "at its own position it is verified");
    }

    // ------------------------------------------------------------------ competing commitments

    // reference model, `commitment(work_fingerprint(mine, 2, the recipient of `no-tip`, y), 0,
    // zero address)` for results it did not compute: y = 2 and y = 3.
    bytes32 constant FALSE_ONE = 0x932254090cc62bb17415715993430e5abcd81fb0e4d62f15411f3864bb6d2055;
    bytes32 constant FALSE_TWO = 0x704c9c792953ca94711d0e83d5cd4c628f4203241dea08798e380e47d9f94c31;

    function testAmongCompetingCommitmentsOnlyTheProvenOneCounts() public {
        // False commitments in the recipient's name, its own, and two over the same work
        // fingerprint with other terms (tip-vectors.json: the commitments of `another-payee` and
        // of `tip-of-B`, the whole budget for the named payee).
        vm.startPrank(STRANGER);
        mine.recordCommitment(EPOCH, FALSE_ONE);
        mine.recordCommitment(EPOCH, _commitment(ANOTHER_PAYEE));
        mine.recordCommitment(EPOCH, _commitment(TIP_WITH_PAYEE));
        mine.recordCommitment(EPOCH, _commitment(TIP_OF_B));
        mine.recordCommitment(EPOCH, FALSE_TWO);
        vm.stopPrank();
        vm.warp(PROOFS_OPEN);
        CoreMine.Proof memory proof = _published(TIP_WITH_PAYEE);

        require(mine.epoch(EPOCH).count == 0, "five commitments, no claim");
        mine.prove(proof);
        require(mine.epoch(EPOCH).count == 1, "the count of verified claims rises by one");
        (, uint256 tip, address paidTo) = mine.claim(EPOCH, proof.recipient);
        require(tip == 20e18 && paidTo == proof.payee, "with the terms of the commitment that was proven");

        require(_refusal(_published(TIP_OF_B)) == CoreMine.ClaimAlreadyVerified.selector, "the others give nothing");
        require(_refusal(_published(ANOTHER_PAYEE)) == CoreMine.ClaimAlreadyVerified.selector, "to anyone");
        require(mine.epoch(EPOCH).count == 1, "the count stays at one");
    }

    function testWhenTwoCommitmentsOverOneFingerprintAreRecordedTheProofCountsAgainstTheOneItNames() public {
        // Why a miner gives nobody its work fingerprint before the commitment deadline: a party
        // that had it recorded the same fingerprint with the whole budget as tip.
        mine.recordCommitment(EPOCH, _commitment(TIP_WITH_PAYEE));
        mine.recordCommitment(EPOCH, _commitment(TIP_OF_B));
        vm.warp(PROOFS_OPEN);
        CoreMine.Proof memory proof = _published(TIP_OF_B);

        mine.prove(proof);

        (, uint256 tip,) = mine.claim(EPOCH, proof.recipient);
        require(tip == B, "the first proof to land decides the terms");
        require(
            _refusal(_published(TIP_WITH_PAYEE)) == CoreMine.ClaimAlreadyVerified.selector, "the miner's own is late"
        );
    }

    // ------------------------------------------------------------------ advance

    function testAValidProofSentAloneWhenAStartIsDueStartsTheEpochAndTheStartStands() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN + 5);
        (uint256 number,,,,,, CoreMine.Step due) = mine.latest();
        require(number == 2 && due == CoreMine.Step.StartEpoch, "the start of epoch 3 is due");

        mine.prove(proof);

        require(_verified(proof.recipient), "the proof is verified");
        require(mine.latestEpoch() == 3, "and it started epoch 3");
        CoreMine.Epoch memory third = mine.epoch(3);
        require(third.start == PROOFS_OPEN + 5 && third.startBlock == miningVm.getBlockNumber(), "in this block");
        require(mine.stateOf(3) == CoreMine.State.SeedPending, "whose seed is fixed in a later block");
    }

    function testARefusedProofSentAloneWhenAStartIsDueLeavesNoNewEpochBehind() public {
        mine.recordCommitment(EPOCH, _commitment(TIP_WITH_PAYEE));
        vm.warp(PROOFS_OPEN + 5);

        // A refusal at the commitment, and one at the very last check.
        _refusedWithNothingRecorded(_published(ANOTHER_PAYEE), CoreMine.CommitmentMissing.selector, "refused");
        CoreMine.Proof memory proof = _published(TIP_WITH_PAYEE);
        proof.proofValue[255] = bytes1(uint8(proof.proofValue[255]) ^ 1);
        _refusedWithNothingRecorded(proof, CoreMine.ProofEquationNotSatisfied.selector, "refused at the equation");

        (uint256 number,,,,,, CoreMine.Step due) = mine.latest();
        require(number == 2 && due == CoreMine.Step.StartEpoch, "no epoch was started, and the start is still due");
    }

    function testAValidProofFixesTheWaitingSeedOfTheNextEpoch() public {
        CoreMine.Proof memory proof = _published(NO_TIP);
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 3 starts");
        miningVm.setBlockhash(miningVm.getBlockNumber(), HASH_THREE);
        vm.roll(miningVm.getBlockNumber() + 1);

        mine.prove(proof);

        require(_verified(proof.recipient), "the proof is verified");
        require(mine.epoch(3).seed == SEED_THREE, "and it fixed the seed of epoch 3");
    }

    // ------------------------------------------------------------------ storage

    function testAClaimOccupiesOneStorageSlot() public {
        CoreMine.Proof memory proof = _published(TIP_WITH_PAYEE);
        mine.recordCommitment(EPOCH, _commitment(TIP_WITH_PAYEE));
        vm.warp(PROOFS_OPEN);
        // Epoch 3 is started beforehand, so that the proof's own advance stores nothing.
        mine.advance();

        miningVm.record();
        vm.prank(RELAYER);
        mine.prove(proof);
        (, bytes32[] memory writes) = miningVm.accesses(address(mine));

        // 8 bits of state (verified is 1), 88 bits of tip, 160 bits of address: 20 PRRP for the
        // payee 0xd9aa...47f6.
        bytes32 claim = bytes32(uint256(1) | (uint256(20e18) << 8) | (uint256(uint160(proof.payee)) << 96));
        require(writes.length == 2, "a verified claim writes two slots");
        require(writes[0] != writes[1], "different ones");
        uint256 holdingTheClaim;
        for (uint256 i = 0; i < 2; i++) {
            if (proofVm.load(address(mine), writes[i]) == claim) holdingTheClaim++;
        }
        require(holdingTheClaim == 1, "one of them holds the state, the tip and the address to pay");
        // The other is the slot of the epoch's start, which holds its count of verified claims.
        require(mine.epoch(EPOCH).count == 1 && mine.epoch(EPOCH).start == T0 + W, "the other holds the count");
    }

    // ------------------------------------------------------------------ helpers

    /// Refused at step 3: `commitment_missing`, with nothing recorded.
    function _refusedAtThePath(CoreMine.Proof memory proof, string memory label) internal {
        _refusedWithNothingRecorded(proof, CoreMine.CommitmentMissing.selector, label);
    }
}

/// @notice The proof check on mines whose number of squarings `T` is not the 1,000 of most
/// vectors: a valid proof for a short computation and for a long one, and a proof for a shorter
/// computation presented where the mine's `T` is longer (the known attack that hashing `T` into
/// the candidate prime closes).
contract PrrpMineProofOtherLengthsTest is ProofVectors {
    // reference model, `commitment(w, 0, zero address)` for the work fingerprint `w` that
    // vectors.json publishes as `commitment.c` of `short-300` (which every `shorter-for-longer`
    // forger records), of `proof-value-one` and of `long-by-factors`.
    bytes32 constant C_SHORT_300 = 0x8e64105c0764fa6ee0ecb8bcc13f9b2fe7fc6ef7111dee06e95159ab7b4fc1bb;
    bytes32 constant C_PROOF_VALUE_ONE = 0xa85ec1dde90e225db4cbe89ac751e7268154950a2215f54a866b81cae4daa80e;
    bytes32 constant C_LONG = 0x11fe83a7b4365f04d8e41e77d01d6d4ed11da343de167fc7a466e35d16270f9c;

    function setUp() public {
        _readVectors();
    }

    function testTheValidProofForThreeHundredSquaringsIsVerifiedWhereTheMineAsksForThreeHundred() public {
        _acceptedOnItsOwnMine(10, 300, C_SHORT_300);
    }

    function testAProofValueOfOneIsAcceptedWhenItIsTheHonestValueOfAShortComputation() public {
        // vectors.json, `proof-value-one`: T = 100, so 2^T is below the prime.
        CoreMine.Proof memory proof = _acceptedOnItsOwnMine(7, 100, C_PROOF_VALUE_ONE);
        bytes memory one = new bytes(256);
        one[255] = 0x01;
        require(keccak256(proof.proofValue) == keccak256(one), "the published proof value is one");
    }

    function testAProofForALongComputationIsVerified() public {
        // vectors.json, `long-by-factors`: T = 2^30, made with the factors of the test modulus.
        // It says nothing about the real modulus, on which nobody is believed to have them.
        _acceptedOnItsOwnMine(9, 1 << 30, C_LONG);
    }

    function testTheProofForThreeHundredSquaringsIsRefusedWhereTheMineAsksForThreeHundredAndOne() public {
        _shorterForLonger(13, 301);
    }

    function testTheProofForThreeHundredSquaringsIsRefusedWhereTheMineAsksForSixHundred() public {
        _shorterForLonger(15, 600);
    }

    function testTheProofForThreeHundredSquaringsIsRefusedWhereTheLengthsAgreeModuloThePrimeLessOne() public {
        // T = 300 + prime - 1 gives the same power of two modulo the short proof's prime.
        _shorterForLonger(17, 61948233992384414094679501993495450204247832365680803593464315589219526849750);
    }

    /// vectors.json, accepted[index], on a mine with that entry's `T`.
    function _acceptedOnItsOwnMine(uint256 index, uint256 squarings, bytes32 commitment)
        internal
        returns (CoreMine.Proof memory proof)
    {
        require(vm.parseJsonUint(first, _at("accepted", index, ".mine.T")) == squarings, "the entry's T");
        _place(squarings, R);
        _openTheWorkWindowOfEpochTwo();
        mine.recordCommitment(EPOCH, commitment);
        vm.warp(PROOFS_OPEN);
        proof = _firstAccepted(index);
        mine.prove(proof);
        require(_verified(proof.recipient) && mine.epoch(EPOCH).count == 1, "verified");
    }

    /// vectors.json, refused[index] and refused[index + 1]: the valid proof for T = 300 with its
    /// own hint, and with a hint whose candidate is prime on the longer mine. The forger has
    /// recorded the commitment to the short result.
    function _shorterForLonger(uint256 index, uint256 squarings) internal {
        require(vm.parseJsonUint(first, _at("refused", index, ".mine.T")) == squarings, "the entry's T");
        require(vm.parseJsonUint(first, _at("refused", index + 1, ".mine.T")) == squarings, "and the next one's");
        _place(squarings, R);
        _openTheWorkWindowOfEpochTwo();
        mine.recordCommitment(EPOCH, C_SHORT_300);
        vm.warp(PROOFS_OPEN);
        require(_firstRefused(index) == CoreMine.CandidateNotPrime.selector, "the short proof's hint");
        require(_firstRefused(index + 1) == CoreMine.ProofEquationNotSatisfied.selector, "a hint that passes");
    }
}

/// @notice The proof check when the chain gives no usable hash for the starting block of the
/// epoch whose seed is waiting: advance fixes nothing, says so, and the proof for the older epoch
/// is verified all the same.
contract PrrpMineProofOnASilentLayerTest is ProofVectors {
    bytes32 constant ADVANCE_SKIPPED = keccak256("AdvanceSkipped(uint8)");

    MineOnALayerTheTestSets layered;

    function setUp() public {
        _readVectors();
        vm.etch(VECTOR_MINE, address(new MineOnALayerTheTestSets(modulus, [T, W, P, B, H, R, T0])).code);
        mine = PrrpMine(VECTOR_MINE);
        layered = MineOnALayerTheTestSets(VECTOR_MINE);

        // The history of `_openTheWorkWindowOfEpochTwo`, on block references the test sets.
        layered.setLayerReference(500);
        mine.advance();
        layered.setLayerHash(500, HASH_ONE);
        layered.setLayerReference(501);
        mine.advance();
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordRoot(1, VALUE_A);
        vm.warp(T0 + W);
        mine.advance();
        layered.setLayerHash(501, HASH_TWO);
        layered.setLayerReference(502);
        mine.advance();
        require(mine.epoch(EPOCH).seed == SEED_TWO, "epoch 2 has the published seed");
    }

    function testWithTheBlockHashUnreadableAValidProofForAnOlderEpochIsStillVerified() public {
        // Four recipients, each with its commitment recorded directly: tip-vectors.json `no-tip`
        // and the three `under-leaves-root-of-*`, whose commitments stand as well by themselves.
        uint256[4] memory indexes = [NO_TIP, UNDER_LEAVES_OF_3, UNDER_LEAVES_OF_5, UNDER_LEAVES_OF_8];
        for (uint256 i = 0; i < 4; i++) {
            mine.recordCommitment(EPOCH, _commitment(indexes[i]));
        }
        vm.warp(PROOFS_OPEN);
        layered.setLayerReference(503);
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 3 starts");
        layered.setLayerReference(504);

        // The read fails; it returns nothing; it returns a zero hash; it returns five bytes.
        MineOnALayerTheTestSets.Reply[4] memory replies = [
            MineOnALayerTheTestSets.Reply.Fails,
            MineOnALayerTheTestSets.Reply.Empty,
            MineOnALayerTheTestSets.Reply.Hash,
            MineOnALayerTheTestSets.Reply.FiveBytes
        ];
        CoreMine.SkipReason[4] memory reasons = [
            CoreMine.SkipReason.NoHash,
            CoreMine.SkipReason.NoHash,
            CoreMine.SkipReason.ZeroHash,
            CoreMine.SkipReason.MalformedReply
        ];
        for (uint256 i = 0; i < 4; i++) {
            layered.setLayerReply(replies[i]);
            CoreMine.Proof memory proof = _published(indexes[i]);
            proof.underRoot = false;

            miningVm.recordLogs();
            mine.prove(proof);

            MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
            require(logs.length == 2, "advance says it fixed nothing, and the claim is verified");
            require(logs[0].topics[0] == ADVANCE_SKIPPED, "first the skip");
            require(abi.decode(logs[0].data, (uint8)) == uint8(reasons[i]), "with its reason");
            require(logs[1].topics[0] == CLAIM_VERIFIED, "then the claim");
            require(_verified(proof.recipient), "the proof for epoch 2 is verified");
            require(mine.epoch(3).seed == bytes32(0) && mine.seededCount() == 2, "and epoch 3 still has no seed");
        }
        require(mine.epoch(EPOCH).count == 4, "four verified claims");

        // Once the layer answers, the next call fixes the seed.
        layered.setLayerReply(MineOnALayerTheTestSets.Reply.Hash);
        layered.setLayerHash(503, keccak256("starting block of epoch 3"));
        require(mine.advance() == CoreMine.Step.FixSeed, "the seed of epoch 3 is fixed afterwards");
    }
}

/// @notice The primality test of the proof check (section 3.6, step 6): the test value of each
/// round against the published vectors, and the rounds a mine runs.
contract PrrpMinePrimalityTest is ProofVectors {
    function setUp() public {
        _readVectors();
    }

    function testThePublishedTestValuesOfAllSixtyFourRoundsAreReproduced() public {
        MineThatShowsItsTestValues shown = new MineThatShowsItsTestValues(modulus, [T, W, P, B, H, R, T0]);
        // vectors.json, accepted[0] (`sequential-direct`): the candidate prime and, for each of the
        // 64 rounds, the 512-bit number `U` and the test value `2 + (U mod (candidate - 3))`.
        uint256 candidate = uint256(vectorsVm.parseJsonBytes32(first, ".accepted[0].prime.candidate"));
        require(candidate == 0xee5215c89ca156c32354ed9e8a8223a741fa7b901be1f29822633673196fb083, "the published candidate");
        uint256 aboveOneWord;
        for (uint256 round = 0; round < 64; round++) {
            string memory at = string.concat(".accepted[0].primality.rounds[", vectorsVm.toString(round), "]");
            require(vm.parseJsonUint(first, string.concat(at, ".round")) == round, "the rounds are listed in order");
            bytes memory wide = vm.parseJsonBytes(first, string.concat(at, ".U"));
            require(wide.length == 64, "U is 512 bits");
            if (bytes32(wide) != bytes32(0)) aboveOneWord++;
            require(
                shown.testValueOf(candidate, round)
                    == uint256(vectorsVm.parseJsonBytes32(first, string.concat(at, ".test_value"))),
                "the test value of the round is the published one"
            );
        }
        require(aboveOneWord == 64, "every published U exceeds 2^256, so none of these is one hash reduced");
        // vectors.json, accepted[0].primality.rounds[63].test_value, as a literal.
        require(
            shown.testValueOf(candidate, 63) == 0xd5da16d1e987fc1d9af180343333a1150c5ba47f2c0485d931d4749cd682626a,
            "the last round's test value"
        );
    }

    function testAMineWithOneRoundRunsRoundZero() public {
        // vectors.json, `composite-hint` (refused[10]): the reference model's test refuses that
        // candidate in every one of the 64 rounds, round 0 included. A mine with one round
        // refuses it, so the one round it runs is a real one.
        _place(T, 1);
        _openTheWorkWindowOfEpochTwo();
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);
        require(_firstRefused(10) == CoreMine.CandidateNotPrime.selector, "the composite is refused by round 0");
        mine.prove(_published(NO_TIP));
        require(mine.epoch(EPOCH).count == 1, "and the honest proof is verified");
    }
}

/// @notice A local mine whose first-era budget does not fit the 88 bits a stored claim has for a
/// tip. No deployment meant for use has one; the tests of the halving schedule do. Such a mine
/// takes no tip that would be cut short when stored.
contract PrrpMineProofLargeBudgetTest is ProofVectors {
    function setUp() public {
        _readVectors();
        vm.etch(VECTOR_MINE, address(new MineWithALeavesLimit(modulus, [T, W, P, 1 << 200, H, R, T0])).code);
        mine = PrrpMine(VECTOR_MINE);
        _openTheWorkWindowOfEpochTwo();
    }

    function testATipThatDoesNotFitEightyEightBitsIsRefusedEvenBelowTheBudget() public {
        uint256 largest = (1 << 88) - 1;
        require(mine.maxTip() == largest, "the largest tip is the largest number of 88 bits");
        vm.warp(PROOFS_OPEN);

        CoreMine.Proof memory proof = _published(TIP_OF_B);
        proof.tip = 1 << 88;
        vm.expectRevert(abi.encodeWithSelector(CoreMine.TipAboveMaximum.selector, 1 << 88, largest));
        mine.prove(proof);

        // One base unit less passes the tip check and is refused for what comes next: nobody
        // recorded a commitment with that tip.
        proof.tip = largest;
        _authorize(proof);
        _refusedWithNothingRecorded(proof, CoreMine.CommitmentMissing.selector, "a tip of 88 bits is a tip");
    }
}
