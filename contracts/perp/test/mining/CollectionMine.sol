// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {ProofVectors} from "./ProofVectors.sol";

/// @notice Cheatcodes the collection tests need beyond those the proof tests declare: writing a
/// storage slot. Same cheatcode address.
interface CollectionVm {
    function store(address target, bytes32 slot, bytes32 value) external;
}

CollectionVm constant collectionVm = CollectionVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Test only: a token that refuses one chosen creation and counts the others. It takes
/// the place of the token's code at the token's address for the length of one collection, to
/// show what the mine does when a creation fails; it is not PRRP. What it keeps is stored far
/// from anything the token stores, so that putting the token's code back finds the token as it
/// was.
contract TokenThatRefusesOneCreation {
    struct Kept {
        uint256 refused;
        uint256 creations;
        mapping(address to => uint256) created;
    }

    error CreationRefused(uint256 which);

    /// Refuse the creation with this number, counted from 1 over the creations asked for.
    function refuse(uint256 which) external {
        _kept().refused = which;
    }

    function mint(address to, uint256 amount) external {
        Kept storage kept = _kept();
        kept.creations += 1;
        if (kept.creations == kept.refused) revert CreationRefused(kept.creations);
        kept.created[to] += amount;
    }

    /// How many creations were asked for and stand.
    function creations() external view returns (uint256) {
        return _kept().creations;
    }

    function created(address to) external view returns (uint256) {
        return _kept().created[to];
    }

    function _kept() private pure returns (Kept storage kept) {
        bytes32 place = keccak256("a stand-in token that refuses one creation");
        assembly {
            kept.slot := place
        }
    }
}

/// @notice Test only. What the collection tests share: the mine built at the address the
/// published vectors use, by running its constructor there, so that the token the constructor
/// creates names that address as its creator; and the reads of what a collection left behind.
///
/// The proof tests place the mine with `vm.etch` of another deployment's code. That copies the
/// token's address with the code, and the token at that address names the other deployment, so
/// nothing could be collected there. Here the creation code itself is put at the address and
/// run, and what it returns becomes the code: the constructor runs with the vectors' address as
/// its own, exactly as in a deployment that happened to land there.
abstract contract CollectionMine is ProofVectors {
    bytes32 constant COLLECTED = keccak256("Collected(uint256,address,uint256,uint256,address,address)");
    bytes32 constant NO_AIRDROP = bytes32(0);

    PrrpToken token;

    /// The mine with the proof tests' values and this first-era budget and era length, built at
    /// the vectors' address with its token.
    function _build(uint256 squarings, uint256 rounds, uint256 firstBudget, uint256 eraLength) internal {
        _buildFrom(
            abi.encodePacked(
                type(PrrpMine).creationCode,
                abi.encode(modulus, squarings, W, P, firstBudget, eraLength, rounds, T0, NO_AIRDROP)
            )
        );
    }

    /// Run a creation program at the vectors' address and keep what it returns as the code.
    function _buildFrom(bytes memory creation) internal {
        vm.etch(VECTOR_MINE, creation);
        (bool built, bytes memory code) = VECTOR_MINE.call("");
        require(built && code.length != 0, "the constructor ran at the vectors' address");
        vm.etch(VECTOR_MINE, code);
        mine = PrrpMine(VECTOR_MINE);
        token = PrrpToken(address(mine.token()));
    }

    /// Send a collection and return the selector of its refusal; zero when it is not refused.
    function _collectionRefusal(uint256 number, address recipient) internal returns (bytes4 selector) {
        (bool paid, bytes memory reply) = address(mine).call(abi.encodeCall(CoreMine.collect, (number, recipient)));
        if (paid) return bytes4(0);
        require(reply.length >= 4, "a refusal names its reason");
        return bytes4(reply);
    }

    /// Epoch 1 as the vectors record it, then epoch 2 started and seeded with the published seed,
    /// with the mine first put at `seededBefore` seeded epochs, so that epoch 2 takes the place
    /// after them and stores that place's budget. The count is written into the mine as the era
    /// tests write it: into the slot the mine reads for `seededCount()`, found by watching that
    /// read. The seed does not depend on the count.
    function _openTheWorkWindowOfEpochTwoAfter(uint256 seededBefore) internal {
        _startAndFixSeed(HASH_ONE);
        mine.recordCommitment(1, VALUE_A);
        mine.recordRoot(1, VALUE_B);
        mine.recordRoot(1, VALUE_A);
        vm.warp(T0 + W);
        miningVm.record();
        mine.seededCount();
        (bytes32[] memory read,) = miningVm.accesses(address(mine));
        require(read.length == 1, "the count is one storage slot");
        collectionVm.store(address(mine), read[0], bytes32(seededBefore));
        require(mine.seededCount() == seededBefore, "the mine reads the count written");
        _startAndFixSeed(HASH_TWO);
        require(mine.epoch(EPOCH).seed == SEED_TWO, "epoch 2 has the published seed");
    }

    /// Record the commitment of the published submission `index` directly and return the
    /// submission as one for a direct commitment. The commitments the file places under a root
    /// stand as well by themselves.
    function _commit(uint256 index) internal returns (CoreMine.Proof memory proof) {
        mine.recordCommitment(EPOCH, _commitment(index));
        proof = _published(index);
        proof.underRoot = false;
    }

    /// Row `index` of `rewards` in `tip-vectors.json`, which must be the row with this name, for
    /// this budget, count and tip: the reward, the amount to the recipient and the amount to the
    /// payee.
    function _row(uint256 index, string memory name, uint256 budget, uint256 count, uint256 tip)
        internal
        view
        returns (uint256 reward, uint256 toRecipient, uint256 toPayee)
    {
        require(
            keccak256(bytes(vm.parseJsonString(tips, _at("rewards", index, ".name")))) == keccak256(bytes(name)),
            string.concat("the published row ", name)
        );
        require(vm.parseJsonUint(tips, _at("rewards", index, ".budget")) == budget, "the row's budget");
        require(vm.parseJsonUint(tips, _at("rewards", index, ".count")) == count, "the row's count");
        require(vm.parseJsonUint(tips, _at("rewards", index, ".tip")) == tip, "the row's tip");
        reward = vm.parseJsonUint(tips, _at("rewards", index, ".reward"));
        toRecipient = vm.parseJsonUint(tips, _at("rewards", index, ".to_recipient"));
        toPayee = vm.parseJsonUint(tips, _at("rewards", index, ".to_payee"));
    }

    function _stateOfClaim(uint256 number, address recipient) internal view returns (CoreMine.ClaimState state) {
        (state,,) = mine.claim(number, recipient);
    }

    /// The one `Collected` among the events recorded since `recordLogs`. Returns the number of
    /// events the token emitted in that time: one for each creation.
    function _collectedWas(
        uint256 number,
        address recipient,
        uint256 toRecipient,
        uint256 tipPaid,
        address paidTo,
        address caller
    ) internal returns (uint256 creations) {
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        uint256 found;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].emitter == address(token)) creations++;
            if (logs[i].topics[0] != COLLECTED) continue;
            found++;
            require(logs[i].emitter == address(mine) && logs[i].topics.length == 4, "the mine's event");
            require(logs[i].topics[1] == bytes32(number), "Collected names the epoch");
            require(logs[i].topics[2] == bytes32(uint256(uint160(recipient))), "the recipient");
            require(logs[i].topics[3] == bytes32(uint256(uint160(paidTo))), "the address paid");
            require(
                keccak256(logs[i].data) == keccak256(abi.encode(toRecipient, tipPaid, caller)),
                "the amount to the recipient, the tip paid and the caller"
            );
        }
        require(found == 1, "Collected is emitted once");
    }
}
