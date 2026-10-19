// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {vectorsVm, MineWithALeavesLimit} from "./PrrpMineCommitments.t.sol";
import {ProofVectors} from "./ProofVectors.sol";

/// @notice Cheatcodes this test needs beyond the others': reading a list of numbers out of the
/// fixture. Same cheatcode address.
interface CompositeVm {
    function parseJsonUintArray(string calldata json, string calldata key) external pure returns (uint256[] memory);
}

CompositeVm constant compositeVm = CompositeVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Test only. A separate contract that puts a number of the test's choosing in front of
/// the mine's primality rounds. The mine makes its candidate from a hash (section 3.6, step 5),
/// so a number built beforehand cannot be brought to its check by a proof submission.
///
/// What it runs of the mine: `_testValue`, the mine's own code for the test value of a round,
/// inherited and not changed; the mine's number of rounds; the same built-in modular
/// exponentiation; and the mine's own refusal, `CandidateNotPrime`.
///
/// What it does not run: the mine's `_requirePrime`, which is private. The loop and the one check
/// of a round (`value ^ ((l - 1) / 2) mod l` is 1 or `l - 1`) are written again here.
/// `testTheHarnessDecidesAsTheMineDoesOnCandidatesARealSubmissionBrings` compares the two on a
/// prime and a composite that real submissions bring to the mine. Nor does it run the rest of a
/// submission: the window, the commitment, the base, the hash that makes the candidate, the proof
/// equation and the record of a claim.
contract MineThatTestsAGivenCandidate is MineWithALeavesLimit {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithALeavesLimit(modulus_, values) {}

    /// The mine's rounds on `candidate`, each with the test value the mine derives for it.
    function requirePrimeGiven(uint256 candidate) external view {
        uint256 rounds = primalityRounds;
        for (uint256 round = 0; round < rounds; round++) {
            if (!_roundPasses(candidate, _testValue(candidate, round))) revert CandidateNotPrime(candidate);
        }
    }

    /// One round on `candidate` with the test value the mine derives for `round`.
    function derivedRoundPasses(uint256 candidate, uint256 round) external view returns (bool) {
        return _roundPasses(candidate, _testValue(candidate, round));
    }

    /// One round on `candidate` with a test value the caller names: what a check with fixed
    /// test values does.
    function roundPassesWith(uint256 candidate, uint256 testValue) external view returns (bool) {
        return _roundPasses(candidate, testValue);
    }

    function _roundPasses(uint256 candidate, uint256 testValue) private view returns (bool) {
        (bool answered, bytes memory reply) = address(0x05).staticcall(
            abi.encode(uint256(32), uint256(32), uint256(32), testValue, candidate >> 1, candidate)
        );
        require(answered && reply.length == 32, "the built-in modular exponentiation answers with 32 bytes");
        uint256 power = abi.decode(reply, (uint256));
        return power == 1 || power == candidate - 1;
    }
}

/// @notice A composite number built to pass fixed primality-test values is refused by the mine's
/// rounds (specification annex `docs/specs/prrp/testing.md`, section 1, "The proof";
/// `token-and-mining.md`, section 3.6, step 6).
///
/// The composite, its factors, the fixed test values and the rounds it passes come from
/// `test/fixtures/prrp_adversarial_composite.json`, which `scripts/perp_adversarial_composite.py`
/// builds and `tests/test_perp_adversarial_composite.py` checks against the reference model. It
/// reaches the rounds through `MineThatTestsAGivenCandidate`, not through a proof submission.
///
/// One refused composite says nothing about the probability bound of the mine's check, which no
/// cryptographer has reviewed. The modulus is the test modulus, whose factors are published;
/// nothing here says anything about the real modulus or about the setup assumption.
contract PrrpMineAdversarialCompositeTest is ProofVectors {
    // reference model, `candidate_prime` of the `composite-hint` submission (vectors.json,
    // refused[10]: the published recipient and result with a hint of 0).
    uint256 constant COMPOSITE_A_REAL_SUBMISSION_BRINGS =
        0xd1bfd68da56898c072ca7cc0756d376801874b1ba0d2f7c3734d79d4ff36f87b;

    MineThatTestsAGivenCandidate harness;
    string fixture;
    uint256 composite;

    function setUp() public {
        _readVectors();
        vm.etch(VECTOR_MINE, address(new MineThatTestsAGivenCandidate(modulus, [T, W, P, B, H, R, T0])).code);
        mine = PrrpMine(VECTOR_MINE);
        harness = MineThatTestsAGivenCandidate(VECTOR_MINE);
        _openTheWorkWindowOfEpochTwo();
        fixture = vm.readFile("test/fixtures/prrp_adversarial_composite.json");
        composite = uint256(vectorsVm.parseJsonBytes32(fixture, ".composite"));
    }

    function testTheFixtureNamesACompositeOfTheFormOfACandidatePrime() public view {
        uint256 product = 1;
        for (uint256 i = 0; i < 3; i++) {
            uint256 factor =
                uint256(vectorsVm.parseJsonBytes32(fixture, string.concat(".factors[", vectorsVm.toString(i), "]")));
            require(factor > 1 && factor < composite, "a proper factor");
            // Checked arithmetic: the product of the three never passes 256 bits.
            product *= factor;
        }
        require(product == composite, "the three factors multiply to the composite");
        require(composite >> 255 == 1 && composite & 3 == 3, "top bit and two lowest bits set, as step 5 sets them");
    }

    function testEveryFixedTestValuePassesItsRoundOnTheComposite() public view {
        uint256[] memory values = compositeVm.parseJsonUintArray(fixture, ".fixed_test_values");
        require(values.length == 16 && values[0] == 2 && values[15] == 53, "the first sixteen primes");
        for (uint256 i = 0; i < values.length; i++) {
            require(harness.roundPassesWith(composite, values[i]), "a fixed test value does not expose the composite");
        }
    }

    function testTheMinesDerivedTestValuesRefuseTheCompositeWithNothingRecorded() public {
        vm.warp(PROOFS_OPEN);
        uint256 count = mine.epoch(EPOCH).count;
        uint256 latest = mine.latestEpoch();

        miningVm.record();
        (bool accepted, bytes memory reply) =
            address(harness).call(abi.encodeCall(MineThatTestsAGivenCandidate.requirePrimeGiven, (composite)));
        (, bytes32[] memory written) = miningVm.accesses(address(harness));

        require(!accepted, "the composite is refused");
        require(
            keccak256(reply) == keccak256(abi.encodeWithSelector(CoreMine.CandidateNotPrime.selector, composite)),
            "with the mine's refusal for a candidate that is not prime, naming the composite"
        );
        require(written.length == 0, "no storage slot was written");
        require(mine.epoch(EPOCH).count == count, "the count of verified claims is unchanged");
        require(mine.latestEpoch() == latest, "and no epoch was left behind");
    }

    function testTheCompositePassesExactlyTheDerivedRoundsTheReferenceModelRecords() public view {
        require(vm.parseJsonUint(fixture, ".derived_values.rounds") == R, "the fixture's rounds are the mine's");
        uint256[] memory passed = compositeVm.parseJsonUintArray(fixture, ".derived_values.rounds_passed");
        uint256 next;
        for (uint256 round = 0; round < R; round++) {
            bool recorded = next < passed.length && passed[next] == round;
            if (recorded) next++;
            require(harness.derivedRoundPasses(composite, round) == recorded, "the round ends as the model says");
        }
        require(next == passed.length && passed.length < R, "every recorded round was met, and some round refuses");
        require(
            !harness.derivedRoundPasses(composite, vm.parseJsonUint(fixture, ".derived_values.first_refusing_round")),
            "the first refusing round refuses"
        );
    }

    function testTheHarnessDecidesAsTheMineDoesOnCandidatesARealSubmissionBrings() public {
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        vm.warp(PROOFS_OPEN);

        // vectors.json, `composite-hint` (refused[10]): the mine's own `_requirePrime` refuses the
        // candidate that submission brings, and names it.
        CoreMine.Proof memory proof = _published(NO_TIP);
        proof.hint = uint16(vm.parseJsonUint(first, ".refused[10].hint"));
        bytes memory refusal =
            abi.encodeWithSelector(CoreMine.CandidateNotPrime.selector, COMPOSITE_A_REAL_SUBMISSION_BRINGS);
        vm.expectRevert(refusal);
        mine.prove(proof);
        vm.expectRevert(refusal);
        harness.requirePrimeGiven(COMPOSITE_A_REAL_SUBMISSION_BRINGS);

        // vectors.json, accepted[0].prime.candidate: the candidate of the published valid proof,
        // which the mine's own `_requirePrime` lets through.
        mine.prove(_published(NO_TIP));
        require(mine.epoch(EPOCH).count == 1, "the mine verified the published proof");
        harness.requirePrimeGiven(uint256(vectorsVm.parseJsonBytes32(first, ".accepted[0].prime.candidate")));
    }
}
