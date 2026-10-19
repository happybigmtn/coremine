// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {vectorsVm} from "./PrrpMineCommitments.t.sol";
import {shortProofsVm} from "./PrrpMineCollectionCounts.t.sol";
import {ManyItems} from "./ManyItems.sol";

/// @notice Test only. What the tests of `mine` share: three epochs side by side, so that one
/// call can carry a collection for an epoch that is final, a proof for the epoch after it and a
/// commitment for the epoch after that; and the reading of what each part of a call left in the
/// events.
///
/// The claims of epoch 2 and the proofs for epoch 3 come from
/// `test/fixtures/prrp_mine_entry_test_proofs_consent_v2.json`, written by the reference model
/// (`scripts/perp_consent_test_proofs.py`). The seed of epoch 3 depends on everything recorded
/// in epoch 2, so the file fixes that history and `_reachEpochThree` replays it: epoch 1 as the
/// published vectors record it, the file's commitments recorded directly in epoch 2, in order,
/// and nothing else, and epoch 3 started in a block with the file's hash. The mine is held to
/// the file's seed before any proof is sent.
abstract contract MineEntry is ManyItems {
    bytes32 constant COMMITMENT_RECORDED = keccak256("CommitmentRecorded(uint256,bytes32,bytes32)");
    bytes32 constant COMMITMENT_SKIPPED = keccak256("CommitmentSkipped(uint256,bytes32,bytes4)");
    bytes32 constant EPOCH_STARTED = keccak256("EpochStarted(uint256,uint256,uint256,uint256,uint256)");
    bytes32 constant SEED_FIXED = keccak256("SeedFixed(uint256,bytes32)");
    bytes32 constant ADVANCE_SKIPPED = keccak256("AdvanceSkipped(uint8)");

    string constant ENTRY_PROOFS = "test/fixtures/prrp_mine_entry_test_proofs_consent_v2.json";
    /// The epoch whose rewards are collected is `EPOCH`, epoch 2. The epoch the file's proofs
    /// are for, and the epoch after it, for which a commitment is sent.
    uint256 constant PROVEN = 3;
    uint256 constant LATEST = 4;
    /// The first second of the proof window of epoch 3, from which epoch 2 is final and epoch 4
    /// may start; and the first second after that window, from which epoch 5 may start.
    uint256 constant THREE_PROOFS_OPEN = T0 + 3 * W;
    uint256 constant THREE_PROOFS_CLOSED = T0 + 3 * W + P;
    /// The tip every claim of epoch 2 was committed with, each for a payee of its own.
    uint256 constant EARLIER_TIP = 20 ether;
    /// A hash for the starting block of epoch 4. Nothing is proven in epoch 4.
    bytes32 constant HASH_FOUR = keccak256("the starting block of epoch 4");

    /// The proofs the file holds for epoch 3, and the claims of epoch 2 as submissions.
    struct Later {
        address[] recipients;
        bytes[] results;
        bytes[] proofValues;
        uint256[] hints;
        bytes32[] fingerprints;
        CoreMine.Proof[] earlier;
    }

    /// Epoch 2 with the history the file fixes and every one of its claims verified, and epoch
    /// 3 in its work window with the file's seed. `section` is `short` or `full`; `earlier` are
    /// the proofs of the fixture the section names, as many as the section has commitments,
    /// each already made out with `EARLIER_TIP` and the payee `_payeeOf(i)`.
    function _reachEpochThree(string memory section, uint256 squarings, uint256 rounds, CoreMine.Proof[] memory earlier)
        internal
        returns (Later memory later)
    {
        string memory file = vm.readFile(ENTRY_PROOFS);
        _loadTestKeys(file);
        string memory at = string.concat(".", section);
        require(vm.parseJsonUint(file, ".chain_id") == 31337, "the fixture's chain");
        require(vm.parseJsonUint(file, ".epoch") == PROVEN, "the fixture's epoch");
        require(vectorsVm.parseJsonBytes32(file, ".previous_seed") == SEED_TWO, "after the published seed");
        require(vm.parseJsonUint(file, ".epoch_two_tip") == EARLIER_TIP, "the tip of every claim of epoch 2");
        require(vm.parseJsonUint(file, string.concat(at, ".T")) == squarings, "the fixture's T");
        require(vm.parseJsonUint(file, string.concat(at, ".R")) == rounds, "the fixture's R");
        bytes32[] memory commitments = vectorsVm.parseJsonBytes32Array(file, string.concat(at, ".epoch_two_commitments"));
        require(commitments.length == earlier.length, "a proof for every commitment of epoch 2");
        later.recipients = shortProofsVm.parseJsonAddressArray(file, string.concat(at, ".recipients"));
        later.results = shortProofsVm.parseJsonBytesArray(file, string.concat(at, ".y"));
        later.proofValues = shortProofsVm.parseJsonBytesArray(file, string.concat(at, ".pi"));
        later.hints = shortProofsVm.parseJsonUintArray(file, string.concat(at, ".hints"));
        later.fingerprints = vectorsVm.parseJsonBytes32Array(file, string.concat(at, ".fingerprints"));
        later.earlier = earlier;

        _openTheWorkWindowOfEpochTwo();
        for (uint256 i = 0; i < commitments.length; i++) {
            mine.recordCommitment(EPOCH, commitments[i]);
        }
        vm.warp(PROOFS_OPEN);
        _startAndFixSeed(vectorsVm.parseJsonBytes32(file, ".starting_block_hash"));
        require(
            mine.epoch(PROVEN).seed == vectorsVm.parseJsonBytes32(file, string.concat(at, ".seed")),
            "epoch 3 has the fixture's seed"
        );
        vm.startPrank(RELAYER);
        for (uint256 i = 0; i < earlier.length; i++) {
            mine.prove(earlier[i]);
        }
        vm.stopPrank();
        require(mine.epoch(EPOCH).count == earlier.length, "every claim of epoch 2 is verified");
    }

    /// The file's proof `index` for epoch 3, made out with a tip and a payee, and its
    /// commitment, which is not yet recorded.
    function _later(Later memory later, uint256 index, uint256 tip, address payee)
        internal
        view
        returns (CoreMine.Proof memory proof, bytes32 commitment)
    {
        proof = _submission(
            later.recipients[index], later.results[index], later.proofValues[index], later.hints[index], tip, payee
        );
        proof.number = PROVEN;
        _authorize(proof);
        commitment = _commitmentWith(later.fingerprints[index], tip, payee);
    }

    /// The proof part of a call that carries no proof, and the commitment part of one that
    /// carries no commitment: epoch zero.
    function _noProof() internal pure returns (CoreMine.Proof memory proof) {}

    function _noCommitment() internal pure returns (CoreMine.Commitment memory commitment) {}

    function _noCollections() internal pure returns (CoreMine.Collection[] memory) {
        return new CoreMine.Collection[](0);
    }

    function _oneCollection(uint256 number, address recipient)
        internal
        pure
        returns (CoreMine.Collection[] memory items)
    {
        items = new CoreMine.Collection[](1);
        items[0] = CoreMine.Collection(number, recipient);
    }

    /// What one `mine` call left in the events: for each collection, for the proof and for the
    /// commitment. A part the call did not carry is neither done nor skipped. And what its
    /// advance did: started an epoch, fixed a seed, or said that it could read no hash.
    struct Parts {
        bool succeeded;
        bool epochStarted;
        bool seedFixed;
        bool advanceSkipped;
        Outcome[] collections;
        Outcome proof;
        Outcome commitment;
    }

    /// Send `mine` from `SENDER` with `gasGiven` (all of it when zero).
    function _mine(
        CoreMine.Commitment memory commitment,
        CoreMine.Proof memory proof,
        CoreMine.Collection[] memory items,
        uint256 gasGiven
    ) internal returns (Parts memory parts) {
        bytes memory call_ = abi.encodeCall(CoreMine.mine, (commitment, proof, items));
        miningVm.recordLogs();
        vm.prank(SENDER);
        if (gasGiven == 0) (parts.succeeded,) = address(mine).call(call_);
        else (parts.succeeded,) = address(mine).call{gas: gasGiven}(call_);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        parts.collections = new Outcome[](items.length);
        if (!parts.succeeded) return parts;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].emitter != address(mine)) continue;
            if (logs[i].topics[0] == EPOCH_STARTED) parts.epochStarted = true;
            if (logs[i].topics[0] == SEED_FIXED) parts.seedFixed = true;
            if (logs[i].topics[0] == ADVANCE_SKIPPED) parts.advanceSkipped = true;
        }
        for (uint256 i = 0; i < items.length; i++) {
            parts.collections[i] = _partOutcome(
                logs, COLLECTED, COLLECTION_SKIPPED, items[i].number, bytes32(uint256(uint160(items[i].recipient))), i
            );
            require(parts.collections[i].done != parts.collections[i].skipped, "each collection is reported once");
        }
        parts.proof = _partOutcome(
            logs, CLAIM_VERIFIED, PROOF_SKIPPED, proof.number, bytes32(uint256(uint160(proof.recipient))), 0
        );
        parts.commitment = _partOutcome(
            logs, COMMITMENT_RECORDED, COMMITMENT_SKIPPED, commitment.number, commitment.commitment, type(uint256).max
        );
    }

    /// What the mine's events say of one part: the event of a part done, or the event of a part
    /// skipped, for that epoch and that second topic. A skipped collection or proof names its
    /// place in the call, which must be `index`; a skipped commitment names none.
    function _partOutcome(
        MiningVm.Log[] memory logs,
        bytes32 doneEvent,
        bytes32 skippedEvent,
        uint256 number,
        bytes32 second,
        uint256 index
    ) private view returns (Outcome memory outcome) {
        uint256 found;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].emitter != address(mine) || logs[i].topics.length < 3) continue;
            if (logs[i].topics[1] != bytes32(number) || logs[i].topics[2] != second) continue;
            if (logs[i].topics[0] == doneEvent) {
                outcome.done = true;
                found++;
            } else if (logs[i].topics[0] == skippedEvent) {
                if (index == type(uint256).max) {
                    outcome.reason = abi.decode(logs[i].data, (bytes4));
                } else {
                    uint256 place;
                    (place, outcome.reason) = abi.decode(logs[i].data, (uint256, bytes4));
                    if (place != index) continue;
                }
                outcome.skipped = true;
                found++;
            }
        }
        require(found <= 1, "a part is reported in at most one event");
    }

    function _isAbsent(Outcome memory outcome) internal pure returns (bool) {
        return !outcome.done && !outcome.skipped;
    }

    /// The four claims of epoch 2 of the `short` history, as submissions.
    function _shortEarlier(Short memory short) internal view returns (CoreMine.Proof[] memory earlier) {
        earlier = new CoreMine.Proof[](4);
        for (uint256 i = 0; i < 4; i++) {
            earlier[i] = _submission(
                short.recipients[i], short.results[i], short.one, short.hints[i], EARLIER_TIP, _payeeOf(i)
            );
        }
    }
}
