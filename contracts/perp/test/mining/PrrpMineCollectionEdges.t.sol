// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {MineOnALayerTheTestSets} from "./AdvanceMine.sol";
import {CollectionMine} from "./CollectionMine.sol";

/// @notice Collection in an epoch of the seventy-sixth era, whose stored budget is one base unit
/// (specification annex `token-and-mining.md`, sections 3.3 and 3.7). The mine has an era of one
/// seeded epoch and is put at 75 seeded epochs before epoch 2 starts, so that epoch 2 is the
/// one epoch of era 76. The proofs are the published ones; the modulus is the test modulus.
contract PrrpMineCollectionLastEraTest is CollectionMine {
    // tip-vectors.json, proofs[1].payee.
    address constant PAYEE = 0xd9aa8583b87c306bC42fF40eECDd8a3D85dd47f6;
    address constant COLLECTOR = address(0xC0113C7);

    function setUp() public {
        _readVectors();
        _build(T, R, B, 1);
        _openTheWorkWindowOfEpochTwoAfter(75);
        require(mine.epoch(EPOCH).budget == 1, "epoch 2 is of era 76: one base unit");
    }

    /// tip-vectors.json, rewards `reward-of-zero`: a budget of one base unit and three claims.
    /// The token's code is replaced by a single invalid instruction, so that any call to it
    /// would fail the collection.
    function testABudgetSmallerThanTheCountMarksEachClaimCollectedAndDoesNotCallTheToken() public {
        CoreMine.Proof memory open = _commit(UNDER_LEAVES_OF_3);
        CoreMine.Proof memory none = _commit(UNDER_LEAVES_OF_5);
        CoreMine.Proof memory whole = _commit(UNDER_LEAVES_OF_8);
        vm.warp(PROOFS_OPEN);
        vm.startPrank(RELAYER);
        mine.prove(open);
        mine.prove(none);
        mine.prove(whole);
        vm.stopPrank();
        (uint256 reward, uint256 toRecipient, uint256 toPayee) = _row(11, "reward-of-zero", 1, 3, 20 ether);
        require(reward == 0 && toRecipient == 0 && toPayee == 0, "the row: nothing for anyone");

        vm.warp(PROOFS_CLOSED);
        (bool isFinal, uint256 read) = mine.rewardOf(EPOCH);
        require(isFinal && read == 0 && mine.epoch(EPOCH).count == 3, "final, three claims, a reward of zero");
        bytes memory tokenCode = address(token).code;
        vm.etch(address(token), hex"fe");
        (bool answered,) = address(token).call{gas: 100_000}(abi.encodeWithSignature("mint(address,uint256)", STRANGER, 0));
        require(!answered, "any call to the token now fails");

        address[3] memory recipients = [open.recipient, none.recipient, whole.recipient];
        address[3] memory paidTo = [RELAYER, address(0), PAYEE];
        for (uint256 i = 0; i < 3; i++) {
            miningVm.recordLogs();
            vm.prank(COLLECTOR);
            mine.collect(EPOCH, recipients[i]);
            _collectedWas(EPOCH, recipients[i], 0, 0, paidTo[i], COLLECTOR);
            require(_stateOfClaim(EPOCH, recipients[i]) == CoreMine.ClaimState.Collected, "marked collected");
            vm.expectRevert(abi.encodeWithSelector(CoreMine.AlreadyCollected.selector, EPOCH, recipients[i]));
            mine.collect(EPOCH, recipients[i]);
        }

        vm.etch(address(token), tokenCode);
        require(token.totalSupply() == 0 && token.minedTotal() == 0, "nothing was created");
    }

    /// One claim, with the published tip of 20 PRRP to a named payee, far above the reward of
    /// one base unit: the payee receives the base unit and the recipient nothing. The era has
    /// ended by then, and the reward is still paid from the epoch's stored budget.
    function testTheOneBaseUnitOfTheLastEraGoesToThePayeeAfterEmissionHasEnded() public {
        CoreMine.Proof memory proof = _commit(TIP_WITH_PAYEE);
        vm.warp(PROOFS_OPEN);
        vm.prank(RELAYER);
        mine.prove(proof);
        vm.warp(PROOFS_CLOSED + 10 * W);
        require(mine.emissionEnded() && mine.currentEra() == 76, "the seventy-sixth era is complete");
        vm.roll(miningVm.getBlockNumber() + 1);

        miningVm.recordLogs();
        vm.prank(COLLECTOR);
        mine.collect(EPOCH, proof.recipient);

        _collectedWas(EPOCH, proof.recipient, 0, 1, PAYEE, COLLECTOR);
        require(token.balanceOf(PAYEE) == 1 && token.balanceOf(proof.recipient) == 0, "one base unit, to the payee");
        require(token.minedTotal() == 1 && token.totalSupply() == 1, "and nothing else");
        require(mine.epoch(mine.latestEpoch()).budget == 0, "the epoch the collection started has no budget");
    }
}

/// @notice Collection when the chain gives no usable hash for the starting block of the epoch
/// whose seed is waiting: advance fixes nothing, says so, and the reward of the older epoch is
/// paid all the same. The mine is the one over a chain layer the test sets, built at the
/// vectors' address with its token.
contract PrrpMineCollectionOnASilentLayerTest is CollectionMine {
    bytes32 constant ADVANCE_SKIPPED = keccak256("AdvanceSkipped(uint8)");
    address constant COLLECTOR = address(0xC0113C7);

    MineOnALayerTheTestSets layered;

    function setUp() public {
        _readVectors();
        _buildFrom(
            abi.encodePacked(type(MineOnALayerTheTestSets).creationCode, abi.encode(modulus, [T, W, P, B, H, R, T0]))
        );
        layered = MineOnALayerTheTestSets(VECTOR_MINE);
        require(token.creator() == VECTOR_MINE, "the token names this mine");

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

    function testWithTheBlockHashUnreadableARewardOfAnOlderEpochIsStillCollected() public {
        // Four verified claims, each with a tip of zero or with its tip to the relayer or the payee.
        uint256[4] memory indexes = [NO_TIP, UNDER_LEAVES_OF_3, UNDER_LEAVES_OF_5, UNDER_LEAVES_OF_8];
        address[4] memory recipients;
        for (uint256 i = 0; i < 4; i++) {
            mine.recordCommitment(EPOCH, _commitment(indexes[i]));
        }
        vm.warp(PROOFS_OPEN);
        layered.setLayerReference(503);
        for (uint256 i = 0; i < 4; i++) {
            CoreMine.Proof memory proof = _published(indexes[i]);
            proof.underRoot = false;
            recipients[i] = proof.recipient;
            vm.prank(RELAYER);
            mine.prove(proof);
        }
        // The first proof started epoch 3, which is void by the proof deadline of epoch 2. Epoch
        // 4 starts there, and in the next block its seed is waiting.
        vm.warp(PROOFS_CLOSED);
        layered.setLayerReference(504);
        require(mine.advance() == CoreMine.Step.StartEpoch && mine.latestEpoch() == 4, "epoch 4 starts");
        layered.setLayerReference(505);
        (,,,,, CoreMine.State state,) = mine.latest();
        require(state == CoreMine.State.SeedPending, "its seed is waiting");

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

            miningVm.recordLogs();
            vm.prank(COLLECTOR);
            mine.collect(EPOCH, recipients[i]);

            MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
            require(logs.length >= 2, "advance says it fixed nothing, and the reward is collected");
            require(logs[0].emitter == address(mine) && logs[0].topics[0] == ADVANCE_SKIPPED, "first the skip");
            require(abi.decode(logs[0].data, (uint8)) == uint8(reasons[i]), "with its reason");
            require(logs[logs.length - 1].topics[0] == COLLECTED, "then, after the token's own events, the collection");
            require(_stateOfClaim(EPOCH, recipients[i]) == CoreMine.ClaimState.Collected, "the claim is collected");
            // The budget over four claims: 41,666.666666666666666666 / 4, the remainder dropped.
            require(token.minedTotal() == 10_416_666666666666666666 * (i + 1), "the reward was created");
            require(mine.epoch(4).seed == bytes32(0) && mine.seededCount() == 2, "and epoch 4 still has no seed");
        }
        require(token.balanceOf(COLLECTOR) == 0, "the sender of the collections received nothing");
    }
}
