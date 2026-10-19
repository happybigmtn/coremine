// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {ShortProofs} from "./PrrpMineCollectionCounts.t.sol";

/// @notice Test only: a token that fails every creation for one chosen address, either by
/// refusing it or by using up all the gas it was given, and records the others. It takes the
/// place of the token's code at the token's address, to show what the mine does with a
/// collection item one of whose creations fails; it is not PRRP. What it keeps is stored far from
/// anything the token stores.
contract TokenThatFailsForOneAddress {
    struct Kept {
        address failsFor;
        bool usesAllGas;
        uint256 creations;
        mapping(address to => uint256) created;
    }

    error CreationRefused(address to);

    function failFor(address to, bool usesAllGas) external {
        _kept().failsFor = to;
        _kept().usesAllGas = usesAllGas;
    }

    function mint(address to, uint256 amount) external {
        Kept storage kept = _kept();
        kept.creations += 1;
        if (to == kept.failsFor) {
            if (!kept.usesAllGas) revert CreationRefused(to);
            assembly {
                invalid()
            }
        }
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
        bytes32 place = keccak256("a stand-in token that fails for one address");
        assembly {
            kept.slot := place
        }
    }
}

/// @notice Test only: measures the gas one call uses as a call, without the 21,000 gas and the
/// call data a transaction pays for, and can make the call as another address. What is sent is
/// laid out in memory before the count starts, so that the count holds the call and nothing of
/// this contract's own.
contract FrameGas {
    function used(address as_, address target, uint256 gasGiven, bytes calldata data)
        external
        returns (bool succeeded, uint256 gasUsed)
    {
        bytes memory sent = data;
        if (as_ != address(0)) vm.prank(as_);
        uint256 before = gasleft();
        if (gasGiven == 0) (succeeded,) = target.call(sent);
        else (succeeded,) = target.call{gas: gasGiven}(sent);
        gasUsed = before - gasleft();
    }
}

/// @notice Test only: the mine over a chain layer whose least gas of an item is far below what a
/// proof needs, so that an item can be started with too little. HyperEVM's own layer sets the
/// least gas above the need, and no item of its build can be started that way. Nothing of the
/// mine is changed; only that one answer of the layer is replaced.
contract MineThatStartsAnItemWithTooLittleGas is PrrpMine {
    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function _miningItemMinGas() internal pure override returns (uint256) {
        return 30_000;
    }
}

/// @notice Test only: the mine over a chain layer whose least and most gas of an item are both
/// five million, so large that one sixty-fourth of it is more than the layer's reserve. It shows
/// which of the two bounds on what an item is given is the smaller there. Nothing of the mine is
/// changed; only those two answers of the layer are replaced.
contract MineWhoseItemsNeedFiveMillionGas is PrrpMine {
    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function _miningItemMinGas() internal pure override returns (uint256) {
        return 5_000_000;
    }

    function _miningItemMaxGas() internal pure override returns (uint256) {
        return 5_000_000;
    }
}

/// @notice Test only. What the tests of `proveMany` and `collectMany` share: lists of items made
/// from the short proofs, and the reading of what each item of a call left in the events.
abstract contract ManyItems is ShortProofs {
    bytes32 constant PROOF_SKIPPED = keccak256("ProofSkipped(uint256,address,uint256,bytes4)");
    bytes32 constant COLLECTION_SKIPPED = keccak256("CollectionSkipped(uint256,address,uint256,bytes4)");

    address constant SENDER = address(0x5E4DE2);

    /// One item's outcome in a call: done, or skipped for a reason.
    struct Outcome {
        bool done;
        bool skipped;
        bytes4 reason;
    }

    /// The address a test names as the payee of claim `i`: one for each claim, so that each
    /// creation for a payee is for an address that holds nothing yet.
    function _payeeOf(uint256 i) internal pure returns (address) {
        return address(uint160(0x9A7EE00000 + i));
    }

    /// Record, in the work window of epoch 2, the commitments of the fixture's proofs `from` to
    /// `from + count - 1`, each with `tip` and `payee`, and return the submissions.
    function _commitShort(Short memory short, uint256 from, uint256 count, uint256 tip, address payee)
        internal
        returns (CoreMine.Proof[] memory proofs)
    {
        proofs = new CoreMine.Proof[](count);
        for (uint256 i = 0; i < count; i++) {
            uint256 at = from + i;
            mine.recordCommitment(EPOCH, _commitmentWith(short.fingerprints[at], tip, payee));
            proofs[i] =
                _submission(short.recipients[at], short.results[at], short.one, short.hints[at], tip, payee);
        }
    }

    /// The same with a payee of its own for each claim.
    function _commitShortWithPayees(Short memory short, uint256 count, uint256 tip)
        internal
        returns (CoreMine.Proof[] memory proofs)
    {
        proofs = new CoreMine.Proof[](count);
        for (uint256 i = 0; i < count; i++) {
            mine.recordCommitment(EPOCH, _commitmentWith(short.fingerprints[i], tip, _payeeOf(i)));
            proofs[i] =
                _submission(short.recipients[i], short.results[i], short.one, short.hints[i], tip, _payeeOf(i));
        }
    }

    function _collections(CoreMine.Proof[] memory proofs) internal pure returns (CoreMine.Collection[] memory items) {
        items = new CoreMine.Collection[](proofs.length);
        for (uint256 i = 0; i < proofs.length; i++) {
            items[i] = CoreMine.Collection(proofs[i].number, proofs[i].recipient);
        }
    }

    /// A proof value that is in range and wrong: two. The proof fails at the last check.
    function _two() internal pure returns (bytes memory two) {
        two = new bytes(256);
        two[255] = 0x02;
    }

    /// Send `proveMany` from `SENDER` with `gasGiven` (all of it when zero) and return whether
    /// the call succeeded and what each item left in the events.
    function _proveMany(CoreMine.Proof[] memory proofs, uint256 gasGiven)
        internal
        returns (bool succeeded, Outcome[] memory outcomes)
    {
        MiningVm.Log[] memory logs;
        (succeeded, logs) = _callProveMany(proofs, gasGiven);
        outcomes = new Outcome[](proofs.length);
        if (!succeeded) return (false, outcomes);
        for (uint256 i = 0; i < proofs.length; i++) {
            outcomes[i] = _outcome(logs, CLAIM_VERIFIED, PROOF_SKIPPED, proofs[i].number, proofs[i].recipient, i);
        }
    }

    /// Raw Foundry diagnostics, including events from reverted child frames. These are not a
    /// transaction receipt. Separate the call so the OOG sweep can inspect live state before
    /// any debug-event assertion or snapshot restoration.
    function _callProveMany(CoreMine.Proof[] memory proofs, uint256 gasGiven)
        internal
        returns (bool succeeded, MiningVm.Log[] memory logs)
    {
        bytes memory call_ = abi.encodeCall(CoreMine.proveMany, (proofs));
        miningVm.recordLogs();
        vm.prank(SENDER);
        if (gasGiven == 0) (succeeded,) = address(mine).call(call_);
        else (succeeded,) = address(mine).call{gas: gasGiven}(call_);
        logs = miningVm.getRecordedLogs();
    }

    /// Interpret raw debug evidence against the independently read live claim. A missing claim
    /// must have exactly one parent skip. A single debug success may precede that skip only for
    /// OOG/built-in failure: it is retained in the raw diagnostic, not counted as a committed
    /// success. Exact-one COMMITTED events are checked separately by the local receipt test.
    function _proofDebugOutcome(MiningVm.Log[] memory logs, CoreMine.Proof memory proof, uint256 index, bool verified)
        internal view returns (Outcome memory outcome)
    {
        if (verified) return _outcome(logs, CLAIM_VERIFIED, PROOF_SKIPPED, proof.number, proof.recipient, index);
        uint256 successes;
        uint256 skips;
        for (uint256 i; i < logs.length; ++i) {
            if (logs[i].emitter != address(mine) || logs[i].topics.length < 3) continue;
            if (logs[i].topics[1] != bytes32(proof.number)
                || logs[i].topics[2] != bytes32(uint256(uint160(proof.recipient)))) continue;
            if (logs[i].topics[0] == CLAIM_VERIFIED) ++successes;
            if (logs[i].topics[0] == PROOF_SKIPPED) {
                (uint256 at, bytes4 reason) = abi.decode(logs[i].data, (uint256, bytes4));
                require(at == index, "debug skip names the item's exact index");
                outcome.reason = reason;
                ++skips;
            }
        }
        require(skips == 1 && successes <= 1, "exactly one parent skip, at most one aborted child debug success");
        require(successes == 0 || outcome.reason == bytes4(0) || outcome.reason == CoreMine.BuiltInOperationFailed.selector,
            "a debug success without a claim needs an OOG/built-in failure skip");
        outcome.skipped = true;
    }

    /// The same for `collectMany`.
    function _collectMany(CoreMine.Collection[] memory items, uint256 gasGiven)
        internal
        returns (bool succeeded, Outcome[] memory outcomes)
    {
        bytes memory call_ = abi.encodeCall(CoreMine.collectMany, (items));
        miningVm.recordLogs();
        vm.prank(SENDER);
        if (gasGiven == 0) (succeeded,) = address(mine).call(call_);
        else (succeeded,) = address(mine).call{gas: gasGiven}(call_);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();
        outcomes = new Outcome[](items.length);
        if (!succeeded) return (false, outcomes);
        for (uint256 i = 0; i < items.length; i++) {
            outcomes[i] = _outcome(logs, COLLECTED, COLLECTION_SKIPPED, items[i].number, items[i].recipient, i);
        }
    }

    /// What the mine's events say of item `index`, for that epoch and recipient: exactly one of
    /// the event of an item done and the event of an item skipped with this index. The event of
    /// an item done carries no index; the lists these tests send name each recipient once.
    function _outcome(
        MiningVm.Log[] memory logs,
        bytes32 doneEvent,
        bytes32 skippedEvent,
        uint256 number,
        address recipient,
        uint256 index
    ) private view returns (Outcome memory outcome) {
        uint256 found;
        for (uint256 i = 0; i < logs.length; i++) {
            if (logs[i].emitter != address(mine) || logs[i].topics.length < 3) continue;
            if (logs[i].topics[1] != bytes32(number)) continue;
            if (logs[i].topics[2] != bytes32(uint256(uint160(recipient)))) continue;
            if (logs[i].topics[0] == doneEvent) {
                outcome.done = true;
                found++;
            } else if (logs[i].topics[0] == skippedEvent) {
                (uint256 at, bytes4 reason) = abi.decode(logs[i].data, (uint256, bytes4));
                if (at != index) continue;
                outcome.skipped = true;
                outcome.reason = reason;
                found++;
            }
        }
        require(found == 1, "each item is reported in one event: done, or skipped");
    }

    function _isDone(Outcome memory outcome) internal pure returns (bool) {
        return outcome.done && !outcome.skipped;
    }

    function _isSkippedFor(Outcome memory outcome, bytes4 reason) internal pure returns (bool) {
        return outcome.skipped && !outcome.done && outcome.reason == reason;
    }
}
