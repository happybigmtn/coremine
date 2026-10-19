// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {vectorsVm} from "./PrrpMineCommitments.t.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {MineOnALayerTheTestSets} from "./AdvanceMine.sol";
import {
    ManyItems,
    TokenThatFailsForOneAddress,
    MineThatStartsAnItemWithTooLittleGas,
    MineWhoseItemsNeedFiveMillionGas,
    FrameGas
} from "./ManyItems.sol";
import {PUBLIC_CHAIN} from "prrp-chain-facts/ChainFacts.sol";

/// @notice Entry points that carry several items (specification annex `token-and-mining.md`,
/// section 3.8; annex `decentralized-operation.md`, section 9.2; the specification's property 8:
/// in a mining entry point with several items, no item's failure changes the outcome of
/// another). `proveMany` takes several proofs and `collectMany` several collections; each item
/// succeeds or is skipped by itself and is reported in an event.
///
/// The mine is the HyperEVM build, at the address the published vectors use, with its token. The
/// claims come from the proofs of short computations on the test modulus (`ShortProofs`); every
/// reward and split is a row of `rewards` in `docs/specs/perp-mining-vectors/tip-vectors.json`.
/// Nothing here says anything about the real modulus, the real workload or the setup assumption.
contract PrrpMineManyItemsTest is ManyItems {
    event RawProofCallDebug(uint256 requestedCallGas, MiningVm.Log[] entries);
    bytes32 constant EPOCH_STARTED = keccak256("EpochStarted(uint256,uint256,uint256,uint256,uint256)");
    bytes32 constant ADVANCE_SKIPPED = keccak256("AdvanceSkipped(uint8)");

    function setUp() public {
        _readVectors();
        _build(SHORT_SQUARINGS, SHORT_ROUNDS, B, H);
    }

    // ------------------------------------------------------------------ a failing item, by its place

    /// Five proofs, of which one has a wrong proof value, in turn the first, the middle and the
    /// last: the other four are verified exactly as when all five are good.
    function testAFailingProofAtTheFirstAMiddleAndTheLastPlaceLeavesEveryOtherProofVerified() public {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 5, 0, address(0));
        vm.warp(PROOFS_OPEN);

        uint256[3] memory places = [uint256(0), 2, 4];
        for (uint256 p = 0; p < 3; p++) {
            uint256 state = miningVm.snapshotState();
            bytes memory good = proofs[places[p]].proofValue;
            proofs[places[p]].proofValue = _two();
            (bool succeeded, Outcome[] memory outcomes) = _proveMany(proofs, 0);
            require(succeeded, "the call succeeds though an item fails");
            for (uint256 i = 0; i < 5; i++) {
                (CoreMine.ClaimState claimed, uint256 tip, address paidTo) = mine.claim(EPOCH, proofs[i].recipient);
                if (i == places[p]) {
                    require(
                        _isSkippedFor(outcomes[i], CoreMine.ProofEquationNotSatisfied.selector),
                        "the failing proof is reported as skipped, with its place and the reason"
                    );
                    require(claimed == CoreMine.ClaimState.None, "and leaves no claim");
                } else {
                    require(_isDone(outcomes[i]), "every other proof is verified");
                    require(
                        claimed == CoreMine.ClaimState.Verified && tip == 0 && paidTo == address(0),
                        "with the claim it has when all five are good"
                    );
                }
            }
            require(mine.epoch(EPOCH).count == 4, "four verified claims");
            proofs[places[p]].proofValue = good;
            miningVm.revertToState(state);
        }

        (, Outcome[] memory all) = _proveMany(proofs, 0);
        for (uint256 i = 0; i < 5; i++) {
            require(_isDone(all[i]), "all five are good by themselves");
        }
        require(mine.epoch(EPOCH).count == 5, "five verified claims");
    }

    /// One call with a proof for each way a single `prove` refuses early or late, between good
    /// proofs: each is skipped for the reason `prove` gives, and the good ones are verified.
    function testEachRefusedProofIsSkippedForTheReasonASingleProofIsRefusedFor() public {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 8, 0, address(0));
        vm.warp(PROOFS_OPEN);
        mine.prove(proofs[1]);
        proofs[2].number = 1;
        proofs[3].tip = B + 1;
        proofs[4].result = short.results[5];
        proofs[5].hint = uint16(short.hints[5] + 1);
        proofs[6].number = 9;

        (bool succeeded, Outcome[] memory outcomes) = _proveMany(proofs, 0);
        require(succeeded, "the call succeeds");
        require(_isDone(outcomes[0]) && _isDone(outcomes[7]), "the good proofs at both ends are verified");
        require(_isSkippedFor(outcomes[1], CoreMine.ClaimAlreadyVerified.selector), "already verified");
        require(_isSkippedFor(outcomes[2], CoreMine.NotInProofWindow.selector), "an epoch that is final");
        require(_isSkippedFor(outcomes[3], CoreMine.TipAboveMaximum.selector), "a tip above the maximum");
        require(_isSkippedFor(outcomes[4], CoreMine.CommitmentMissing.selector), "another recipient's result");
        require(_isSkippedFor(outcomes[5], CoreMine.CandidateNotPrime.selector), "a hint that gives no prime");
        require(_isSkippedFor(outcomes[6], CoreMine.NotInProofWindow.selector), "an epoch not started");
        require(mine.epoch(EPOCH).count == 3, "the one proved before, and the two good proofs");
        require(_verified(proofs[1].recipient), "the claim proved before stands as it was");
    }

    /// A proof whose result or proof value is not 256 bytes, or whose path is longer than the
    /// longest path, is skipped before it is started.
    function testAProofOfTheWrongSizeIsSkippedBeforeItIsStarted() public {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 4, 0, address(0));
        vm.warp(PROOFS_OPEN);
        proofs[0].result = new bytes(255);
        proofs[1].proofValue = new bytes(100_000);
        proofs[2].path = new bytes32[](25);

        (bool succeeded, Outcome[] memory outcomes) = _proveMany(proofs, 0);
        require(succeeded, "the call succeeds");
        require(_isSkippedFor(outcomes[0], CoreMine.ResultNot256Bytes.selector), "a result of 255 bytes");
        require(_isSkippedFor(outcomes[1], CoreMine.ProofValueNot256Bytes.selector), "a proof value of 100,000");
        require(_isSkippedFor(outcomes[2], CoreMine.PathTooLong.selector), "a path of 25 siblings");
        require(_isDone(outcomes[3]) && mine.epoch(EPOCH).count == 1, "the good proof after them is verified");
    }

    /// Why a proof of the wrong size is skipped before it is started: the call keeps back one
    /// reserve for each item still to report, and reading an item must cost no more than that,
    /// whatever its sender put in it. A call that carries a result of 300,000 bytes and, in
    /// another proof, a proof value of 300,000 bytes, given what the same call with no item uses
    /// and two reserves more, reports both and does not fail; making either proof ready for a
    /// call of its own would take about ten reserves.
    function testReportingAProofOfAnySizeCostsLessThanTheReserveKeptForIt() public {
        _startAndFixSeed(HASH_ONE);
        CoreMine.Proof[] memory proofs = new CoreMine.Proof[](2);
        proofs[0] = _submission(STRANGER, new bytes(256), new bytes(300_000), 0, 0, address(0));
        proofs[1] = _submission(RELAYER, new bytes(300_000), new bytes(256), 0, 0, address(0));
        proofs[0].number = 1;
        proofs[1].number = 1;
        FrameGas frame = new FrameGas();

        (bool succeeded, uint256 none) =
            frame.used(address(0), address(mine), 0, abi.encodeCall(CoreMine.proveMany, (new CoreMine.Proof[](0))));
        require(succeeded, "a call with no item");
        miningVm.recordLogs();
        (succeeded,) = frame.used(
            address(0), address(mine), none + 2 * mine.itemReserveGas(), abi.encodeCall(CoreMine.proveMany, (proofs))
        );
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        require(succeeded, "the call does not fail: reporting each proof took less than one reserve");
        require(logs.length == 2, "and both proofs are reported");
        require(logs[0].topics[0] == PROOF_SKIPPED && logs[1].topics[0] == PROOF_SKIPPED, "as skipped");
    }

    // ------------------------------------------------------------------ the sender of the transaction

    /// tip-vectors.json, rewards `one-claim`: a tip of 20 PRRP, here offered to whoever submits
    /// the proof. Sent inside `proveMany`, the address to pay is the sender of the transaction.
    /// The inner call's own sender is the mine: a build that stored that address would pay the
    /// tip to the mine, and fails here.
    function testAnOpenTipSentInsideProveManyIsStoredForAndPaidToTheSenderOfTheTransaction() public {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 1, 20 ether, address(0));
        vm.warp(PROOFS_OPEN);

        miningVm.recordLogs();
        vm.prank(RELAYER);
        mine.proveMany(proofs);
        _claimVerifiedWas(proofs[0].recipient, 20 ether, RELAYER, RELAYER);
        (CoreMine.ClaimState claimed, uint256 tip, address paidTo) = mine.claim(EPOCH, proofs[0].recipient);
        require(claimed == CoreMine.ClaimState.Verified && tip == 20 ether, "a verified claim with its tip");
        require(paidTo == RELAYER, "the address to pay is the sender of the transaction");
        require(paidTo != address(mine), "never the mining contract itself");

        (, uint256 toRecipient, uint256 toPayee) = _row(5, "one-claim", B, 1, 20 ether);
        vm.warp(PROOFS_CLOSED);
        miningVm.recordLogs();
        vm.prank(COLLECTOR);
        mine.collectMany(_collections(proofs));
        uint256 creations = _collectedWas(EPOCH, proofs[0].recipient, toRecipient, toPayee, RELAYER, COLLECTOR);
        require(creations == 2, "two creations");
        require(token.balanceOf(RELAYER) == 20 ether && toPayee == 20 ether, "the tip reached the proof's sender");
        require(token.balanceOf(proofs[0].recipient) == toRecipient, "the recipient has the rest");
        require(token.balanceOf(address(mine)) == 0 && token.balanceOf(COLLECTOR) == 0, "nobody else has anything");
    }

    /// A good proof and a payable collection sent straight to the inner entry points, by the
    /// sender a relayer would be, by the token, by the recipient and by the zero address, each
    /// naming itself or the mine as the sender to record: all are refused and leave nothing.
    function testTheInnerEntryPointsRefuseAnyCallerButTheMineItself() public {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 2, 20 ether, address(0));
        vm.warp(PROOFS_OPEN);
        mine.prove(proofs[1]);
        address[5] memory callers = [RELAYER, address(token), proofs[0].recipient, address(0), address(this)];

        for (uint256 i = 0; i < callers.length; i++) {
            for (uint256 named = 0; named < 2; named++) {
                vm.prank(callers[i]);
                vm.expectRevert(abi.encodeWithSelector(CoreMine.OnlyTheMineItself.selector, callers[i]));
                mine.proveItem(proofs[0], named == 0 ? callers[i] : address(mine));
            }
        }
        require(mine.epoch(EPOCH).count == 1, "a good proof sent to the inner entry point verifies nothing");

        vm.warp(PROOFS_CLOSED);
        for (uint256 i = 0; i < callers.length; i++) {
            vm.prank(callers[i]);
            vm.expectRevert(abi.encodeWithSelector(CoreMine.OnlyTheMineItself.selector, callers[i]));
            mine.collectItem(EPOCH, proofs[1].recipient, callers[i]);
        }
        require(token.totalSupply() == 0, "a payable collection sent to the inner entry point creates nothing");
        require(_stateOfClaim(EPOCH, proofs[1].recipient) == CoreMine.ClaimState.Verified, "and marks nothing");

        // The same two items are taken through the entry points that carry them.
        mine.collectMany(_collections(proofs));
        require(token.totalSupply() == B, "the collection is payable: it was the caller that was refused");
    }

    // ------------------------------------------------------------------ a collection that cannot be paid

    /// tip-vectors.json, rewards `one-claim`. Epoch 2 is final and holds one verified claim.
    /// An item for a recipient that sent no proof, and one for a recipient whose only proof was
    /// refused, are skipped; the verified claim's reward is collected by the item between them.
    function testInAFinalEpochAnItemForARecipientWithNoProofOrOnlyARefusedProofIsSkipped() public {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 2, 20 ether, PAYEE);
        vm.warp(PROOFS_OPEN);
        proofs[1].proofValue = _two();
        (, Outcome[] memory proved) = _proveMany(proofs, 0);
        require(_isDone(proved[0]) && proved[1].skipped, "one verified claim and one refused proof");
        (, uint256 toRecipient, uint256 toPayee) = _row(5, "one-claim", B, 1, 20 ether);

        vm.warp(PROOFS_CLOSED);
        CoreMine.Collection[] memory items = new CoreMine.Collection[](3);
        items[0] = CoreMine.Collection(EPOCH, STRANGER);
        items[1] = CoreMine.Collection(EPOCH, proofs[0].recipient);
        items[2] = CoreMine.Collection(EPOCH, proofs[1].recipient);
        (bool succeeded, Outcome[] memory outcomes) = _collectMany(items, 0);

        require(succeeded, "the call succeeds");
        require(_isSkippedFor(outcomes[0], CoreMine.NoVerifiedClaim.selector), "no proof: skipped");
        require(_isDone(outcomes[1]), "the verified claim is paid");
        require(_isSkippedFor(outcomes[2], CoreMine.NoVerifiedClaim.selector), "only a refused proof: skipped");
        require(token.balanceOf(STRANGER) == 0 && token.balanceOf(proofs[1].recipient) == 0, "nothing for either");
        require(token.balanceOf(proofs[0].recipient) == toRecipient && token.balanceOf(PAYEE) == toPayee, "the row");
        require(token.minedTotal() == B && token.totalSupply() == B, "one reward was created and nothing else");
        require(_stateOfClaim(EPOCH, STRANGER) == CoreMine.ClaimState.None, "no claim appears for the stranger");
        require(_stateOfClaim(EPOCH, proofs[1].recipient) == CoreMine.ClaimState.None, "nor for the refused one");
    }

    /// tip-vectors.json, rewards `three-claims`. Items for a reward already collected, a void
    /// epoch, an epoch not yet final and an epoch not started are skipped beside ones that pay.
    function testACollectionThatCannotBePaidIsSkippedForTheReasonASingleCollectionIsRefusedFor() public {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShortWithPayees(short, 3, 20 ether);
        vm.warp(PROOFS_OPEN);
        mine.proveMany(proofs);
        (uint256 reward, uint256 toRecipient, uint256 toPayee) = _row(6, "three-claims", B, 3, 20 ether);

        vm.warp(PROOFS_CLOSED);
        mine.collect(EPOCH, proofs[1].recipient);
        // Epoch 3 started with the proofs and got no seed; the single collection started epoch 4.
        require(mine.stateOf(3) == CoreMine.State.Void && mine.latestEpoch() == 4, "a void epoch and a new one");
        CoreMine.Collection[] memory items = new CoreMine.Collection[](6);
        items[0] = CoreMine.Collection(EPOCH, proofs[0].recipient);
        items[1] = CoreMine.Collection(EPOCH, proofs[1].recipient);
        items[2] = CoreMine.Collection(3, proofs[0].recipient);
        items[3] = CoreMine.Collection(4, proofs[0].recipient);
        items[4] = CoreMine.Collection(77, proofs[0].recipient);
        items[5] = CoreMine.Collection(EPOCH, proofs[2].recipient);
        (bool succeeded, Outcome[] memory outcomes) = _collectMany(items, 0);

        require(succeeded, "the call succeeds");
        require(_isDone(outcomes[0]) && _isDone(outcomes[5]), "the two rewards not yet collected are paid");
        require(_isSkippedFor(outcomes[1], CoreMine.AlreadyCollected.selector), "already collected");
        require(_isSkippedFor(outcomes[2], CoreMine.EpochNotFinal.selector), "a void epoch");
        require(_isSkippedFor(outcomes[3], CoreMine.EpochNotFinal.selector), "an epoch just started");
        require(_isSkippedFor(outcomes[4], CoreMine.EpochNotFinal.selector), "an epoch not started");
        for (uint256 i = 0; i < 3; i++) {
            require(token.balanceOf(proofs[i].recipient) == toRecipient, "each recipient has its share once");
            require(token.balanceOf(_payeeOf(i)) == toPayee, "each payee has its tip once");
        }
        require(token.minedTotal() == 3 * reward, "three rewards, none twice");
    }

    // ------------------------------------------------------------------ a creation that fails

    /// tip-vectors.json, rewards `three-claims`: each collection creates for the recipient and
    /// then for the payee. The token refuses the creation for one claim's payee, the second
    /// creation of that item: the item is undone alone, with its first creation and its mark,
    /// and the other two stand. In turn the first, the middle and the last item.
    function testWhenACreationFailsForOneItemThatItemIsUndoneAloneWithBothCreationsAndTheMark() public {
        (CoreMine.Proof[] memory proofs, TokenThatFailsForOneAddress standIn) = _threeClaimsAndAStandInToken();
        (, uint256 toRecipient, uint256 toPayee) = _row(6, "three-claims", B, 3, 20 ether);

        for (uint256 failing = 0; failing < 3; failing++) {
            uint256 state = miningVm.snapshotState();
            standIn.failFor(_payeeOf(failing), false);
            (bool succeeded, Outcome[] memory outcomes) = _collectMany(_collections(proofs), 0);
            require(succeeded, "the call succeeds though a creation failed");
            for (uint256 i = 0; i < 3; i++) {
                address recipient = proofs[i].recipient;
                if (i == failing) {
                    require(
                        _isSkippedFor(outcomes[i], TokenThatFailsForOneAddress.CreationRefused.selector),
                        "the item is reported as skipped, with the token's reason"
                    );
                    require(standIn.created(recipient) == 0, "its first creation is undone");
                    require(standIn.created(_payeeOf(i)) == 0, "its second never stood");
                    require(_stateOfClaim(EPOCH, recipient) == CoreMine.ClaimState.Verified, "the mark is undone");
                } else {
                    require(_isDone(outcomes[i]), "the other items are paid");
                    require(standIn.created(recipient) == toRecipient, "the recipient's amount of the row");
                    require(standIn.created(_payeeOf(i)) == toPayee, "the payee's amount of the row");
                    require(_stateOfClaim(EPOCH, recipient) == CoreMine.ClaimState.Collected, "and marked");
                }
            }
            require(standIn.creations() == 4, "four creations stand: two for each of the other items");
            miningVm.revertToState(state);
        }
    }

    /// The same when the creation that fails is the item's first, the recipient's.
    function testWhenTheFirstCreationOfAnItemFailsTheItemIsUndoneAndTheOthersStand() public {
        (CoreMine.Proof[] memory proofs, TokenThatFailsForOneAddress standIn) = _threeClaimsAndAStandInToken();
        (, uint256 toRecipient, uint256 toPayee) = _row(6, "three-claims", B, 3, 20 ether);
        standIn.failFor(proofs[1].recipient, false);

        (bool succeeded, Outcome[] memory outcomes) = _collectMany(_collections(proofs), 0);
        require(succeeded && _isDone(outcomes[0]) && _isDone(outcomes[2]), "the first and the last are paid");
        require(_isSkippedFor(outcomes[1], TokenThatFailsForOneAddress.CreationRefused.selector), "the middle is not");
        require(standIn.created(proofs[1].recipient) == 0 && standIn.created(_payeeOf(1)) == 0, "nothing for it");
        require(_stateOfClaim(EPOCH, proofs[1].recipient) == CoreMine.ClaimState.Verified, "and no mark");
        require(standIn.created(proofs[0].recipient) == toRecipient && standIn.created(_payeeOf(2)) == toPayee, "rows");
        require(standIn.creations() == 4, "four creations stand");
    }

    // ------------------------------------------------------------------ an item that runs out of gas

    /// tip-vectors.json, rewards `three-claims`. The token uses up all the gas it is given when
    /// it creates for one claim's payee, so that item runs out of gas, whatever it is given. In
    /// turn the first, the middle and the last item, and at every amount of gas for the call from
    /// well above its need down to where no item can start: the call never fails; the item that
    /// runs out is reported as skipped and leaves nothing; and every other item is either paid in
    /// full or reported as not started for want of gas, never left half done.
    function testAnItemThatRunsOutOfGasIsRecordedAndUndoesNoOtherItemAtAnyPlaceAndAnyGas() public {
        (CoreMine.Proof[] memory proofs, TokenThatFailsForOneAddress standIn) = _threeClaimsAndAStandInToken();
        (, uint256 toRecipient, uint256 toPayee) = _row(6, "three-claims", B, 3, 20 ether);
        (, uint256 most) = mine.itemGas();
        // With this the call has, beside its reserve for three items, what its advance and the
        // sending of a transaction can cost. It is below the least gas of an item.
        uint256 enoughToReport = 3 * mine.itemReserveGas() + 300_000;

        for (uint256 failing = 0; failing < 3; failing++) {
            standIn.failFor(_payeeOf(failing), true);
            uint256 allPaid;
            for (uint256 gasGiven = 3 * most + enoughToReport; gasGiven >= enoughToReport; gasGiven -= 23_000) {
                uint256 state = miningVm.snapshotState();
                (bool succeeded, Outcome[] memory outcomes) = _collectMany(_collections(proofs), gasGiven);
                require(succeeded, "the call does not fail, so what earlier items did stands");
                uint256 paid;
                for (uint256 i = 0; i < 3; i++) {
                    address recipient = proofs[i].recipient;
                    if (_isDone(outcomes[i])) {
                        require(i != failing, "the item that runs out is never paid");
                        require(standIn.created(recipient) == toRecipient, "a paid item is paid in full");
                        require(standIn.created(_payeeOf(i)) == toPayee, "to its payee too");
                        require(_stateOfClaim(EPOCH, recipient) == CoreMine.ClaimState.Collected, "and marked");
                        paid++;
                    } else {
                        require(
                            outcomes[i].reason == bytes4(0) || outcomes[i].reason == CoreMine.ItemGasBelowMinimum.selector,
                            "skipped: it ran out of gas, or was not started"
                        );
                        require(i == failing || outcomes[i].reason != bytes4(0), "only the failing item runs out");
                        require(standIn.created(recipient) == 0 && standIn.created(_payeeOf(i)) == 0, "nothing");
                        require(_stateOfClaim(EPOCH, recipient) == CoreMine.ClaimState.Verified, "and no mark");
                    }
                }
                require(standIn.creations() == 2 * paid, "exactly the creations of the paid items stand");
                if (paid == 2) allPaid++;
                if (gasGiven == 3 * most + enoughToReport) {
                    require(paid == 2, "with gas to spare, both other items are paid");
                    require(_isSkippedFor(outcomes[failing], bytes4(0)), "and the failing one ran out of gas");
                }
                miningVm.revertToState(state);
            }
            require(allPaid != 0, "the sweep reached amounts at which both others were paid");
        }
    }

    /// Over a chain layer whose least gas of an item is far below what a proof needs, a proof can
    /// be started with too little gas. It runs out and is reported as skipped: with no reason,
    /// or, when the gas ran out inside the built-in operation, with that operation's failure as
    /// the reason. The proofs before it stand. The sweep runs from gas for all three proofs down
    /// to gas for none, and finds amounts at which a proof ran out after two, and after one,
    /// were verified.
    function testAProofStartedWithTooLittleGasRunsOutIsRecordedAndUndoesNoEarlierProof() public {
        _buildFrom(
            abi.encodePacked(
                type(MineThatStartsAnItemWithTooLittleGas).creationCode,
                abi.encode(modulus, [SHORT_SQUARINGS, W, P, B, H, SHORT_ROUNDS, T0])
            )
        );
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 3, 0, address(0));
        vm.warp(PROOFS_OPEN);

        uint256[4] memory ranOut;
        // The sweep ends at the least amount of its steps with which the call, which also carries
        // the start of the epoch that is due here, still completes; given less it runs out of gas
        // and fails as a whole. Over the HyperEVM layer that is 150,000 on the local node. Over
        // the Elysium layer the block reference is read by a call to the stand-in at `0x64`,
        // which takes more gas than reading the block number, and the call given 150,000 fails,
        // so the sweep ends one step higher. Version 2 adds an authorization field to the
        // calldata even for gifts; remeasurement found that each sweep now needs one more
        // 7,000-gas step. This is the local ABI and stand-in cost, not a public-chain measurement.
        uint256 leastGas = PUBLIC_CHAIN == 998 ? 157_000 : 164_000;
        for (uint256 gasGiven = 1_200_000; gasGiven >= leastGas; gasGiven -= 7_000) {
            uint256 state = miningVm.snapshotState();
            (bool succeeded, MiningVm.Log[] memory debugLogs) = _callProveMany(proofs, gasGiven);
            require(succeeded, string.concat("the call does not fail at gas ", vectorsVm.toString(gasGiven)));
            // Assert the live state first. getRecordedLogs includes aborted child frames;
            // RawProofCallDebug preserves them independently of this state/debug classification.
            _assertUncollectedProofBatch(proofs);
            emit RawProofCallDebug(gasGiven, debugLogs);
            uint256 verified;
            uint256 outOfGas;
            for (uint256 i = 0; i < 3; i++) {
                Outcome memory outcome = _proofDebugOutcome(debugLogs, proofs[i], i, _verified(proofs[i].recipient));
                if (_isDone(outcome)) {
                    require(outOfGas == 0, "no proof is verified after one that ran out: too little is left");
                    require(_verified(proofs[i].recipient), "a proof reported as verified has its claim");
                    verified++;
                } else {
                    require(!_verified(proofs[i].recipient), "a skipped proof leaves no claim");
                    bytes4 reason = outcome.reason;
                    if (reason == bytes4(0) || reason == CoreMine.BuiltInOperationFailed.selector) outOfGas++;
                    else require(reason == CoreMine.ItemGasBelowMinimum.selector, "or was not started");
                }
            }
            require(mine.epoch(EPOCH).count == verified, "the count is the number verified");
            if (outOfGas != 0) ranOut[verified]++;
            miningVm.revertToState(state);
        }
        require(ranOut[2] != 0, "at some amount the first two were verified and the last ran out of gas");
        require(ranOut[1] != 0, "and at some amount one was verified and a later one ran out");
    }

    function _assertUncollectedProofBatch(CoreMine.Proof[] memory proofs) private view {
        require(mine.latestEpoch() == EPOCH + 1, "the batch's due advance remains started");
        require(mine.epoch(EPOCH + 1).start == PROOFS_OPEN, "the advance keeps its actual starting time");
        require(mine.epoch(EPOCH + 1).seed == bytes32(0), "the new epoch is not seeded in its starting block");
        require(mine.seededCount() == 2, "proof admission creates no seeded epoch");
        require(token.totalSupply() == 0 && token.minedTotal() == 0, "proof admission mints nothing");
        uint256 verified;
        for (uint256 i; i < proofs.length; ++i) {
            (CoreMine.ClaimState claimed, uint256 tip, address paidTo) = mine.claim(EPOCH, proofs[i].recipient);
            require(tip == 0 && paidTo == address(0), "no skipped-item tip or route survives");
            require(token.balanceOf(proofs[i].recipient) == 0, "no proof recipient is paid before collection");
            require(claimed == CoreMine.ClaimState.None || claimed == CoreMine.ClaimState.Verified,
                "a proof call never collects a claim");
            if (claimed == CoreMine.ClaimState.Verified) ++verified;
        }
        require(mine.epoch(EPOCH).count == verified, "live count equals live claims before debug decoding");
    }

    /// A call hands on at most 63 of every 64 units of the gas it has left. Over a chain layer
    /// whose least gas of an item is 5,000,000, a call that reaches its one item with about
    /// 5,055,000 has more than the least gas left above its reserve of 20,000, and could still
    /// hand on only about 4,975,000. The item is not started. A build that counted only the
    /// reserve would start it with less than the least gas and report it verified.
    function testAnItemIsNotStartedWhenTheLeastGasIsLeftButCouldNotBeHandedOn() public {
        _buildFrom(
            abi.encodePacked(
                type(MineWhoseItemsNeedFiveMillionGas).creationCode,
                abi.encode(modulus, [SHORT_SQUARINGS, W, P, B, H, SHORT_ROUNDS, T0])
            )
        );
        require(mine.itemReserveGas() == 20_000, "the reserve this test's amounts are worked from");
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        CoreMine.Proof[] memory proofs = _commitShort(short, 0, 1, 0, address(0));
        vm.warp(PROOFS_OPEN);
        mine.advance();

        // The transaction's own 21,000, its call data and the steps before the item take
        // between 25,000 and 45,000 of what is sent.
        uint256 state = miningVm.snapshotState();
        (bool succeeded, Outcome[] memory outcomes) = _proveMany(proofs, 5_090_000);
        require(succeeded, "the call succeeds");
        require(_isSkippedFor(outcomes[0], CoreMine.ItemGasBelowMinimum.selector), "the item is not started");
        miningVm.revertToState(state);

        (succeeded, outcomes) = _proveMany(proofs, 5_200_000);
        require(succeeded && _isDone(outcomes[0]), "with 5,000,000 to hand on, it is started and verified");
    }

    /// The reserve is kept for every item still to report, not once. A call at the largest
    /// number of items, one of which uses up all the gas it is given, the first and then the
    /// middle one: sent with more and more gas, from too little to report its items up to enough
    /// for all of them, the call fails only below some amount and never again above it. A build
    /// that kept one reserve for the whole call would succeed while no item can start, and fail
    /// once the hungry item starts and leaves too little to report those after it.
    function testACallAtTheLargestNumberOfItemsNeverFailsOnceItCanReportThemWhateverOneItemUses() public {
        (CoreMine.Proof[] memory proofs, TokenThatFailsForOneAddress standIn) = _threeClaimsAndAStandInToken();
        standIn.failFor(_payeeOf(0), true);
        uint256 limit = mine.maxItems();
        uint256[2] memory places = [uint256(0), limit / 2];

        for (uint256 p = 0; p < 2; p++) {
            CoreMine.Collection[] memory items = new CoreMine.Collection[](limit);
            for (uint256 i = 0; i < limit; i++) {
                items[i] = CoreMine.Collection(EPOCH, address(uint160(0x57A46E00 + i)));
            }
            items[places[p]] = CoreMine.Collection(EPOCH, proofs[0].recipient);
            require(_sweepUpward(items, places[p]) != 0, "the sweep reached amounts at which the hungry item ran out");
            require(_stateOfClaim(EPOCH, proofs[0].recipient) == CoreMine.ClaimState.Verified, "no mark is left");
        }
    }

    /// Send `items` with more and more gas. Returns at how many amounts the item at `hungry` ran
    /// out of gas.
    function _sweepUpward(CoreMine.Collection[] memory items, uint256 hungry) internal returns (uint256 ranOut) {
        (uint256 least, uint256 most) = mine.itemGas();
        uint256 highest = least + most + items.length * mine.itemReserveGas();
        bool reportsAll;
        for (uint256 gasGiven = 100_000; gasGiven <= highest; gasGiven += 31_000) {
            uint256 state = miningVm.snapshotState();
            (bool succeeded, Outcome[] memory outcomes) = _collectMany(items, gasGiven);
            require(succeeded || !reportsAll, "the call failed at an amount above one at which it succeeded");
            if (succeeded) {
                reportsAll = true;
                for (uint256 i = 0; i < items.length; i++) {
                    require(outcomes[i].skipped, "every item is reported as skipped");
                }
                if (outcomes[hungry].reason == bytes4(0)) ranOut++;
            }
            miningVm.revertToState(state);
        }
    }

    // ------------------------------------------------------------------ advance first

    /// Nothing has been sent to the mine and the earliest start time has come. A `collectMany`
    /// and a `proveMany` whose every item is refused each start the epoch that is due: the items
    /// are skipped and the start stands.
    function testACallWhoseEveryItemIsRefusedSentWhenAStartIsDueStillStartsTheEpoch() public {
        Short memory short = _readShortProofs();
        CoreMine.Collection[] memory items = new CoreMine.Collection[](2);
        items[0] = CoreMine.Collection(1, STRANGER);
        items[1] = CoreMine.Collection(2, STRANGER);
        require(mine.latestEpoch() == 0, "no epoch yet");
        (bool succeeded, Outcome[] memory outcomes) = _collectMany(items, 0);
        require(succeeded && outcomes[0].skipped && outcomes[1].skipped, "both items are skipped");
        require(mine.latestEpoch() == 1, "and the start the call carried stands");
        require(mine.stateOf(1) == CoreMine.State.SeedPending, "epoch 1 waits for its seed");

        // The seed that is waiting is fixed by a `proveMany` whose one proof is refused.
        miningVm.setBlockhash(miningVm.getBlockNumber(), HASH_ONE);
        vm.roll(miningVm.getBlockNumber() + 1);
        CoreMine.Proof[] memory proofs = new CoreMine.Proof[](1);
        proofs[0] = _submission(short.recipients[0], short.results[0], short.one, short.hints[0], 0, address(0));
        (succeeded, outcomes) = _proveMany(proofs, 0);
        require(succeeded && _isSkippedFor(outcomes[0], CoreMine.NotInProofWindow.selector), "the proof is skipped");
        require(mine.stateOf(1) == CoreMine.State.WorkWindow, "and the seed fix the call carried stands");

        // Epoch 1's commitment deadline passes; a `proveMany` of refused proofs starts epoch 2.
        vm.warp(T0 + W);
        (succeeded, outcomes) = _proveMany(proofs, 0);
        require(succeeded && outcomes[0].skipped && mine.latestEpoch() == 2, "refused, and epoch 2 started");
    }

    /// A call with no item is advance and nothing else.
    function testACallWithNoItemAdvancesAndDoesNothingElse() public {
        miningVm.recordLogs();
        mine.proveMany(new CoreMine.Proof[](0));
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        require(logs.length == 1 && logs[0].topics[0] == EPOCH_STARTED, "one event: the start of epoch 1");
        miningVm.setBlockhash(miningVm.getBlockNumber(), HASH_ONE);
        vm.roll(miningVm.getBlockNumber() + 1);
        mine.collectMany(new CoreMine.Collection[](0));
        require(mine.stateOf(1) == CoreMine.State.WorkWindow, "the second fixed the seed");
    }

    /// The chain layer's read of the starting block's hash fails while a seed is waiting.
    /// Advance fixes nothing and says so; neither entry point is failed by it, and each goes on
    /// to its items.
    function testNeitherEntryPointIsFailedByAnAdvanceThatCannotReadTheStartingBlocksHash() public {
        MineOnALayerTheTestSets layered =
            new MineOnALayerTheTestSets(modulus, [SHORT_SQUARINGS, W, P, B, H, SHORT_ROUNDS, T0]);
        mine = layered;
        layered.setLayerReference(9_000_000);
        layered.advance();
        layered.setLayerReference(9_000_001);
        layered.setLayerReply(MineOnALayerTheTestSets.Reply.Fails);

        CoreMine.Proof[] memory proofs = new CoreMine.Proof[](1);
        proofs[0] = _submission(STRANGER, new bytes(256), new bytes(256), 0, 0, address(0));
        proofs[0].number = 1;
        (bool succeeded, bytes4 advanceSkipped, bytes4 itemSkipped) =
            _sendAndReadTwoEvents(abi.encodeCall(CoreMine.proveMany, (proofs)), PROOF_SKIPPED);
        require(succeeded && advanceSkipped == bytes4(ADVANCE_SKIPPED), "advance was skipped and said so");
        require(itemSkipped == CoreMine.NotInProofWindow.selector, "and the proof was looked at and skipped");

        CoreMine.Collection[] memory items = new CoreMine.Collection[](1);
        items[0] = CoreMine.Collection(1, STRANGER);
        (succeeded, advanceSkipped, itemSkipped) =
            _sendAndReadTwoEvents(abi.encodeCall(CoreMine.collectMany, (items)), COLLECTION_SKIPPED);
        require(succeeded && advanceSkipped == bytes4(ADVANCE_SKIPPED), "the same for a collection");
        require(itemSkipped == CoreMine.EpochNotFinal.selector, "which was looked at and skipped");
        require(layered.stateOf(1) == CoreMine.State.SeedPending, "the seed still waits");
    }

    // ------------------------------------------------------------------ the limit on items

    /// The largest number of items is the chain layer's. A call with one more is refused as a
    /// whole, before advance, so it starts no epoch.
    function testACallWithMoreItemsThanTheLimitIsRefusedAsAWhole() public {
        uint256 limit = mine.maxItems();
        require(limit != 0, "the HyperEVM layer sets the limit");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.TooManyItems.selector, limit + 1, limit));
        mine.proveMany(new CoreMine.Proof[](limit + 1));
        vm.expectRevert(abi.encodeWithSelector(CoreMine.TooManyItems.selector, limit + 1, limit));
        mine.collectMany(new CoreMine.Collection[](limit + 1));
        require(mine.latestEpoch() == 0, "a refused call leaves no start behind");

        CoreMine.Collection[] memory items = new CoreMine.Collection[](limit);
        for (uint256 i = 0; i < limit; i++) {
            items[i] = CoreMine.Collection(1, address(uint160(1000 + i)));
        }
        (bool succeeded, Outcome[] memory outcomes) = _collectMany(items, 0);
        require(succeeded && outcomes[limit - 1].skipped, "a call at the limit is taken, to its last item");
        require(mine.latestEpoch() == 1, "and its advance stands");
    }

    // ------------------------------------------------------------------ helpers

    /// Epoch 2 final with three verified claims, each with a tip of 20 PRRP for a payee of its
    /// own, and the stand-in token's code at the token's address.
    function _threeClaimsAndAStandInToken()
        internal
        returns (CoreMine.Proof[] memory proofs, TokenThatFailsForOneAddress standIn)
    {
        Short memory short = _readShortProofs();
        _openTheWorkWindowOfEpochTwo();
        proofs = _commitShortWithPayees(short, 3, 20 ether);
        vm.warp(PROOFS_OPEN);
        mine.proveMany(proofs);
        require(mine.epoch(EPOCH).count == 3, "three verified claims");
        vm.warp(PROOFS_CLOSED);
        // Epoch 3 is started here, so that every measured call has the same advance: none.
        mine.advance();
        vm.etch(address(token), address(new TokenThatFailsForOneAddress()).code);
        standIn = TokenThatFailsForOneAddress(address(token));
    }

    /// Send a call that must emit exactly two events, `AdvanceSkipped` and then the event of one
    /// skipped item, and return the first's topic and the item's reason.
    function _sendAndReadTwoEvents(bytes memory call_, bytes32 skippedEvent)
        internal
        returns (bool succeeded, bytes4 firstTopic, bytes4 reason)
    {
        miningVm.recordLogs();
        (succeeded,) = address(mine).call(call_);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        require(logs.length == 2 && logs[1].topics[0] == skippedEvent, "advance's event, then the item's");
        firstTopic = bytes4(logs[0].topics[0]);
        (, reason) = abi.decode(logs[1].data, (uint256, bytes4));
    }
}
