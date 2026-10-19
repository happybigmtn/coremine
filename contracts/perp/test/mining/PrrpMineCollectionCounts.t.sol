// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {vectorsVm} from "./PrrpMineCommitments.t.sol";
import {CollectionMine} from "./CollectionMine.sol";

/// @notice Cheatcodes for reading the lists of the short-proof fixture. Same cheatcode address.
interface ShortProofsVm {
    function parseJsonAddressArray(string calldata json, string calldata key) external pure returns (address[] memory);
    function parseJsonBytesArray(string calldata json, string calldata key) external pure returns (bytes[] memory);
    function parseJsonUintArray(string calldata json, string calldata key) external pure returns (uint256[] memory);
}

ShortProofsVm constant shortProofsVm = ShortProofsVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Test only. A thousand proofs of short computations (16 squarings, 8 primality rounds)
/// for epoch 2 of the mine at the vectors' address, written by the reference model
/// (`scripts/perp_consent_test_proofs.py`). They give an epoch as many verified claims as a
/// test needs; the published vectors hold proofs for four recipients only. The honest proof
/// value of so short a computation is one.
///
/// The fixture holds each recipient's work fingerprint. A test forms the commitment from it with
/// the tip and the payee it wants, as a miner does, and the mine accepts the proof only if that
/// is the commitment it computes itself.
abstract contract ShortProofs is CollectionMine {
    uint256 constant SHORT_SQUARINGS = 16;
    uint256 constant SHORT_ROUNDS = 8;
    // tip-vectors.json, proofs[1].payee: the payee the published commitments name.
    address constant PAYEE = 0xd9aa8583b87c306bC42fF40eECDd8a3D85dd47f6;
    address constant COLLECTOR = address(0xC0113C7);

    struct Short {
        address[] recipients;
        bytes[] results;
        uint256[] hints;
        bytes32[] fingerprints;
        bytes one;
    }

    function _readShortProofs() internal returns (Short memory short) {
        string memory file = vm.readFile("test/fixtures/prrp_collection_test_proofs_consent_v2.json");
        _loadTestKeys(file);
        require(vm.parseJsonUint(file, ".mine.T") == SHORT_SQUARINGS, "the fixture's T");
        require(vm.parseJsonUint(file, ".mine.R") == SHORT_ROUNDS, "the fixture's R");
        require(vm.parseJsonUint(file, ".mine.chain_id") == 31337, "the fixture's chain");
        require(vm.parseJsonUint(file, ".epoch") == EPOCH, "the fixture's epoch");
        require(vectorsVm.parseJsonBytes32(file, ".seed") == SEED_TWO, "the fixture's seed is the published one");
        short.recipients = shortProofsVm.parseJsonAddressArray(file, ".recipients");
        short.results = shortProofsVm.parseJsonBytesArray(file, ".y");
        short.hints = shortProofsVm.parseJsonUintArray(file, ".hints");
        short.fingerprints = vectorsVm.parseJsonBytes32Array(file, ".fingerprints");
        short.one = vm.parseJsonBytes(file, ".pi");
        require(short.recipients.length == 1000 && short.results.length == 1000, "a thousand proofs");
        require(short.hints.length == 1000 && short.fingerprints.length == 1000, "with every field");
    }

    /// The commitment a miner forms from its work fingerprint, a tip and a payee
    /// (`decentralized-operation.md`, section 3.1).
    function _commitmentWith(bytes32 fingerprint, uint256 tip, address payee) internal pure returns (bytes32) {
        return keccak256(abi.encodePacked("PRRP-tip", fingerprint, tip, payee));
    }

    function _submission(
        address recipient,
        bytes memory result,
        bytes memory one,
        uint256 hint,
        uint256 tip,
        address payee
    ) internal view returns (CoreMine.Proof memory proof) {
        proof.number = EPOCH;
        proof.recipient = recipient;
        proof.result = result;
        proof.proofValue = one;
        proof.hint = uint16(hint);
        proof.tip = tip;
        proof.payee = payee;
        _authorize(proof);
    }

    /// Epoch 2 with `count` verified claims, the first `count` of the fixture: claim `i` made
    /// with `tipOf[i]` and the payee `PAYEE` when its tip is above zero, and with no tip and no
    /// payee where `tipOf` is shorter. Proved by the relayer. Ends in the proof window.
    function _verifyTheFirst(Short memory short, uint256 count, uint256[] memory tipOf) internal {
        _openTheWorkWindowOfEpochTwo();
        for (uint256 i = 0; i < count; i++) {
            uint256 tip = i < tipOf.length ? tipOf[i] : 0;
            mine.recordCommitment(EPOCH, _commitmentWith(short.fingerprints[i], tip, tip == 0 ? address(0) : PAYEE));
        }
        vm.warp(PROOFS_OPEN);
        vm.startPrank(RELAYER);
        for (uint256 i = 0; i < count; i++) {
            uint256 tip = i < tipOf.length ? tipOf[i] : 0;
            mine.prove(
                _submission(
                    short.recipients[i], short.results[i], short.one, short.hints[i], tip, tip == 0 ? address(0) : PAYEE
                )
            );
        }
        vm.stopPrank();
        require(mine.epoch(EPOCH).count == count, "every proof made a verified claim");
    }
}

/// @notice Epochs with 1, 3, 7 and 1,000 verified claims: the sum created is the reward times
/// the number collected and never exceeds the epoch's stored budget (specification, "Properties
/// that must hold", property 2). Every reward and every split is a row of `rewards` in
/// `docs/specs/perp-mining-vectors/tip-vectors.json`; the totals beside them are worked by hand.
///
/// The claims come from proofs of short computations on the test modulus (`ShortProofs`).
/// Nothing here says anything about the real modulus, the real workload or the setup assumption.
contract PrrpMineCollectionCountsTest is ShortProofs {
    function setUp() public {
        _readVectors();
        _build(SHORT_SQUARINGS, SHORT_ROUNDS, B, H);
    }

    /// tip-vectors.json, rewards `one-claim`.
    function testOneClaimTakesTheWholeBudget() public {
        (uint256 reward, uint256 toRecipient, uint256 toPayee) = _row(5, "one-claim", B, 1, 20 ether);
        Short memory short = _readShortProofs();
        _verifyTheFirst(short, 1, _tips(20 ether, 1));
        vm.warp(PROOFS_CLOSED);

        _collectAndCheckTheSum(short, 1, reward, toRecipient);
        require(token.balanceOf(PAYEE) == toPayee && toPayee == 20 ether, "the tip");
        require(token.minedTotal() == B, "one claim: the sum created is the stored budget itself");
    }

    /// tip-vectors.json, rewards `three-claims`.
    function testThreeClaimsCreateThreeRewardsAndLeaveTwoBaseUnitsUncreated() public {
        (uint256 reward, uint256 toRecipient, uint256 toPayee) = _row(6, "three-claims", B, 3, 20 ether);
        Short memory short = _readShortProofs();
        _verifyTheFirst(short, 3, _tips(20 ether, 3));
        vm.warp(PROOFS_CLOSED);

        _collectAndCheckTheSum(short, 3, reward, toRecipient);
        require(token.balanceOf(PAYEE) == 3 * toPayee, "three tips");
        require(token.minedTotal() == 41_666_666666666666666664, "3 x 13,888.888888888888888888");
    }

    /// tip-vectors.json, rewards `seven-claims`. Five of the seven collect.
    function testSevenClaimsOfWhichFiveCollectCreateFiveRewards() public {
        (uint256 reward, uint256 toRecipient, uint256 toPayee) = _row(7, "seven-claims", B, 7, 20 ether);
        Short memory short = _readShortProofs();
        _verifyTheFirst(short, 7, _tips(20 ether, 7));
        vm.warp(PROOFS_CLOSED);

        _collectAndCheckTheSum(short, 5, reward, toRecipient);
        require(token.balanceOf(PAYEE) == 5 * toPayee, "five tips");
        require(token.minedTotal() == 29_761_904761904761904760, "5 x 5,952.380952380952380952");
        require(token.balanceOf(short.recipients[5]) == 0 && token.balanceOf(short.recipients[6]) == 0, "two wait");

        // The other two, much later: 7 x 5,952.380952380952380952, two base units short of the budget.
        vm.warp(PROOFS_CLOSED + 500 * W);
        mine.collect(EPOCH, short.recipients[6]);
        mine.collect(EPOCH, short.recipients[5]);
        require(token.minedTotal() == 41_666_666666666666666664 && token.minedTotal() <= B, "seven rewards");
    }

    /// A thousand claims. tip-vectors.json, rewards `tip-below-reward`, `tip-equal-to-reward`,
    /// `tip-one-below-reward` for the first three claims and `no-tip` for the other 997.
    function testAThousandClaimsCreateAThousandRewardsAndLeave666BaseUnitsUncreated() public {
        uint256[] memory tipOf = new uint256[](3);
        uint256[3] memory toRecipient;
        uint256[3] memory toPayee;
        uint256 reward;
        tipOf[0] = 20 ether;
        tipOf[1] = 41_666666666666666666;
        tipOf[2] = 41_666666666666666665;
        (reward, toRecipient[0], toPayee[0]) = _row(0, "tip-below-reward", B, 1000, tipOf[0]);
        (, toRecipient[1], toPayee[1]) = _row(1, "tip-equal-to-reward", B, 1000, tipOf[1]);
        (, toRecipient[2], toPayee[2]) = _row(2, "tip-one-below-reward", B, 1000, tipOf[2]);
        (uint256 sameReward, uint256 whole, uint256 none) = _row(4, "no-tip", B, 1000, 0);
        require(reward == 41_666666666666666666 && sameReward == reward, "the published reward of a thousand claims");
        require(whole == reward && none == 0, "no tip: the whole reward to the recipient");
        require(toRecipient[1] == 0 && toRecipient[2] == 1, "a tip equal to the reward, and one base unit below");

        Short memory short = _readShortProofs();
        _verifyTheFirst(short, 1000, tipOf);
        vm.warp(PROOFS_CLOSED);
        (bool isFinal, uint256 read) = mine.rewardOf(EPOCH);
        require(isFinal && read == reward, "rewardOf");

        uint256 paid;
        vm.startPrank(COLLECTOR);
        for (uint256 i = 0; i < 1000; i++) {
            mine.collect(EPOCH, short.recipients[i]);
            require(token.balanceOf(short.recipients[i]) == (i < 3 ? toRecipient[i] : whole), "to the recipient");
            if (i < 3) paid += toPayee[i];
            require(token.balanceOf(PAYEE) == paid, "to the payee");
            require(token.minedTotal() == reward * (i + 1), "the sum created is the reward times the number collected");
            require(token.minedTotal() <= B, "and never exceeds the stored budget");
        }
        vm.stopPrank();
        // 1,000 x 41.666666666666666666: 666 base units of the budget are never created.
        require(token.minedTotal() == 41_666_666666666666666000 && B - token.minedTotal() == 666, "the remainder");
        require(token.totalSupply() == token.minedTotal() && token.balanceOf(COLLECTOR) == 0, "nothing else exists");
        require(mine.epoch(EPOCH).budget == B && mine.epoch(EPOCH).count == 1000, "the stored figures are as they were");
    }

    // ------------------------------------------------------------------ helpers

    function _tips(uint256 tip, uint256 count) internal pure returns (uint256[] memory tipOf) {
        tipOf = new uint256[](count);
        for (uint256 i = 0; i < count; i++) {
            tipOf[i] = tip;
        }
    }

    /// The first `collecting` recipients collect, one by one. After each, the recipient holds
    /// `toRecipient` and the mined counter is `reward` times the number collected.
    function _collectAndCheckTheSum(Short memory short, uint256 collecting, uint256 reward, uint256 toRecipient)
        internal
    {
        uint256 budget = mine.epoch(EPOCH).budget;
        vm.startPrank(COLLECTOR);
        for (uint256 i = 0; i < collecting; i++) {
            mine.collect(EPOCH, short.recipients[i]);
            require(token.balanceOf(short.recipients[i]) == toRecipient, "to the recipient");
            require(token.minedTotal() == reward * (i + 1), "the sum created is the reward times the number collected");
            require(token.minedTotal() <= budget && token.totalSupply() == token.minedTotal(), "within the budget");
        }
        vm.stopPrank();
        require(token.balanceOf(COLLECTOR) == 0, "the sender of the collections received nothing");
    }
}

/// @notice Property 2 over fuzzed epochs: for 1 to 12 verified claims with drawn tips and payees,
/// and a drawn sequence of collections by drawn callers at drawn times, repeats and strangers
/// included, the sum created is the reward times the number of recipients that collected, no
/// recipient collects twice, and the recipient and the address paid receive amounts that sum to
/// the reward.
///
/// The reward of each count is a constant below, `floor(B / count)` worked outside this file.
contract PrrpMineCollectionPropertiesTest is ShortProofs {
    uint256 constant MOST = 12;

    address[] recipients;
    bytes[] results;
    uint256[] hints;
    bytes32[] fingerprints;
    bytes one;
    uint256[MOST] rewards = [
        41_666_666666666666666666,
        20_833_333333333333333333,
        13_888_888888888888888888,
        10_416_666666666666666666,
        8_333_333333333333333333,
        6_944_444444444444444444,
        5_952_380952380952380952,
        5_208_333333333333333333,
        4_629_629629629629629629,
        4_166_666666666666666666,
        3_787_878787878787878787,
        3_472_222222222222222222
    ];

    // One run's draws and its record.
    uint256 seed;
    uint256 drawn;
    uint256[MOST] offered;
    address[MOST] paidTo;
    bool[MOST] collected;

    function setUp() public {
        _readVectors();
        _build(SHORT_SQUARINGS, SHORT_ROUNDS, B, H);
        Short memory short = _readShortProofs();
        for (uint256 i = 0; i < MOST; i++) {
            recipients.push(short.recipients[i]);
            results.push(short.results[i]);
            hints.push(short.hints[i]);
            fingerprints.push(short.fingerprints[i]);
        }
        one = short.one;
        _openTheWorkWindowOfEpochTwo();
    }

    function testFuzzTheSumCollectedIsTheRewardTimesTheRecipientsThatCollected(uint256 draw) public {
        seed = draw;
        uint256 count = 1 + _next() % MOST;
        uint256 reward = rewards[count - 1];
        _verifyDrawnClaims(count, reward);
        vm.warp(PROOFS_CLOSED + _next() % (30 * W));
        require(mine.epoch(EPOCH).budget == B, "the stored budget");

        uint256 number;
        for (uint256 attempt = 0; attempt < 3 * count; attempt++) {
            if (_next() % 4 == 0) vm.warp(miningVm.getBlockTimestamp() + _next() % (5 * W));
            if (_next() % 4 == 0) vm.roll(miningVm.getBlockNumber() + 1 + _next() % 300);
            number += _attempt(count, reward);
            require(token.minedTotal() == reward * number, "the sum is the reward times the number that collected");
            require(token.minedTotal() <= B && token.totalSupply() == token.minedTotal(), "within the stored budget");
        }
        require(token.balanceOf(COLLECTOR) == 0 && token.balanceOf(STRANGER) == 0, "a sender receives nothing");
        (bool isFinal, uint256 read) = mine.rewardOf(EPOCH);
        require(isFinal && read == reward && mine.epoch(EPOCH).count == count, "the stored figures are as they were");
    }

    /// The properties above say little unless the runs collect something.
    function testTheDrawsReachEveryCountAndCollectMostClaims() public {
        uint256 start = miningVm.snapshotState();
        uint256 claims;
        uint256 paid;
        for (uint256 draw = 1; draw <= 24; draw++) {
            seed = draw;
            uint256 count = 1 + _next() % MOST;
            _verifyDrawnClaims(count, rewards[count - 1]);
            vm.warp(PROOFS_CLOSED);
            for (uint256 attempt = 0; attempt < 3 * count; attempt++) {
                paid += _attempt(count, rewards[count - 1]);
            }
            claims += count;
            miningVm.revertToState(start);
            drawn = 0;
            for (uint256 i = 0; i < MOST; i++) {
                collected[i] = false;
            }
        }
        require(claims >= 100 && 2 * paid >= claims, "at least half of the claims drawn were collected");
    }

    /// `count` claims with drawn terms: a tip of zero, of one base unit, just below, at and just
    /// above the reward, of the whole first budget, or any amount up to it; offered to whoever
    /// submits the proof, to the named payee, or to the recipient itself.
    function _verifyDrawnClaims(uint256 count, uint256 reward) internal {
        address[MOST] memory payees;
        for (uint256 i = 0; i < count; i++) {
            uint256 kind = _next() % 7;
            uint256 tip = kind == 0 ? 0 : kind == 1 ? 1 : kind == 2 ? reward - 1 : kind == 3 ? reward : B;
            if (kind == 4 && reward < B) tip = reward + 1;
            if (kind == 6) tip = _next() % (B + 1);
            kind = _next() % 3;
            payees[i] = kind == 0 ? address(0) : kind == 1 ? PAYEE : recipients[i];
            offered[i] = tip;
            // section 3.6, step 10: the payee, else the sender of the proof if there is a tip.
            paidTo[i] = payees[i] != address(0) ? payees[i] : tip != 0 ? RELAYER : address(0);
            mine.recordCommitment(EPOCH, _commitmentWith(fingerprints[i], tip, payees[i]));
        }
        vm.warp(PROOFS_OPEN);
        for (uint256 i = 0; i < count; i++) {
            vm.prank(RELAYER);
            mine.prove(_submission(recipients[i], results[i], one, hints[i], offered[i], payees[i]));
        }
        require(mine.epoch(EPOCH).count == count, "every proof made a verified claim");
    }

    /// One drawn collection, for a recipient with a claim, a stranger or the caller itself.
    /// Returns one if it paid.
    function _attempt(uint256 count, uint256 reward) internal returns (uint256 paid) {
        uint256 index = _next() % (count + 2);
        address who = index < count ? recipients[index] : index == count ? STRANGER : COLLECTOR;
        uint256 kind = _next() % 3;
        address caller = kind == 0 ? COLLECTOR : kind == 1 ? STRANGER : who;
        address tipTo = index < count ? paidTo[index] : address(0);
        uint256 heldByRecipient = token.balanceOf(who);
        uint256 heldByPayee = token.balanceOf(tipTo);

        vm.prank(caller);
        bytes4 refusal = _collectionRefusal(EPOCH, who);

        if (index >= count) {
            require(refusal == CoreMine.NoVerifiedClaim.selector, "no verified claim, no collection");
            return 0;
        }
        if (collected[index]) {
            require(refusal == CoreMine.AlreadyCollected.selector, "no recipient collects twice");
            return 0;
        }
        require(refusal == bytes4(0), "a verified claim of a final epoch is collected");
        collected[index] = true;
        uint256 tip = offered[index] < reward ? offered[index] : reward;
        if (tipTo == who) {
            require(token.balanceOf(who) - heldByRecipient == reward, "a recipient that is its own payee: the reward");
        } else {
            require(token.balanceOf(who) - heldByRecipient == reward - tip, "the reward less the tip");
            require(token.balanceOf(tipTo) - heldByPayee == tip, "the tip, or the whole reward if that is smaller");
        }
        return 1;
    }

    function _next() internal returns (uint256) {
        return uint256(keccak256(abi.encode(seed, drawn++)));
    }
}
