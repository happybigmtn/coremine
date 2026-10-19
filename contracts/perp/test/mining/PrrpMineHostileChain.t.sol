// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {HostileChain} from "./HostileChain.sol";

/// @notice Hostile-chain cases that need nothing of one chain layer: a clock that jumps 3,600
/// seconds, every competing proof kept out for a whole proof window, a zero hash for the block
/// whose hash a seed waits for, and a block reference above 2^32. They run under every build
/// profile, so over HyperEVM's layer and over Elysium's with its stand-in passing on the local
/// chain's number and hashes. See `HostileChain.sol` for what they do not show.
contract PrrpMineHostileChainTest is HostileChain {
    function setUp() public {
        _readVectors();
        _buildWithWindowsOfAnHour();
    }

    // ------------------------------------------------------------------ a clock that jumps

    /// One second of the work window passes, then the chain's clock jumps 3,600 seconds. The
    /// work window ends by the chain's clock, 3,599 seconds of it never having happened for a
    /// miner; the proof window opens there, and a second jump ends it.
    function testAfterAClockJumpOf3600SecondsTheWindowsEndByTheChainsClockAndNoProofIsAcceptedOutsideItsWindow()
        public
    {
        _openEpochTwo();
        CoreMine.Epoch memory second = mine.epoch(EPOCH);
        require(second.start == 1_003_600, "epoch 2 starts at the chain's time");
        require(second.commitDeadline == 1_007_200 && second.proofDeadline == 1_010_800, "an hour and an hour");

        // The one second a miner has. Two miners that already hold a result commit in it.
        _nextBlock(1_003_601);
        CoreMine.Proof memory inTime = _commit(NO_TIP);
        CoreMine.Proof memory tooLate = _commit(UNDER_LEAVES_OF_5);
        require(_refusal(inTime) == CoreMine.NotInProofWindow.selector, "a proof before its window is refused");
        require(!_verified(inTime.recipient), "and no claim is recorded");
        require(miningVm.getBlockTimestamp() == 1_003_601, "the last block dated inside the work window");

        // The jump: the chain's next block is dated 3,600 seconds later.
        _nextBlock(1_007_201);
        require(mine.stateOf(EPOCH) == CoreMine.State.ProofWindow, "the work window ended by the chain's clock");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.WorkWindowClosed.selector, EPOCH, 1_007_200));
        mine.recordCommitment(EPOCH, _commitment(UNDER_LEAVES_OF_3));

        // The proof window opened by the same clock: the proof is accepted now, and the call
        // that carries it starts epoch 3 at the chain's time.
        mine.prove(inTime);
        require(_verified(inTime.recipient), "a proof inside its window is accepted");
        require(mine.latestEpoch() == 3 && mine.epoch(3).start == 1_007_201, "epoch 3 starts at the chain's time");

        // A second jump of 3,600 seconds: the proof window is over.
        _nextBlock(1_010_801);
        require(mine.stateOf(EPOCH) == CoreMine.State.Final, "the proof window ended by the chain's clock");
        require(_refusal(tooLate) == CoreMine.NotInProofWindow.selector, "a proof after its window is refused");
        require(!_verified(tooLate.recipient) && mine.epoch(EPOCH).count == 1, "and no claim is recorded");
    }

    // ------------------------------------------------------------------ proofs kept out

    /// Three miners commit. With every proof admitted each is paid a third of the budget; with
    /// two of the three proofs kept out of every block of the proof window, the one admitted
    /// claim is paid the whole budget. Rewards: tip-vectors.json, `three-claims` and `one-claim`.
    function testWithEveryProofButOneKeptOutForAProofWindowTheOneAdmittedClaimIsPaidTheWholeEpochBudget() public {
        _openEpochTwo();
        CoreMine.Proof memory keptOut = _commit(UNDER_LEAVES_OF_3);
        CoreMine.Proof memory admitted = _commit(UNDER_LEAVES_OF_5);
        CoreMine.Proof memory alsoKeptOut = _commit(UNDER_LEAVES_OF_8);
        require(admitted.tip == 0, "the admitted claim names no tip, so its reward is all its recipient's");
        (uint256 ofThree,,) = _row(6, "three-claims", B, 3, 20 ether);
        (uint256 ofOne,,) = _row(5, "one-claim", B, 1, 20 ether);
        uint256 state = miningVm.snapshotState();

        // The control: every proof is included in the first block of the proof window.
        _nextBlock(START_TWO + HOUR);
        mine.prove(keptOut);
        mine.prove(admitted);
        mine.prove(alsoKeptOut);
        _nextBlock(START_TWO + 2 * HOUR);
        mine.collect(EPOCH, admitted.recipient);
        require(ofThree == 13_888_888888888888888888, "the published reward of one claim among three");
        require(token.balanceOf(admitted.recipient) == ofThree, "with every proof admitted: a third of the budget");

        // The hostile chain: one proof is included, and the two others in no block of the proof
        // window. Their senders are first included in the block after it.
        miningVm.revertToState(state);
        _nextBlock(START_TWO + HOUR);
        mine.prove(admitted);
        _nextBlock(START_TWO + 2 * HOUR);
        require(_refusal(keptOut) == CoreMine.NotInProofWindow.selector, "a proof kept out for the window is refused");
        require(_refusal(alsoKeptOut) == CoreMine.NotInProofWindow.selector, "and so is the other");
        require(mine.epoch(EPOCH).count == 1, "one verified claim");

        mine.collect(EPOCH, admitted.recipient);
        require(ofOne == 41_666_666666666666666666 && ofOne == B, "the published reward of one claim: the budget");
        require(token.balanceOf(admitted.recipient) == ofOne, "the one admitted claim is paid the whole epoch budget");
        require(token.minedTotal() == ofOne, "and nothing else is created for the epoch");
        require(
            _collectionRefusal(EPOCH, keptOut.recipient) == CoreMine.NoVerifiedClaim.selector,
            "nothing to collect for a miner kept out"
        );
        require(token.balanceOf(keptOut.recipient) == 0 && token.balanceOf(alsoKeptOut.recipient) == 0, "nothing");
    }

    // ------------------------------------------------------------------ a hash that cannot be read

    /// Epoch 2 is final with one verified claim and epoch 3 waits for its seed. The chain gives a
    /// zero hash for epoch 3's starting block: the collection for epoch 2 in the same call pays,
    /// advance reports that it fixed nothing, and epoch 3 becomes void.
    function testWithAZeroHashACollectionForAnOlderEpochInTheSameCallStillPaysAndTheLatestEpochBecomesVoid() public {
        (address recipient, uint256 startBlock) = _epochTwoFinalWithOneClaimWhileEpochThreeWaitsForItsSeed();
        miningVm.setBlockhash(startBlock, bytes32(0));
        _theCollectionForEpochTwoPaysThoughNoSeedIsFixed(recipient, "a zero hash: the call completes");
        _epochThreeIsVoidAt257Blocks(startBlock);
    }

    // ------------------------------------------------------------------ a large block reference

    /// 2^32 + 7 = 4,294,967,303: a starting block that does not fit 32 bits is stored whole, and
    /// its hash is the one the seed is made from.
    function testABlockReferenceAbove2To32IsStoredWholeAndItsHashGivesTheSeed() public {
        vm.roll(4_294_967_303);
        _openEpochTwo();
        require(mine.epoch(1).startBlock == 4_294_967_303, "epoch 1 starts at block 2^32 + 7");
        require(mine.epoch(EPOCH).startBlock == 4_294_967_304, "and epoch 2 in the next block");
        require(mine.epoch(EPOCH).seed == SEED_TWO, "the published seed, from that block's hash");
    }
}
