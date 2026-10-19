// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {vectorsVm, MineWithALeavesLimit} from "./PrrpMineCommitments.t.sol";

/// @notice Cheatcodes the proof tests need beyond `test/Vm.sol`, `MiningVm.sol` and the vector
/// reads of `PrrpMineCommitments.t.sol`: reading an address out of the published vectors, reading
/// a storage slot, and copying one contract's storage to another address. Same cheatcode address.
interface ProofVm {
    function parseJsonAddress(string calldata json, string calldata key) external pure returns (address);
    function load(address target, bytes32 slot) external view returns (bytes32 data);
    function copyStorage(address from, address to) external;
    function parseJsonAddressArray(string calldata json, string calldata key) external pure returns (address[] memory);
    function parseJsonUintArray(string calldata json, string calldata key) external pure returns (uint256[] memory);
    function parseJsonBool(string calldata json, string calldata key) external pure returns (bool);
    function addr(uint256 testKey) external pure returns (address);
    function sign(uint256 testKey, bytes32 digest) external pure returns (uint8 v, bytes32 r, bytes32 s);
}

ProofVm constant proofVm = ProofVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Test only: the mine with one more read, the test value of a primality round, which
/// the mine itself keeps internal. Nothing of the mine is changed.
contract MineThatShowsItsTestValues is MineWithALeavesLimit {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithALeavesLimit(modulus_, values) {}

    function testValueOf(uint256 candidate, uint256 round) external pure returns (uint256) {
        return _testValue(candidate, round);
    }
}

/// @notice Test only. What the proof tests share: the mine placed at the address the published
/// vectors use, brought to the work window of epoch 2 with the published seed, and the published
/// submissions read where they are published.
///
/// Every result, proof value, hint, tip, payee, commitment, root and path comes from
/// `docs/specs/perp-mining-vectors/`: `tip-vectors.json`, and `vectors.json`, which was written
/// when the recorded value was the bare work fingerprint. Where a test needs a value the files do
/// not hold, it is a constant computed with the reference model `perp_reference.mining`, and the
/// comment beside it names the call. The reason a published refusal is refused for is the one
/// the file gives. No expected value is computed here the way the mine computes it.
///
/// The modulus is the test modulus, whose factors are published. Nothing here says anything
/// about the real modulus or about the setup assumption.
abstract contract ProofVectors {
    address constant VECTOR_MINE = 0xA1A2A3a4A5A6A7A8a9aAabaCAdaEaFB0B1b2B3B4;

    uint256 constant T = 1000;
    uint256 constant W = 1000;
    uint256 constant P = 1000;
    // tip-vectors.json, mine.B: the first-era budget, which is the largest tip.
    uint256 constant B = 41_666_666666666666666666;
    uint256 constant H = 3;
    // vectors.json, accepted[*].mine.R
    uint256 constant R = 64;
    uint256 constant T0 = 1_000_000;
    uint256 constant FIRST_BLOCK = 500;
    uint256 constant EPOCH = 2;
    /// The first second of the proof window of epoch 2, and the first second after it.
    uint256 constant PROOFS_OPEN = T0 + 2 * W;
    uint256 constant PROOFS_CLOSED = T0 + 2 * W + P;

    // vectors.json, epochs[0] and epochs[1]: the starting-block hashes, the two arbitrary values
    // recorded in epoch 1, and the seed of epoch 2 that follows from them.
    bytes32 constant HASH_ONE = 0x773a9888ae2b0be2587f518d84d6db6e0802fbed0d75341f640f303fce3572a3;
    bytes32 constant HASH_TWO = 0xfec2577a35c34f831916468a8b60f8b688d5777a4b25832297cc9481c6515aa1;
    bytes32 constant VALUE_A = 0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa;
    bytes32 constant VALUE_B = 0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb;
    bytes32 constant SEED_TWO = 0xb43772a057a9247ef135eaffa090420e481f5dbe641ddb973ab80ae93b9d7c44;

    // tip-vectors.json, proofs, by index.
    uint256 constant NO_TIP = 0;
    uint256 constant TIP_WITH_PAYEE = 1;
    uint256 constant TIP_FOR_WHOEVER_SUBMITS = 2;
    uint256 constant TIP_OF_B = 3;
    uint256 constant TIP_OF_B_PLUS_1 = 4;
    uint256 constant UNDER_LEAVES_OF_3 = 5;
    uint256 constant UNDER_LEAVES_OF_5 = 6;
    uint256 constant UNDER_LEAVES_OF_8 = 7;
    uint256 constant ANOTHER_PAYEE = 8;
    uint256 constant ANOTHER_TIP = 9;
    uint256 constant FINGERPRINT_WITHOUT_TERMS = 10;
    uint256 constant AT_THE_PADDED_POSITION = 11;

    // reference model, `commitment(w, 0, zero address)` for the work fingerprint `w` that
    // vectors.json publishes as `commitment.c` of `proof-above-half` (and of `hint-above-255`,
    // the same recipient and result).
    bytes32 constant C_ABOVE_HALF = 0xef12cc95d7287d3ac5ce5d530154bd49e7363a3c8e8a7771e5f13b9f5c833465;
    // vectors.json, accepted, by index.
    uint256 constant FIRST_PROOF_ABOVE_HALF = 1;

    address constant RELAYER = address(0x4E1A7E4);
    address constant STRANGER = address(0xB0B);

    bytes32 constant CLAIM_VERIFIED = keccak256("ClaimVerified(uint256,address,uint256,address,address)");

    PrrpMine mine;
    bytes modulus;
    string tips;
    string first;
    mapping(address recipient => uint256 publicTestKey) private _recipientKeys;

    function _loadTestKeys(string memory file) internal {
        address[] memory recipients = proofVm.parseJsonAddressArray(file, ".test_key_recipients");
        uint256[] memory keys = proofVm.parseJsonUintArray(file, ".test_key_numbers");
        require(recipients.length == keys.length && keys.length != 0, "one public test key per recipient");
        if (_recipientKeys[recipients[0]] != 0) return;
        for (uint256 i; i < keys.length; ++i) {
            require(proofVm.addr(keys[i]) == recipients[i], "the test key belongs to this recipient");
            _recipientKeys[recipients[i]] = keys[i];
        }
    }

    function _authorize(CoreMine.Proof memory proof) internal view {
        uint256 key = _recipientKeys[proof.recipient];
        if (proof.tip == 0 || key == 0) return;
        // No call to the mine here: preparing an argument must not consume a one-shot prank
        // meant for the actual proof submission. These bytes are the section 3.6 encoding.
        bytes32 digest = keccak256(abi.encodePacked("\x19Ethereum Signed Message:\n32",
            keccak256(abi.encodePacked("PRRP-mine-tip", block.chainid, address(mine),
                proof.number, proof.tip, proof.payee))));
        (uint8 v, bytes32 r, bytes32 s) = proofVm.sign(key, digest);
        proof.tipAuthorization = abi.encodePacked(r, s, v);
    }

    function _readVectors() internal {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        tips = vm.readFile("test/fixtures/prrp_tip_test_proofs_consent_v2.json");
        _loadTestKeys(tips);
        first = vm.readFile("../../docs/specs/perp-mining-vectors/vectors.json");
        vm.roll(FIRST_BLOCK);
        vm.warp(T0);
    }

    /// The mine with `squarings` and `rounds`, at the vectors' address.
    function _place(uint256 squarings, uint256 rounds) internal {
        vm.etch(VECTOR_MINE, address(new MineWithALeavesLimit(modulus, [squarings, W, P, B, H, rounds, T0])).code);
        mine = PrrpMine(VECTOR_MINE);
    }

    /// Epoch 1 as the vectors record it, then epoch 2 started and seeded: its work window is open
    /// and its seed is the published one.
    function _openTheWorkWindowOfEpochTwo() internal {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordRoot(1, VALUE_A);
        vm.warp(T0 + W);
        _startAndFixSeed(HASH_TWO);
        require(mine.epoch(EPOCH).seed == SEED_TWO, "epoch 2 has the published seed");
    }

    function _startAndFixSeed(bytes32 startingBlockHash) internal returns (uint256 number) {
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts the next epoch");
        number = mine.latestEpoch();
        miningVm.setBlockhash(miningVm.getBlockNumber(), startingBlockHash);
        vm.roll(miningVm.getBlockNumber() + 1);
        require(mine.advance() == CoreMine.Step.FixSeed, "advance fixes the waiting seed");
    }

    // ------------------------------------------------------------------ the published submissions

    function _at(string memory list, uint256 index, string memory rest) internal pure returns (string memory) {
        return string.concat(".", list, "[", vectorsVm.toString(index), "]", rest);
    }

    /// Entry `index` of `proofs` in `tip-vectors.json` as a submission for epoch 2, with its tip,
    /// its payee and its membership.
    function _published(uint256 index) internal view returns (CoreMine.Proof memory proof) {
        proof.number = EPOCH;
        proof.recipient = proofVm.parseJsonAddress(tips, _at("proofs", index, ".recipient"));
        proof.result = vm.parseJsonBytes(tips, _at("proofs", index, ".y"));
        proof.proofValue = vm.parseJsonBytes(tips, _at("proofs", index, ".pi"));
        proof.hint = uint16(vm.parseJsonUint(tips, _at("proofs", index, ".hint")));
        proof.tip = vm.parseJsonUint(tips, _at("proofs", index, ".tip"));
        proof.payee = proofVm.parseJsonAddress(tips, _at("proofs", index, ".payee"));
        _readMembership(proof, tips, _at("proofs", index, ".membership"));
        _authorize(proof);
    }

    /// The commitment the published submission `index` names: the one made from its work
    /// fingerprint, its tip and its payee.
    function _commitment(uint256 index) internal view returns (bytes32) {
        return vectorsVm.parseJsonBytes32(tips, _at("proofs", index, ".commitment.c"));
    }

    /// Entry `index` of `accepted` in `vectors.json` as a submission for epoch 2. That file names
    /// no tip and no payee: the submission has a tip of zero and the zero address. Its membership
    /// is the file's, which is over work fingerprints.
    function _firstAccepted(uint256 index) internal view returns (CoreMine.Proof memory proof) {
        proof.number = EPOCH;
        proof.recipient = proofVm.parseJsonAddress(first, _at("accepted", index, ".recipient"));
        proof.result = vm.parseJsonBytes(first, _at("accepted", index, ".result.y"));
        proof.proofValue = vm.parseJsonBytes(first, _at("accepted", index, ".proof.pi"));
        proof.hint = uint16(vm.parseJsonUint(first, _at("accepted", index, ".prime.hint")));
        _readMembership(proof, first, _at("accepted", index, ".membership"));
    }

    function _readMembership(CoreMine.Proof memory proof, string memory file, string memory at) private pure {
        string memory kind = vm.parseJsonString(file, string.concat(at, ".kind"));
        if (keccak256(bytes(kind)) != keccak256("root")) return;
        proof.underRoot = true;
        proof.root = vectorsVm.parseJsonBytes32(file, string.concat(at, ".root"));
        proof.position = vm.parseJsonUint(file, string.concat(at, ".position"));
        proof.path = vectorsVm.parseJsonBytes32Array(file, string.concat(at, ".path"));
    }

    /// Entry `index` of `refused` in `vectors.json`, sent with a tip of zero and the zero address:
    /// it is refused for the reason the file gives, with nothing recorded. Returns that reason
    /// as the mine's refusal.
    function _firstRefused(uint256 index) internal returns (bytes4 reason) {
        CoreMine.Proof memory proof;
        proof.number = EPOCH;
        proof.recipient = proofVm.parseJsonAddress(first, _at("refused", index, ".recipient"));
        proof.result = vm.parseJsonBytes(first, _at("refused", index, ".y"));
        proof.proofValue = vm.parseJsonBytes(first, _at("refused", index, ".pi"));
        proof.hint = uint16(vm.parseJsonUint(first, _at("refused", index, ".hint")));
        reason = _refusalNamed(vm.parseJsonString(first, _at("refused", index, ".refused")));
        _refusedWithNothingRecorded(proof, reason, vm.parseJsonString(first, _at("refused", index, ".name")));
    }

    /// The mine's refusal for a reason as the reference model names it.
    function _refusalNamed(string memory name) internal pure returns (bytes4) {
        bytes32 reason = keccak256(bytes(name));
        if (reason == keccak256("tip_above_maximum")) return CoreMine.TipAboveMaximum.selector;
        if (reason == keccak256("result_length")) return CoreMine.ResultNot256Bytes.selector;
        if (reason == keccak256("proof_length")) return CoreMine.ProofValueNot256Bytes.selector;
        if (reason == keccak256("result_out_of_range")) return CoreMine.ResultOutOfRange.selector;
        if (reason == keccak256("proof_out_of_range")) return CoreMine.ProofValueOutOfRange.selector;
        if (reason == keccak256("commitment_not_recorded")) return CoreMine.CommitmentMissing.selector;
        if (reason == keccak256("root_not_recorded")) return CoreMine.CommitmentMissing.selector;
        if (reason == keccak256("path_does_not_reach_root")) return CoreMine.CommitmentMissing.selector;
        if (reason == keccak256("candidate_not_prime")) return CoreMine.CandidateNotPrime.selector;
        if (reason == keccak256("equation_not_satisfied")) return CoreMine.ProofEquationNotSatisfied.selector;
        revert(string.concat("a reason this test does not know: ", name));
    }

    // ------------------------------------------------------------------ what a proof left behind

    function _verified(address recipient) internal view returns (bool) {
        (CoreMine.ClaimState state,,) = mine.claim(EPOCH, recipient);
        return state == CoreMine.ClaimState.Verified;
    }

    /// Send `proof` and return the selector of its refusal; zero when it is not refused.
    function _refusal(CoreMine.Proof memory proof) internal returns (bytes4 selector) {
        (bool accepted, bytes memory reply) = address(mine).call(abi.encodeCall(CoreMine.prove, (proof)));
        if (accepted) return bytes4(0);
        require(reply.length >= 4, "a refusal names its reason");
        return bytes4(reply);
    }

    /// `proof` is refused for `reason`, and nothing is recorded: no claim, no count, no epoch.
    function _refusedWithNothingRecorded(CoreMine.Proof memory proof, bytes4 reason, string memory label) internal {
        uint256 count = mine.epoch(proof.number).count;
        uint256 latest = mine.latestEpoch();
        require(_refusal(proof) == reason, label);
        (CoreMine.ClaimState state, uint256 tip, address paidTo) = mine.claim(proof.number, proof.recipient);
        require(state == CoreMine.ClaimState.None && tip == 0 && paidTo == address(0), "no claim is recorded");
        require(mine.epoch(proof.number).count == count, "the count of verified claims is unchanged");
        require(mine.latestEpoch() == latest, "and the refused call left no epoch behind");
    }

    /// The one `ClaimVerified` among the events recorded since `recordLogs`: for epoch 2, with
    /// this recipient, tip, address to pay and submitter.
    function _claimVerifiedWas(address recipient, uint256 tip, address paidTo, address submitter) internal {
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        uint256 found;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].topics[0] != CLAIM_VERIFIED) continue;
            found++;
            require(logs[i].emitter == address(mine) && logs[i].topics.length == 4, "the mine's event");
            require(logs[i].topics[1] == bytes32(EPOCH), "ClaimVerified names the epoch");
            require(logs[i].topics[2] == bytes32(uint256(uint160(recipient))), "the recipient");
            require(logs[i].topics[3] == bytes32(uint256(uint160(paidTo))), "the address to pay");
            require(keccak256(logs[i].data) == keccak256(abi.encode(tip, submitter)), "the tip and the submitter");
        }
        require(found == 1, "ClaimVerified is emitted once");
    }
}
