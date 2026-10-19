// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {TokenThatFailsForOneAddress} from "./ManyItems.sol";
import {MineEntry} from "./MineEntry.sol";

/// @notice Test only: the mine over a chain layer whose least gas of an item is 100,000 and
/// whose reserve for each item still to report is 7,000 gas: enough to report one item and too
/// little to report three. On HyperEVM's own layer the reserve is about three times what
/// reporting an item takes, and one sixty-fourth of the least gas of an item is itself several
/// thousand gas, so a call that kept back too few reserves would not show there. Nothing of the
/// mine is changed; only those two answers of the layer are replaced.
contract MineWithASmallReserve is PrrpMine {
    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function _miningItemMinGas() internal pure override returns (uint256) {
        return 100_000;
    }

    function _miningBatchReserveGas() internal pure override returns (uint256) {
        return 7_000;
    }
}

/// @notice A collection of `mine` that uses up all the gas it is given, with a proof and a
/// commitment after it (specification annex `token-and-mining.md`, section 3.8: an item's
/// failure, running out of gas included, cannot undo another item, and the entry point keeps
/// back enough gas to record a failed item). While the collections run, `mine` keeps a reserve
/// for the proof and for the commitment as well, since both are still to report.
///
/// The token is replaced by a stand-in that uses all the gas of one creation; the proof is one
/// under a root at the end of the longest path, which is the dearest to read and report.
contract PrrpMineEntryReserveTest is MineEntry {
    Short short;
    Later later;

    function setUp() public {
        _readVectors();
        _buildFrom(
            abi.encodePacked(
                type(MineWithASmallReserve).creationCode,
                abi.encode(modulus, [SHORT_SQUARINGS, W, P, B, H, SHORT_ROUNDS, T0])
            )
        );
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

    function testACollectionThatUsesAllItsGasLeavesEnoughToReportTheProofAndTheCommitmentAtAnyGas() public {
        require(mine.itemReserveGas() == 7_000, "the small reserve of this test's layer");
        (CoreMine.Proof memory proof,) = _later(later, 0, 0, address(0));
        proof.underRoot = true;
        proof.position = (1 << 24) - 1;
        proof.path = new bytes32[](24);
        vm.warp(THREE_PROOFS_OPEN);
        _startAndFixSeed(HASH_FOUR);
        CoreMine.Commitment memory commitment = CoreMine.Commitment(LATEST, keccak256("a commitment for epoch 4"));

        vm.etch(address(token), address(new TokenThatFailsForOneAddress()).code);
        TokenThatFailsForOneAddress standIn = TokenThatFailsForOneAddress(address(token));
        address burns = later.earlier[1].recipient;
        standIn.failFor(burns, true);
        CoreMine.Collection[] memory items = new CoreMine.Collection[](2);
        items[0] = CoreMine.Collection(EPOCH, later.earlier[0].recipient);
        items[1] = CoreMine.Collection(EPOCH, burns);

        uint256 ranOut;
        for (uint256 gasGiven = 900_000; gasGiven >= 60_000; gasGiven -= 1_000) {
            uint256 state = miningVm.snapshotState();
            Parts memory parts = _mine(commitment, proof, items, gasGiven);
            require(parts.succeeded, "the call does not fail, whatever the collection used");
            require(parts.collections[1].skipped, "the collection that cannot be paid is reported as skipped");
            require(standIn.created(burns) == 0, "and nothing is created for it");
            require(
                _stateOfClaim(EPOCH, burns) == CoreMine.ClaimState.Verified, "and its claim is not marked collected"
            );
            require(parts.proof.skipped, "the proof, which is under no recorded root, is reported as skipped");
            require(parts.commitment.done != parts.commitment.skipped, "the commitment is reported");
            if (parts.collections[0].done) {
                require(
                    standIn.created(later.earlier[0].recipient) == 10_396_666666666666666666,
                    "the collection before it stands"
                );
            }
            if (parts.collections[1].reason == bytes4(0) && parts.collections[0].done) ranOut++;
            miningVm.revertToState(state);
        }
        require(ranOut > 100, "over a wide range of gas the second collection was started and ran out");
    }
}
