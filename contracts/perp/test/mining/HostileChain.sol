// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {CollectionMine} from "./CollectionMine.sol";

/// @notice Test only. What the hostile-chain cases share (ticket 197; specification annex
/// `decentralized-operation.md`, section 10.4, step 5; annex `testing.md`, section 1): the mine at
/// the vectors' address with a work window and a proof window of 3,600 seconds each, the values
/// of a deployment and not the 1,000 seconds of the other tests, and a local chain whose next
/// block the test dates.
///
/// THESE CASES SHOW WHAT THE PRRP CONTRACTS DO ON A CHAIN THAT BEHAVES AS THE TEST MAKES IT
/// BEHAVE. They show nothing about Elysium or about HyperEVM: the clock, the inclusion of a
/// transaction and the hash of a block are whatever the test sets on forge's local chain.
///
/// The proofs are the published ones for epoch 2 (`docs/specs/perp-mining-vectors/`). A seed
/// depends on no window and on no time, so epoch 2 of this mine has the published seed. The
/// modulus is the test modulus, whose factors are published.
abstract contract HostileChain is CollectionMine {
    uint256 constant HOUR = 3600;
    /// Epoch 2 starts when the work window of epoch 1 ends.
    uint256 constant START_TWO = T0 + HOUR;

    bytes32 constant ADVANCE_SKIPPED = keccak256("AdvanceSkipped(uint8)");

    function _buildWithWindowsOfAnHour() internal {
        _buildFrom(
            abi.encodePacked(type(PrrpMine).creationCode, abi.encode(modulus, T, HOUR, HOUR, B, H, R, T0, NO_AIRDROP))
        );
    }

    /// Epoch 1 as the vectors record it, then epoch 2 started at `START_TWO` and seeded in the
    /// next block, at the same second: its work window is open and its seed is the published one.
    function _openEpochTwo() internal {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordRoot(1, VALUE_A);
        vm.warp(START_TWO);
        _startAndFixSeed(HASH_TWO);
        require(mine.epoch(EPOCH).seed == SEED_TWO, "epoch 2 has the published seed");
    }

    /// The chain's next block, dated `time` by the chain.
    function _nextBlock(uint256 time) internal {
        vm.roll(miningVm.getBlockNumber() + 1);
        vm.warp(time);
    }

    /// Epoch 2 with one verified claim, whose proof arrived 3,000 seconds into the proof window
    /// in a call that started epoch 3. Then the chain's next block, at the second epoch 2 becomes
    /// final: epoch 3 is one block old and waits for its seed. Returns the claim's recipient,
    /// who named no tip, and epoch 3's starting block.
    function _epochTwoFinalWithOneClaimWhileEpochThreeWaitsForItsSeed()
        internal
        returns (address recipient, uint256 startBlock)
    {
        _openEpochTwo();
        CoreMine.Proof memory proof = _commit(UNDER_LEAVES_OF_5);
        require(proof.tip == 0, "the claim names no tip");
        _nextBlock(START_TWO + HOUR + 3000);
        mine.prove(proof);
        startBlock = miningVm.getBlockNumber();
        require(mine.latestEpoch() == 3 && mine.epoch(3).startBlock == startBlock, "epoch 3 started in this block");
        _nextBlock(START_TWO + 2 * HOUR);
        require(mine.stateOf(EPOCH) == CoreMine.State.Final, "epoch 2 is final");
        require(mine.stateOf(3) == CoreMine.State.SeedPending, "epoch 3 waits for its seed");
        return (proof.recipient, startBlock);
    }

    /// A collection for epoch 2 sent while the hash of epoch 3's starting block cannot be read:
    /// the call completes, advance reports that it fixed nothing because the hash was zero, and
    /// the recipient is paid the whole budget of epoch 2, 41,666.666666666666666666 PRRP, the
    /// reward of a single claim (tip-vectors.json, rewards `one-claim`).
    function _theCollectionForEpochTwoPaysThoughNoSeedIsFixed(address recipient, string memory what) internal {
        uint256 before = token.balanceOf(recipient);
        miningVm.recordLogs();
        (bool completed,) = address(mine).call(abi.encodeCall(CoreMine.collect, (EPOCH, recipient)));
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        require(completed, what);
        require(logs[0].emitter == address(mine) && logs[0].topics[0] == ADVANCE_SKIPPED, "advance reports the skip");
        require(keccak256(logs[0].data) == keccak256(abi.encode(CoreMine.SkipReason.ZeroHash)), "a zero hash");
        require(token.balanceOf(recipient) - before == 41_666_666666666666666666, "the collection pays the budget");
        require(mine.epoch(3).seed == bytes32(0) && mine.seededCount() == 2, "and no seed was fixed");
    }

    /// 257 blocks after epoch 3's starting block its hash will never be read: the epoch is void,
    /// has no seed and does not count, and advance starts epoch 4.
    function _epochThreeIsVoidAt257Blocks(uint256 startBlock) internal {
        vm.roll(startBlock + 256);
        require(mine.stateOf(3) == CoreMine.State.SeedPending, "256 blocks after its start the epoch still waits");
        vm.roll(startBlock + 257);
        require(mine.stateOf(3) == CoreMine.State.Void, "257 blocks after its start the latest epoch is void");
        require(mine.advance() == CoreMine.Step.StartEpoch && mine.latestEpoch() == 4, "and the next epoch starts");
        require(mine.epoch(3).seed == bytes32(0) && mine.seededCount() == 2, "the void epoch never has a seed");
    }
}
