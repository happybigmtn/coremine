// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreToken} from "../../src/core/CoreToken.sol";
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {CollectionMine, TokenThatRefusesOneCreation} from "./CollectionMine.sol";

/// @notice Collection of a mining reward and the binding of the token and the mine
/// (specification annex `token-and-mining.md`, sections 1.5 and 3.7; annex
/// `decentralized-operation.md`, sections 3.1 and 4.2).
///
/// The proofs are the published ones of `docs/specs/perp-mining-vectors/tip-vectors.json`, for
/// epoch 2 of the mine at the vectors' address, and every amount a collection is expected to
/// create is a row of that file's `rewards`, named beside the expectation. The modulus is the
/// test modulus, whose factors are published; nothing here says anything about the real modulus
/// or about the setup assumption.
contract PrrpMineCollectionTest is CollectionMine {
    // tip-vectors.json, proofs[1].payee: the payee the published commitments name.
    address constant PAYEE = 0xd9aa8583b87c306bC42fF40eECDd8a3D85dd47f6;
    address constant COLLECTOR = address(0xC0113C7);

    function setUp() public {
        _readVectors();
        _build(T, R, B, H);
    }

    // ------------------------------------------------------------------ the binding

    function testTheMineNamesTheTokenAndTheTokenNamesTheMineAsItsOnlyMiningCreator() public view {
        require(address(token) != address(0) && address(token).code.length != 0, "the mine names a token with code");
        require(token.creator() == address(mine), "the token names the mine as its creator");
        require(token.epochBudget() == mine.epochBudget(), "the same B");
        require(token.workWindow() == mine.workWindow(), "the same W");
        require(token.eraLength() == mine.eraLength(), "the same H");
        require(token.earliestStart() == mine.earliestStart(), "the same t0");
    }

    function testNobodyButTheMineCreatesMinedPrrp() public {
        vm.warp(PROOFS_CLOSED);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.NotCreator.selector, STRANGER));
        vm.prank(STRANGER);
        token.mint(STRANGER, 1);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.NotCreator.selector, address(this)));
        token.mint(STRANGER, 1);
    }

    event log_named_uint(string key, uint256 val);

    /// The first choice of section 1.5 fits: the mine's creation code, which carries the token's
    /// whole creation code inside it, is within the 49,152 bytes HyperEVM allows.
    function testPrintsTheCreationCodeSizeOfTheCombinedDeployment() public {
        uint256 combined = type(PrrpMine).creationCode.length;
        uint256 tokenAlone = type(PrrpToken).creationCode.length;
        emit log_named_uint("creation code of the mine with the token inside it, bytes, without constructor values", combined);
        emit log_named_uint("of which the token's creation code, bytes", tokenAlone);
        uint256 values = abi.encode(modulus, T, W, P, B, H, R, T0, NO_AIRDROP).length;
        emit log_named_uint("constructor values, bytes", values);
        emit log_named_uint("deployed code of the mine, bytes", address(mine).code.length);
        emit log_named_uint("deployed code of the token, bytes", address(token).code.length);
        require(combined > tokenAlone, "the token's creation code is inside the mine's");
        require(combined + values <= 49_152, "creation code with its constructor values within the limit");
        require(address(mine).code.length <= 24_576 && address(token).code.length <= 24_576, "deployed code too");
    }

    // ------------------------------------------------------------------ a reward and its tip

    /// tip-vectors.json, rewards `one-claim`: a tip below the reward, to a named payee.
    function testAThirdPartyCollectsAndTheTipGoesToTheNamedPayee() public {
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof memory proof = _commit(TIP_WITH_PAYEE);
        vm.warp(PROOFS_OPEN);
        vm.prank(RELAYER);
        mine.prove(proof);
        (, uint256 toRecipient, uint256 toPayee) = _row(5, "one-claim", B, 1, 20 ether);

        // The first second after the proof deadline. Nothing was sent since the proof.
        vm.warp(PROOFS_CLOSED);
        miningVm.recordLogs();
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, proof.recipient);

        uint256 creations = _collectedWas(EPOCH, proof.recipient, toRecipient, toPayee, PAYEE, COLLECTOR);
        require(creations == 2, "two creations: the recipient's and the payee's");
        require(toRecipient == 41_646_666666666666666666 && toPayee == 20 ether, "the row's amounts");
        require(token.balanceOf(proof.recipient) == toRecipient, "the recipient receives the reward less the tip");
        require(token.balanceOf(PAYEE) == toPayee, "the stored address receives the tip");
        require(token.balanceOf(COLLECTOR) == 0, "the sender of the collection receives nothing");
        require(token.balanceOf(RELAYER) == 0, "nor does the sender of the proof, who was not the payee named");
        require(token.minedTotal() == B && token.totalSupply() == B, "the two sum to the reward, the whole budget");
        require(_stateOfClaim(EPOCH, proof.recipient) == CoreMine.ClaimState.Collected, "the claim is marked");
    }

    /// tip-vectors.json, rewards `tip-of-B-one-claim`: a tip equal to the reward.
    function testATipEqualToTheRewardLeavesTheRecipientNothing() public {
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof memory proof = _commit(TIP_OF_B);
        vm.warp(PROOFS_OPEN);
        mine.prove(proof);
        (uint256 reward, uint256 toRecipient, uint256 toPayee) = _row(8, "tip-of-B-one-claim", B, 1, B);
        require(toRecipient == 0 && toPayee == reward && reward == B, "the row: everything to the payee");

        vm.warp(PROOFS_CLOSED);
        miningVm.recordLogs();
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, proof.recipient);

        uint256 creations = _collectedWas(EPOCH, proof.recipient, 0, toPayee, PAYEE, COLLECTOR);
        require(creations == 1, "one creation: nothing is created for the recipient, not even an amount of zero");
        require(token.balanceOf(proof.recipient) == 0 && token.balanceOf(PAYEE) == toPayee, "the payee has it all");
        require(token.minedTotal() == reward && token.balanceOf(COLLECTOR) == 0, "and nothing else was created");
    }

    /// Three verified claims. tip-vectors.json, rewards `three-claims` (a tip below the reward,
    /// offered to whoever submits the proof), `tip-of-B-three-claims` (a tip above the reward)
    /// and, for the claim with a tip of zero, the reward those two rows give.
    function testThreeClaimsWithATipBelowAboveAndOfZeroEachSumToTheReward() public {
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof memory open = _commit(UNDER_LEAVES_OF_3);
        CoreMine.Proof memory none = _commit(UNDER_LEAVES_OF_5);
        CoreMine.Proof memory whole = _commit(UNDER_LEAVES_OF_8);
        vm.warp(PROOFS_OPEN);
        vm.prank(RELAYER);
        mine.prove(open);
        vm.prank(RELAYER);
        mine.prove(none);
        vm.prank(RELAYER);
        mine.prove(whole);
        (uint256 reward, uint256 toRecipient, uint256 toPayee) = _row(6, "three-claims", B, 3, 20 ether);
        (uint256 sameReward, uint256 nothing, uint256 everything) = _row(9, "tip-of-B-three-claims", B, 3, B);
        require(reward == 13_888_888888888888888888 && sameReward == reward, "the published reward of three claims");
        require(nothing == 0 && everything == reward, "a tip above the reward: the whole reward to the payee");

        vm.warp(PROOFS_CLOSED);
        vm.startPrank(COLLECTOR);
        miningVm.recordLogs();
        mine.collect(EPOCH, open.recipient);
        _collectedWas(EPOCH, open.recipient, toRecipient, toPayee, RELAYER, COLLECTOR);
        require(token.balanceOf(open.recipient) == toRecipient, "a tip below the reward: the rest to the recipient");
        require(token.balanceOf(RELAYER) == toPayee && toPayee == 20 ether, "an open tip: to the sender of the proof");
        require(token.minedTotal() == reward, "the mined counter rises by the reward");

        mine.collect(EPOCH, none.recipient);
        require(
            _collectedWas(EPOCH, none.recipient, reward, 0, address(0), COLLECTOR) == 1,
            "one creation: no tip, so nothing is created for a payee"
        );
        require(token.balanceOf(none.recipient) == reward, "a tip of zero: the whole reward to the recipient");
        require(token.balanceOf(RELAYER) == toPayee, "and nothing to the third party that sent its proof");
        require(token.minedTotal() == 2 * reward, "the counter rises by the reward");

        mine.collect(EPOCH, whole.recipient);
        _collectedWas(EPOCH, whole.recipient, 0, everything, PAYEE, COLLECTOR);
        require(token.balanceOf(whole.recipient) == 0 && token.balanceOf(PAYEE) == everything, "a tip above the reward");
        vm.stopPrank();

        // 3 x 13,888.888888888888888888 = 41,666.666666666666666664: two base units of the
        // budget are never created.
        require(token.minedTotal() == 41_666_666666666666666664 && token.totalSupply() == token.minedTotal(), "the sum");
        require(token.balanceOf(COLLECTOR) == 0, "the sender of the collections received nothing");
    }

    // ------------------------------------------------------------------ once, and only when final

    function testASecondCollectionIsRefusedAndCreatesNothing() public {
        address recipient = _oneVerifiedClaim(TIP_WITH_PAYEE);
        vm.warp(PROOFS_CLOSED);
        mine.collect(EPOCH, recipient);
        uint256 mined = token.minedTotal();

        vm.expectRevert(abi.encodeWithSelector(CoreMine.AlreadyCollected.selector, EPOCH, recipient));
        mine.collect(EPOCH, recipient);
        vm.warp(PROOFS_CLOSED + 50 * W);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.AlreadyCollected.selector, EPOCH, recipient));
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, recipient);
        require(token.minedTotal() == mined && mined == B, "nothing more was created");
    }

    function testCollectionIsRefusedUntilTheProofDeadlineAndNeedsNoTransactionAfterIt() public {
        address recipient = _oneVerifiedClaim(NO_TIP);

        vm.expectRevert(
            abi.encodeWithSelector(CoreMine.EpochNotFinal.selector, EPOCH, CoreMine.State.ProofWindow)
        );
        mine.collect(EPOCH, recipient);
        // The last second of the proof window.
        vm.warp(PROOFS_CLOSED - 1);
        vm.expectRevert(
            abi.encodeWithSelector(CoreMine.EpochNotFinal.selector, EPOCH, CoreMine.State.ProofWindow)
        );
        mine.collect(EPOCH, recipient);
        require(token.minedTotal() == 0 && _stateOfClaim(EPOCH, recipient) == CoreMine.ClaimState.Verified, "nothing");

        // One second later the epoch is final by the clock alone: the reads say so before any
        // transaction, and the first transaction after the proof is the collection itself.
        vm.warp(PROOFS_CLOSED);
        require(mine.stateOf(EPOCH) == CoreMine.State.Final, "final with no transaction");
        (bool isFinal, uint256 reward) = mine.rewardOf(EPOCH);
        require(isFinal && reward == B, "the reward is readable");
        mine.collect(EPOCH, recipient);
        require(token.balanceOf(recipient) == B, "collected: one claim with a tip of zero takes the whole budget");
    }

    function testInAFinalEpochARecipientWithNoProofOrOnlyARefusedProofCollectsNothing() public {
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof memory proven = _commit(TIP_WITH_PAYEE);
        // A proof whose commitment was never recorded: tip-vectors.json, under-leaves-root-of-5.
        CoreMine.Proof memory refused = _published(UNDER_LEAVES_OF_5);
        address neverProved = _published(UNDER_LEAVES_OF_8).recipient;
        vm.warp(PROOFS_OPEN);
        mine.prove(proven);
        require(_refusal(refused) == CoreMine.CommitmentMissing.selector, "its only proof is refused");
        require(refused.recipient != proven.recipient && neverProved != proven.recipient, "three recipients");

        vm.warp(PROOFS_CLOSED);
        require(mine.stateOf(EPOCH) == CoreMine.State.Final && mine.epoch(EPOCH).count == 1, "final, one claim");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.NoVerifiedClaim.selector, EPOCH, neverProved));
        mine.collect(EPOCH, neverProved);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.NoVerifiedClaim.selector, EPOCH, refused.recipient));
        mine.collect(EPOCH, refused.recipient);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.NoVerifiedClaim.selector, EPOCH, COLLECTOR));
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, COLLECTOR);
        require(token.totalSupply() == 0, "nothing was created");

        // The claim that was verified is untouched by the refusals.
        mine.collect(EPOCH, proven.recipient);
        require(token.minedTotal() == B, "and takes the whole budget, as the one claim it is");
    }

    // ------------------------------------------------------------------ rewardOf

    function testRewardOfReportsFinalityAndTheRewardOfEachClaim() public {
        (bool isFinal, uint256 reward) = mine.rewardOf(1);
        require(!isFinal && reward == 0, "an epoch not started is not final");
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof memory open = _commit(UNDER_LEAVES_OF_3);
        CoreMine.Proof memory none = _commit(UNDER_LEAVES_OF_5);
        CoreMine.Proof memory whole = _commit(UNDER_LEAVES_OF_8);
        (isFinal, reward) = mine.rewardOf(EPOCH);
        require(!isFinal && reward == 0, "the work window");

        vm.warp(PROOFS_OPEN);
        mine.prove(open);
        mine.prove(none);
        (isFinal, reward) = mine.rewardOf(EPOCH);
        require(!isFinal && reward == 0, "before its proof deadline an epoch is not final: the count can grow");
        // Epoch 1 has no verified claim; its proof deadline is the commitment deadline of epoch 2.
        (isFinal, reward) = mine.rewardOf(1);
        require(isFinal && reward == 0, "a final epoch with no claim: zero");

        vm.warp(PROOFS_CLOSED - 1);
        mine.prove(whole);
        (isFinal, reward) = mine.rewardOf(EPOCH);
        require(!isFinal && reward == 0, "the last second of the proof window");
        vm.warp(PROOFS_CLOSED);
        (isFinal, reward) = mine.rewardOf(EPOCH);
        // tip-vectors.json, rewards `three-claims`: the budget over three.
        require(isFinal && reward == 13_888_888888888888888888, "final: the stored budget over the count");
        mine.collect(EPOCH, open.recipient);
        (isFinal, reward) = mine.rewardOf(EPOCH);
        require(isFinal && reward == 13_888_888888888888888888, "a collection does not change it");
        (isFinal, reward) = mine.rewardOf(4);
        require(!isFinal && reward == 0, "an epoch not yet started");
    }

    // ------------------------------------------------------------------ epochs that pay nothing

    function testAnEpochWithNoVerifiedClaimAndAVoidEpochCreateNothing() public {
        address recipient = _oneVerifiedClaim(NO_TIP);
        vm.warp(PROOFS_CLOSED);
        // Epoch 1: final, no verified claim.
        vm.expectRevert(abi.encodeWithSelector(CoreMine.NoVerifiedClaim.selector, 1, recipient));
        mine.collect(1, recipient);
        // Epoch 3: started by the proof, at the commitment deadline of epoch 2, and left without
        // a seed until its own commitment deadline, which is now.
        require(mine.latestEpoch() == 3 && mine.stateOf(3) == CoreMine.State.Void, "epoch 3 is void");
        vm.warp(PROOFS_CLOSED + W + P);
        require(mine.stateOf(3) == CoreMine.State.Void, "and stays void");
        (bool isFinal, uint256 reward) = mine.rewardOf(3);
        require(!isFinal && reward == 0, "a void epoch is never final");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.EpochNotFinal.selector, 3, CoreMine.State.Void));
        mine.collect(3, recipient);
        vm.expectRevert(abi.encodeWithSelector(CoreMine.EpochNotFinal.selector, 9, CoreMine.State.NotStarted));
        mine.collect(9, recipient);
        require(token.totalSupply() == 0 && token.minedTotal() == 0, "nothing was created");
    }

    /// The mine has an era of three seeded epochs. The claim is in epoch 2, of the first era.
    /// The proof started epoch 3, which gets no seed. Fifteen more epochs start, every third of
    /// them void, so that the mine is in its fourth era, where an epoch's budget is an eighth of
    /// the first. tip-vectors.json, rewards `one-claim`: the collection pays from the stored
    /// budget of epoch 2.
    function testARewardIsCollectedManyEpochsLaterSomeOfThemVoidFromItsOwnEpochsBudget() public {
        address recipient = _oneVerifiedClaim(TIP_WITH_PAYEE);
        require(mine.latestEpoch() == 3, "the proof started epoch 3");
        uint256 voidEpochs = 1;
        for (uint256 number = 4; number <= 18; number++) {
            vm.warp(mine.epoch(number - 1).commitDeadline);
            vm.roll(miningVm.getBlockNumber() + 1);
            require(mine.advance() == CoreMine.Step.StartEpoch && mine.latestEpoch() == number, "the next epoch");
            if (number % 3 == 0) {
                voidEpochs++;
                continue;
            }
            miningVm.setBlockhash(miningVm.getBlockNumber(), keccak256(abi.encode("a later starting block", number)));
            vm.roll(miningVm.getBlockNumber() + 1);
            require(mine.advance() == CoreMine.Step.FixSeed, "with its seed");
        }
        require(voidEpochs == 6 && mine.stateOf(3) == CoreMine.State.Void, "six of them void");
        require(mine.seededCount() == 12 && mine.currentEra() == 4, "the fourth era");
        require(mine.epoch(17).budget == B >> 3 && mine.epoch(EPOCH).budget == B, "budgets as stored at each start");
        vm.warp(mine.epoch(18).commitDeadline + 40 * W);
        (, uint256 toRecipient, uint256 toPayee) = _row(5, "one-claim", B, 1, 20 ether);

        vm.prank(COLLECTOR);
        mine.collect(EPOCH, recipient);
        require(token.balanceOf(recipient) == toRecipient && token.balanceOf(PAYEE) == toPayee, "the first-era amounts");
        require(token.minedTotal() == B, "the whole first-era budget of epoch 2");
    }

    // ------------------------------------------------------------------ a creation that fails

    /// The token's code is replaced, for the length of the failing collection only, by a
    /// stand-in that refuses the second creation it is asked for.
    function testWhenTheSecondCreationFailsNothingIsCreatedAndTheClaimStaysCollectable() public {
        _aFailingCreationUndoesTheWholeCollection(2);
    }

    function testWhenTheFirstCreationFailsNothingIsCreatedAndTheClaimStaysCollectable() public {
        _aFailingCreationUndoesTheWholeCollection(1);
    }

    function _aFailingCreationUndoesTheWholeCollection(uint256 failing) internal {
        // A tip below the reward to a named payee: two creations, the recipient's first.
        address recipient = _oneVerifiedClaim(TIP_WITH_PAYEE);
        vm.warp(PROOFS_CLOSED);
        bytes memory tokenCode = address(token).code;
        vm.etch(address(token), type(TokenThatRefusesOneCreation).runtimeCode);
        TokenThatRefusesOneCreation standIn = TokenThatRefusesOneCreation(address(token));
        standIn.refuse(failing);

        uint256 latest = mine.latestEpoch();
        vm.expectRevert(abi.encodeWithSelector(TokenThatRefusesOneCreation.CreationRefused.selector, failing));
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, recipient);

        require(standIn.creations() == 0, "no creation stands, the first included");
        require(standIn.created(recipient) == 0 && standIn.created(PAYEE) == 0, "nothing was created for either");
        (CoreMine.ClaimState state, uint256 tip, address paidTo) = mine.claim(EPOCH, recipient);
        require(state == CoreMine.ClaimState.Verified, "the claim is not marked collected");
        require(tip == 20 ether && paidTo == PAYEE, "and holds its terms");
        require(mine.latestEpoch() == latest, "the start the call carried is undone with it");

        // The stand-in without a refusal shows the order: the recipient's creation, then the payee's.
        standIn.refuse(0);
        uint256 beforeTheTrial = miningVm.snapshotState();
        mine.collect(EPOCH, recipient);
        require(standIn.creations() == 2 && standIn.created(recipient) != 0, "two creations when none is refused");
        miningVm.revertToState(beforeTheTrial);

        // With the token back, a later collection succeeds: tip-vectors.json, rewards `one-claim`.
        vm.etch(address(token), tokenCode);
        (, uint256 toRecipient, uint256 toPayee) = _row(5, "one-claim", B, 1, 20 ether);
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, recipient);
        require(token.balanceOf(recipient) == toRecipient && token.balanceOf(PAYEE) == toPayee, "paid in full");
        require(token.minedTotal() == B, "the reward, once");
        require(_stateOfClaim(EPOCH, recipient) == CoreMine.ClaimState.Collected, "and marked");
    }

    /// The same with the token itself: its ceiling refuses the second creation. The mine is made
    /// to have created, before the collection, everything the schedule allows at that time less
    /// the recipient's share, so that the recipient's creation fits and the payee's does not.
    function testWhenTheTokensCeilingRefusesTheSecondCreationTheFirstIsUndone() public {
        address recipient = _oneVerifiedClaim(TIP_WITH_PAYEE);
        vm.warp(PROOFS_CLOSED);
        // Three whole work windows have passed since the earliest start.
        require(token.minedCeiling() == 3 * B, "the ceiling at the proof deadline of epoch 2");
        (, uint256 toRecipient, uint256 toPayee) = _row(5, "one-claim", B, 1, 20 ether);
        vm.prank(address(mine));
        token.mint(STRANGER, 3 * B - toRecipient);

        vm.expectRevert(
            abi.encodeWithSelector(CoreToken.MintAboveCeiling.selector, 3 * B + toPayee, 3 * B)
        );
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, recipient);
        require(token.balanceOf(recipient) == 0 && token.balanceOf(PAYEE) == 0, "nothing created for either");
        require(token.minedTotal() == 3 * B - toRecipient, "the mined counter is where it was");
        require(_stateOfClaim(EPOCH, recipient) == CoreMine.ClaimState.Verified, "the claim is not marked collected");

        // One work window later the schedule has room, and the same collection pays in full.
        vm.warp(PROOFS_CLOSED + W);
        mine.collect(EPOCH, recipient);
        require(token.balanceOf(recipient) == toRecipient && token.balanceOf(PAYEE) == toPayee, "paid in full");
    }

    // ------------------------------------------------------------------ advance

    function testACollectionThatPaysSentAloneWhenAStartIsDueStartsTheEpoch() public {
        address recipient = _oneVerifiedClaim(NO_TIP);
        vm.warp(PROOFS_CLOSED);
        vm.roll(miningVm.getBlockNumber() + 1);
        // The proof started epoch 3 at the commitment deadline of epoch 2. It got no seed, so
        // it is void at its own commitment deadline, and epoch 4 can start.
        (,,,,,, CoreMine.Step due) = mine.latest();
        require(due == CoreMine.Step.StartEpoch && mine.latestEpoch() == 3, "a start is due");

        vm.prank(COLLECTOR);
        mine.collect(EPOCH, recipient);

        require(mine.latestEpoch() == 4, "the collection started epoch 4");
        require(mine.epoch(4).start == PROOFS_CLOSED, "at the time of the collection");
        require(token.balanceOf(recipient) == B, "and paid");
    }

    function testARefusedCollectionSentAloneWhenAStartIsDueLeavesNoNewEpochBehind() public {
        address recipient = _oneVerifiedClaim(NO_TIP);
        vm.warp(PROOFS_CLOSED);
        vm.roll(miningVm.getBlockNumber() + 1);
        (,,,,,, CoreMine.Step due) = mine.latest();
        require(due == CoreMine.Step.StartEpoch && mine.latestEpoch() == 3, "a start is due");

        // A recipient with no verified claim, the void epoch, and an epoch not yet started.
        require(_collectionRefusal(EPOCH, STRANGER) == CoreMine.NoVerifiedClaim.selector, "no claim");
        require(mine.latestEpoch() == 3, "no new epoch");
        require(_collectionRefusal(3, recipient) == CoreMine.EpochNotFinal.selector, "a void epoch");
        require(mine.latestEpoch() == 3, "no new epoch");
        // Epoch 4 would exist had the start stood, and would then be refused as not final.
        require(_collectionRefusal(4, recipient) == CoreMine.EpochNotFinal.selector, "no such epoch");
        require(mine.latestEpoch() == 3 && mine.epoch(4).start == 0, "no new epoch");

        // In the same state the collection that pays starts it; and a second collection,
        // refused, undoes nothing that the first one did.
        mine.collect(EPOCH, recipient);
        require(mine.latestEpoch() == 4, "the collection that pays starts epoch 4");
        require(_collectionRefusal(EPOCH, recipient) == CoreMine.AlreadyCollected.selector, "a second collection");
        require(mine.latestEpoch() == 4 && token.totalSupply() == B, "changes nothing");
    }

    // ------------------------------------------------------------------ helpers

    /// Epoch 2 in its proof window with one verified claim: the published submission `index`,
    /// proved by the relayer.
    function _oneVerifiedClaim(uint256 index) internal returns (address recipient) {
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof memory proof = _commit(index);
        vm.warp(PROOFS_OPEN);
        vm.prank(RELAYER);
        mine.prove(proof);
        return proof.recipient;
    }
}
