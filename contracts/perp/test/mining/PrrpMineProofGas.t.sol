// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {gasVm} from "./PrrpMineAdvanceGas.t.sol";
import {vectorsVm} from "./PrrpMineCommitments.t.sol";
import {ProofVectors} from "./ProofVectors.sol";

/// @notice The gas of a single proof at 16 and at 64 primality rounds, printed, with the planning
/// figure of annex `token-and-mining.md`, section 3.9 beside it: 380,000 gas for a proof sent by
/// itself with 64 rounds. Run with `-vv` to see the figures.
///
/// Each measured call is a transaction of its own (forge's `isolate` setting, on by default), so
/// a figure includes the 21,000 gas every transaction pays, the call data of two 256-byte values,
/// the built-in modular exponentiation and the storage of a new claim. The test checks that this
/// is how it was run. The local node prices everything as Ethereum does at Cancun, the built-in
/// operation included; nothing here is a measurement of HyperEVM or Elysium (the annex puts the
/// built-in operation at six times this price on Elysium), and the modulus is the test modulus.
///
/// The planning figure is not a limit the contract enforces, and at 64 rounds a proof costs more
/// than it: about 419,000 gas with nothing to advance. At this pricing the built-in operation
/// alone charges about 174,000 for the two exponentiations modulo `N` and 1,354 for each round,
/// 87,000 for 64, whatever the contract around it does; a round costs 2,139 in all. A
/// transaction's 21,000, the call data and the storage make up most of the rest. The test holds
/// a proof under `HELD_UNDER`, so that a change which makes it dearer still is noticed.
///
/// No loop in the proof check has a length the caller chooses freely: the primality test runs
/// the mine's `R` rounds, the numbers modulo `N` are eight words, the base is nine blocks, and
/// the one loop that follows the caller, over the siblings of a path, is refused above 24 before
/// it starts. The test shows it from outside: direct proofs for different recipients, hints,
/// tips and payees cost the same within what a few bits of an exponent cost.
contract PrrpMineProofGasTest is ProofVectors {
    event log_named_uint(string key, uint256 val);

    uint256 constant PLANNED = 380_000;
    uint256 constant HELD_UNDER = 440_000;
    /// The most by which two direct proofs with nothing to advance may differ: the built-in
    /// operation charges about 341 gas for each bit of an exponent, and call data and a stored
    /// address differ by a few hundred.
    uint256 constant SPREAD = 5_000;

    function setUp() public {
        _readVectors();
    }

    function testTheGasOfASingleProofAtSixteenPrimalityRoundsIsPrinted() public {
        uint256[6] memory used = _measure(16);
        require(used[1] <= PLANNED, "at 16 rounds a proof costs more than the planning figure for 64");
    }

    function testTheGasOfASingleProofAtSixtyFourPrimalityRoundsIsPrintedBesideThePlanningFigure() public {
        emit log_named_uint("planning figure, a proof sent by itself at 64 rounds", PLANNED);
        uint256[6] memory used = _measure(64);
        require(used[1] > PLANNED, "a proof is within its planning figure: say so above");
        require(used[1] <= HELD_UNDER, "a proof with nothing to advance has become dearer");
        require(used[4] <= HELD_UNDER, "a proof under a root of 8 has become dearer");
    }

    /// Five proofs and a late copy on a mine with `rounds` primality rounds, each printed:
    /// a direct proof that also starts the next epoch; three direct proofs with nothing to
    /// advance; one under a root with three siblings; and a copy of the first.
    function _measure(uint256 rounds) internal returns (uint256[6] memory used) {
        _place(T, rounds);
        _openTheWorkWindowOfEpochTwo();
        // tip-vectors.json: `no-tip`; two commitments of the published lists recorded by
        // themselves; the list of 8. vectors.json: `proof-above-half`, wrapped with no tip.
        mine.recordCommitment(EPOCH, _commitment(NO_TIP));
        mine.recordCommitment(EPOCH, C_ABOVE_HALF);
        mine.recordCommitment(EPOCH, _commitment(UNDER_LEAVES_OF_3));
        mine.recordCommitment(EPOCH, _commitment(UNDER_LEAVES_OF_5));
        mine.recordLeaves(EPOCH, vectorsVm.parseJsonBytes32Array(tips, _at("leaves", 4, ".commitments")));

        mine.advance();
        uint256 nothing = gasVm.lastFrameGas().gasTotalUsed;
        mine.advance();
        require(
            nothing == gasVm.lastFrameGas().gasTotalUsed && nothing > 21_000,
            "run with forge's isolate setting on: one transaction a call"
        );
        vm.warp(PROOFS_OPEN);

        CoreMine.Proof memory first_ = _published(NO_TIP);
        used[0] = _prove(first_);
        require(mine.latestEpoch() == 3, "the first proof started epoch 3");
        used[1] = _prove(_firstAccepted(FIRST_PROOF_ABOVE_HALF));
        CoreMine.Proof memory direct = _published(UNDER_LEAVES_OF_3);
        direct.underRoot = false;
        used[2] = _prove(direct);
        direct = _published(UNDER_LEAVES_OF_5);
        direct.underRoot = false;
        used[3] = _prove(direct);
        used[4] = _prove(_published(UNDER_LEAVES_OF_8));
        require(mine.epoch(EPOCH).count == 5, "five verified claims");
        require(_refusal(first_) == CoreMine.ClaimAlreadyVerified.selector, "the copy is refused");
        used[5] = gasVm.lastFrameGas().gasTotalUsed;

        string memory at = string.concat("R = ", vectorsVm.toString(rounds), ": ");
        emit log_named_uint(string.concat(at, "prove, direct, that also starts the next epoch"), used[0]);
        emit log_named_uint(string.concat(at, "prove, direct, tip of zero, nothing to advance"), used[1]);
        emit log_named_uint(string.concat(at, "prove, direct, open tip, nothing to advance"), used[2]);
        emit log_named_uint(string.concat(at, "prove, direct, tip of zero, another recipient"), used[3]);
        emit log_named_uint(string.concat(at, "prove, under a root, three siblings, named payee"), used[4]);
        emit log_named_uint(string.concat(at, "prove, a late copy, refused"), used[5]);

        for (uint256 i = 2; i < 4; i++) {
            uint256 apart = used[i] > used[1] ? used[i] - used[1] : used[1] - used[i];
            require(apart <= SPREAD, "two direct proofs differ by more than an exponent's bits explain");
        }
        require(used[5] < 40_000, "a late copy costs little more than its call data");
    }

    function _prove(CoreMine.Proof memory proof) internal returns (uint256 used) {
        // Compare direct recipient proofs at the same authorization cost. The version 2
        // consent tests measure a signed relay proof separately.
        proof.tipAuthorization = hex"";
        vm.prank(proof.recipient);
        mine.prove(proof);
        used = gasVm.lastFrameGas().gasTotalUsed;
        require(_verified(proof.recipient), "verified");
    }
}
