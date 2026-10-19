// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {CollectionMine} from "./CollectionMine.sol";
import {vm} from "../Vm.sol";
import {proofVm} from "./ProofVectors.sol";
import {miningVm} from "./MiningVm.sol";
import {gasVm} from "./PrrpMineAdvanceGas.t.sol";

contract PrrpMineTipConsentTest is CollectionMine {
    event log_named_uint(string key, uint256 val);
    function setUp() public {
        _readVectors();
        _build(T, R, B, H);
        _openTheWorkWindowOfEpochTwo();
    }

    function testOutsiderCannotTakeTheRewardOrUseTheVictimsClaim() public {
        CoreMine.Proof memory theft = _published(TIP_OF_B);
        CoreMine.Proof memory honest = _published(TIP_OF_B);
        honest.tip = 0;
        honest.payee = address(0);
        honest.tipAuthorization = hex"";
        // The outsider computed the victim's work independently and recorded the whole reward
        // as its tip. Both commitments are valid and recorded before the deadline.
        theft.payee = STRANGER;
        bytes32 stolen = keccak256(abi.encodePacked("PRRP-tip",
            keccak256(abi.encodePacked("PERP-commit", uint256(31337), address(mine), EPOCH,
                theft.recipient, theft.result)), theft.tip, theft.payee));
        mine.recordCommitment(EPOCH, stolen);
        mine.recordCommitment(EPOCH, keccak256(abi.encodePacked("PRRP-tip",
            keccak256(abi.encodePacked("PERP-commit", uint256(31337), address(mine), EPOCH,
                honest.recipient, honest.result)), uint256(0), address(0))));
        vm.warp(PROOFS_OPEN);
        vm.prank(STRANGER);
        bytes4 reason = _refusal(theft);
        if (reason == bytes4(0)) {
            vm.warp(PROOFS_CLOSED);
            mine.collect(EPOCH, theft.recipient);
            require(mine.token().balanceOf(STRANGER) == B, "unchanged mine paid the stolen reward");
        }
        require(reason == bytes4(keccak256("TipNotAuthorized()")), "outsider's tip must be refused");
        require(mine.epoch(EPOCH).count == 0, "refusal uses no claim");
        vm.prank(honest.recipient);
        mine.prove(honest);
        vm.warp(PROOFS_CLOSED);
        mine.collect(EPOCH, honest.recipient);
        require(mine.token().balanceOf(honest.recipient) == B, "victim receives its full reward");
        require(mine.token().balanceOf(STRANGER) == 0, "outsider receives nothing");
    }

    function testVersionTwoConsentVectorsMatchTheContract() public {
        string memory file = vm.readFile("../../docs/specs/perp-mining-vectors/tip-consent-v2.json");
        require(vm.parseJsonUint(file, ".interface_version") == mine.INTERFACE_VERSION(), "version 2");
        CoreMine.Proof memory proof;
        proof.number = EPOCH;
        proof.recipient = proofVm.parseJsonAddress(file, ".recipient");
        proof.result = vm.parseJsonBytes(file, ".result");
        proof.proofValue = vm.parseJsonBytes(file, ".proof");
        proof.hint = uint16(vm.parseJsonUint(file, ".hint"));
        // All vectors use the same computation; only consent and tip terms differ.
        uint256 caseCount = vm.parseJsonUint(file, ".case_count");
        for (uint256 i; i < caseCount; ++i) {
            string memory at = _at("cases", i, "");
            mine.recordCommitment(EPOCH, bytes32(vm.parseJsonBytes(file, string.concat(at, ".commitment"))));
        }
        vm.warp(PROOFS_OPEN);
        for (uint256 i; i < caseCount; ++i) {
            uint256 snapshot = miningVm.snapshotState();
            string memory at = _at("cases", i, "");
            proof.tip = vm.parseJsonUint(file, string.concat(at, ".tip"));
            proof.payee = proofVm.parseJsonAddress(file, string.concat(at, ".payee"));
            proof.tipAuthorization = vm.parseJsonBytes(file, string.concat(at, ".authorization"));
            address sender = proofVm.parseJsonAddress(file, string.concat(at, ".submitter"));
            vm.prank(sender);
            bytes4 reason = _refusal(proof);
            bool accepted = proofVm.parseJsonBool(file, string.concat(at, ".accepted"));
            require(reason == (accepted ? bytes4(0) : CoreMine.TipNotAuthorized.selector),
                    vm.parseJsonString(file, string.concat(at, ".name")));
            require(mine.epoch(EPOCH).count == (accepted ? 1 : 0), "only authorized proofs occupy a claim");
            if (accepted) {
                vm.warp(PROOFS_CLOSED);
                mine.collect(EPOCH, proof.recipient);
                require(token.balanceOf(proof.recipient) == B - proof.tip, "recipient receives the remainder");
                address paidTo = proof.payee == address(0) ? sender : proof.payee;
                if (proof.tip != 0) require(token.balanceOf(paidTo) == proof.tip, "signed payee receives tip");
            }
            require(miningVm.revertToState(snapshot), "each case starts without a claim");
        }
    }

    function _consentedProof(uint256 index) internal view returns (CoreMine.Proof memory proof) {
        string memory file = vm.readFile("../../docs/specs/perp-mining-vectors/tip-consent-v2.json");
        proof.number = EPOCH;
        proof.recipient = proofVm.parseJsonAddress(file, ".recipient");
        proof.result = vm.parseJsonBytes(file, ".result");
        proof.proofValue = vm.parseJsonBytes(file, ".proof");
        proof.hint = uint16(vm.parseJsonUint(file, ".hint"));
        string memory at = _at("cases", index, "");
        proof.tip = vm.parseJsonUint(file, string.concat(at, ".tip"));
        proof.payee = proofVm.parseJsonAddress(file, string.concat(at, ".payee"));
        proof.tipAuthorization = vm.parseJsonBytes(file, string.concat(at, ".authorization"));
    }

    function _recordConsentedProof(uint256 index) internal {
        string memory file = vm.readFile("../../docs/specs/perp-mining-vectors/tip-consent-v2.json");
        mine.recordCommitment(EPOCH, bytes32(vm.parseJsonBytes(file, _at("cases", index, ".commitment"))));
    }

    function testBatchRejectsUnauthorizedWorkAndStillAcceptsTheRecipientsSignedProof() public {
        _recordConsentedProof(0);
        CoreMine.Proof[] memory proofs = new CoreMine.Proof[](2);
        proofs[0] = _consentedProof(3);
        proofs[1] = _consentedProof(0);
        vm.warp(PROOFS_OPEN);
        vm.prank(STRANGER);
        mine.proveMany(proofs);
        require(mine.epoch(EPOCH).count == 1, "only the authorized item was verified");
        (, uint256 tip, address paidTo) = mine.claim(EPOCH, proofs[1].recipient);
        require(tip == proofs[1].tip && paidTo == proofs[1].payee, "the recipient authorized these terms");
    }

    function testCombinedCallHonorsConsentFromTheOriginalSender() public {
        _recordConsentedProof(13);
        CoreMine.Proof memory proof = _consentedProof(13);
        vm.warp(PROOFS_OPEN);
        vm.prank(STRANGER);
        mine.mine(CoreMine.Commitment(0, bytes32(0)), proof, new CoreMine.Collection[](0));
        (CoreMine.ClaimState state,, address paidTo) = mine.claim(EPOCH, proof.recipient);
        require(state == CoreMine.ClaimState.Verified && paidTo == STRANGER, "open tip pays original sender");
    }

    function testProofGasWithAndWithoutARecipientSignature() public {
        _recordConsentedProof(0);
        CoreMine.Proof memory proof = _consentedProof(0);
        vm.warp(PROOFS_OPEN);
        mine.advance();
        uint256 snapshot = miningVm.snapshotState();
        vm.prank(STRANGER);
        mine.prove(proof);
        uint256 signedGas = gasVm.lastFrameGas().gasTotalUsed;
        require(miningVm.revertToState(snapshot), "restore claim and epoch");
        proof.tipAuthorization = hex"";
        vm.prank(proof.recipient);
        mine.prove(proof);
        uint256 directGas = gasVm.lastFrameGas().gasTotalUsed;
        emit log_named_uint("local Cancun gas, signed relay proof", signedGas);
        emit log_named_uint("local Cancun gas, recipient proof without signature", directGas);
        require(signedGas > directGas, "signature verification and its calldata are measured");
    }
}
