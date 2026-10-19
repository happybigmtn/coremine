// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {gasVm} from "./PrrpMineAdvanceGas.t.sol";
import {vectorsVm} from "./PrrpMineCommitments.t.sol";
import {shortProofsVm} from "./PrrpMineCollectionCounts.t.sol";
import {ManyItems, FrameGas} from "./ManyItems.sol";

/// @notice A cheatcode this test needs beyond the others': asking whether a chain's settings
/// file has an entry, to read its list of block kinds to the end. Same cheatcode address.
interface SettingsVm {
    function keyExistsJson(string calldata json, string calldata key) external view returns (bool);
}

SettingsVm constant settingsVm = SettingsVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice The gas record of `proveMany` and `collectMany` (specification annex
/// `token-and-mining.md`, sections 3.8 and 3.9; annex `decentralized-operation.md`, sections 9.2
/// and 9.4): the gas of each at 1, at 8 and at the largest number of items, the gas one item
/// needs at its dearest, the gas it takes to report an item, and how many proofs and collections
/// fit each kind of block of the chain. Run with `-vv` to see the record.
///
/// The chain is the one whose settings file is read here, `perp_services/chains/
/// hyperevm-testnet.json`: its name, its chain number, its kinds of block and their gas limits
/// come from that file and are written nowhere in this test. The four compiled figures (the
/// least and the most gas of an item, the reserve kept back for each item still to report, and
/// the largest number of items) are read from the mine, which reads them from the chain layer
/// of this build. The test holds them against what it measures.
///
/// What is measured is the built contract on the local node, which prices everything as Ethereum
/// does at Cancun, the built-in modular exponentiation included. It is not a measurement taken
/// on HyperEVM, and it says nothing of Elysium, where the built-in operation costs six times as
/// much. The mine has 64 primality rounds, as planned. The proofs are those of
/// `test/fixtures/prrp_many_items_gas_test_proofs_consent_v2.json`, written by the reference model
/// (`scripts/perp_consent_test_proofs.py`): computations of 1,000 squarings on the test
/// modulus, chosen so that both exponents of every proof have all 256 bits. The built-in
/// operation is priced by the size of its numbers, so no proof on a modulus of this size costs
/// more to check, however long its computation. The thousand short proofs of the collection
/// tests would not do: their second exponent is 2^16, and such a proof costs about 81,000 gas
/// less to check than a real one.
///
/// A figure "as a transaction" is a transaction of its own (forge's `isolate` setting, on by
/// default) and includes the 21,000 gas and the call data. A figure "as a call" is the item's
/// own call, which is what the least and the most gas of an item are counted in.
contract PrrpMineManyItemsGasTest is ManyItems {
    event log_named_uint(string key, uint256 val);
    event log_named_string(string key, string val);

    string constant SETTINGS = "../../perp_services/chains/hyperevm-testnet.json";
    string constant PROOFS = "test/fixtures/prrp_many_items_gas_test_proofs_consent_v2.json";
    uint256 constant ROUNDS = 64;
    /// Headroom the compiled figures must have over what is measured: the least gas of an item
    /// a tenth above the dearest item, and the reserve twice what reporting an item takes.
    uint256 constant LEAST_OVER_NEED_PERCENT = 110;
    uint256 constant RESERVE_OVER_REPORT = 2;
    /// The share of the largest kind of block left unused by a call at the largest number of
    /// items, every one of which uses the most gas an item may be given.
    uint256 constant BLOCK_HEADROOM_PERCENT = 10;

    FrameGas frame;
    uint256 limit;
    uint256 least;
    uint256 most;
    uint256 reserve;
    CoreMine.Proof[] proofs;
    CoreMine.Proof dearest;
    /// Whether the fit of a block is measured over proofs or over collections.
    bool collecting;

    function setUp() public {
        _readVectors();
        _build(T, ROUNDS, B, H);
        frame = new FrameGas();
        limit = mine.maxItems();
        (least, most) = mine.itemGas();
        reserve = mine.itemReserveGas();
    }

    function testTheGasOfSeveralItemsIsRecordedWithWhatFitsEachKindOfBlock() public {
        string memory settings = vm.readFile(SETTINGS);
        string memory chain = vm.parseJsonString(settings, ".name");
        emit log_named_string("chain", chain);
        emit log_named_uint("chain number", vm.parseJsonUint(settings, ".chain_id"));
        emit log_named_string("measured on", "the local node, priced as Ethereum at Cancun; 64 primality rounds");
        emit log_named_uint("compiled, from the chain layer: largest number of items", limit);
        emit log_named_uint("compiled, from the chain layer: least gas of an item", least);
        emit log_named_uint("compiled, from the chain layer: most gas of an item", most);
        emit log_named_uint("compiled, from the chain layer: reserve for each item still to report", reserve);
        require(limit > 8, "the record is taken at 1, at 8 and at a largest number above 8");
        require(least != 0 && most >= least && reserve != 0, "the layer sets the three gas figures");

        uint256 startCarried = _prepareTheProofs();
        emit log_named_uint("as a transaction: proveMany with no item, which starts an epoch", startCarried);
        _measureProofs();
        _recordWhatFits(settings, chain, "proofs", startCarried);

        _verifyThemAll();
        _measureCollections();
        collecting = true;
        _recordWhatFits(settings, chain, "collections", startCarried);
    }

    // ------------------------------------------------------------------ proofs

    /// Epoch 2 in its proof window, with a commitment recorded for `limit + 2` proofs, each with
    /// a tip of 20 PRRP for a payee of its own, and for one more proof under a root, at the end
    /// of the longest path the mine takes. Epoch 3 is then started by a call with no item, whose
    /// gas is returned, so that nothing is left to advance.
    function _prepareTheProofs() internal returns (uint256 startCarried) {
        string memory file = vm.readFile(PROOFS);
        _loadTestKeys(file);
        require(vm.parseJsonUint(file, ".mine.T") == T && vm.parseJsonUint(file, ".mine.R") == ROUNDS, "T and R");
        require(vm.parseJsonUint(file, ".mine.chain_id") == 31337, "the fixture's chain");
        require(vm.parseJsonUint(file, ".epoch") == EPOCH, "the fixture's epoch");
        require(vectorsVm.parseJsonBytes32(file, ".seed") == SEED_TWO, "the fixture's seed is the published one");
        require(vm.parseJsonUint(file, ".exponent_bits") == 256, "both exponents of every proof have all 256 bits");
        address[] memory recipients = shortProofsVm.parseJsonAddressArray(file, ".recipients");
        bytes[] memory results = shortProofsVm.parseJsonBytesArray(file, ".y");
        bytes[] memory proofValues = shortProofsVm.parseJsonBytesArray(file, ".pi");
        uint256[] memory hints = shortProofsVm.parseJsonUintArray(file, ".hints");
        bytes32[] memory fingerprints = vectorsVm.parseJsonBytes32Array(file, ".fingerprints");
        uint256 last = limit + 2;
        require(recipients.length > last, "the fixture holds a proof for every item, two more, and the dearest");

        _openTheWorkWindowOfEpochTwo();
        for (uint256 i = 0; i < last; i++) {
            mine.recordCommitment(EPOCH, _commitmentWith(fingerprints[i], 20 ether, _payeeOf(i)));
            proofs.push(_submission(recipients[i], results[i], proofValues[i], hints[i], 20 ether, _payeeOf(i)));
        }
        dearest = _submission(recipients[last], results[last], proofValues[last], hints[last], 20 ether, address(0));
        dearest.underRoot = true;
        dearest.position = (1 << 24) - 1;
        dearest.path = new bytes32[](24);
        // The root this leaf reaches by 24 siblings on its left, by the rule of section 3.5.
        bytes32 node =
            keccak256(abi.encodePacked(bytes1(0x00), _commitmentWith(fingerprints[last], 20 ether, address(0))));
        for (uint256 level = 0; level < 24; level++) {
            dearest.path[level] = keccak256(abi.encode("a sibling", level));
            node = keccak256(abi.encodePacked(bytes1(0x01), dearest.path[level], node));
        }
        dearest.root = node;
        mine.recordRoot(EPOCH, node);

        vm.warp(PROOFS_OPEN);
        // The start of epoch 3 as part of a call with several items: an empty `proveMany`.
        mine.proveMany(new CoreMine.Proof[](0));
        startCarried = gasVm.lastFrameGas().gasTotalUsed;
        require(mine.latestEpoch() == 3, "the empty call started epoch 3");
    }

    function _measureProofs() internal {
        mine.advance();
        uint256 nothing = gasVm.lastFrameGas().gasTotalUsed;
        mine.advance();
        require(
            nothing == gasVm.lastFrameGas().gasTotalUsed && nothing > 21_000,
            "run with forge's isolate setting on: one transaction a call"
        );

        uint256 state = miningVm.snapshotState();
        vm.prank(SENDER);
        mine.prove(proofs[0]);
        uint256 single = gasVm.lastFrameGas().gasTotalUsed;
        miningVm.revertToState(state);
        emit log_named_uint("as a transaction: prove, one proof by itself", single);
        uint256 one = _gasOfMany(1);
        uint256 eight = _gasOfMany(8);
        uint256 full = _gasOfMany(limit);
        emit log_named_uint("as a transaction: proveMany, 1 proof", one);
        emit log_named_uint("as a transaction: proveMany, 8 proofs", eight);
        emit log_named_uint("  for each proof", eight / 8);
        emit log_named_uint("as a transaction: proveMany, the largest number of proofs", full);
        emit log_named_uint("  for each proof", full / limit);
        require(eight / 8 < single, "at 8 a batched proof costs less than a proof sent by itself");

        // The gas one proof needs as an item: the item's own call, made as the mine makes it.
        uint256 direct = _needOf(abi.encodeCall(CoreMine.proveItem, (proofs[0], SENDER)));
        uint256 underRoot = _needOf(abi.encodeCall(CoreMine.proveItem, (dearest, SENDER)));
        emit log_named_uint("as a call: one proof, commitment recorded directly", direct);
        emit log_named_uint("as a call: one proof under a root, 24 siblings, open tip (the dearest proof)", underRoot);
        require(underRoot > direct, "the proof under a root is the dearer");
        require(underRoot * LEAST_OVER_NEED_PERCENT / 100 <= least, "the least gas of an item covers the dearest proof");

        // What it takes to report an item and read the next: eight of the dearest proofs, sent
        // with so little gas that none is started, less the same call with no item.
        CoreMine.Proof[] memory eightDearest = new CoreMine.Proof[](8);
        for (uint256 i = 0; i < 8; i++) {
            eightDearest[i] = dearest;
        }
        uint256 gasGiven = 8 * reserve + least / 2;
        (bool succeeded, uint256 reported) =
            frame.used(address(0), address(mine), gasGiven, abi.encodeCall(CoreMine.proveMany, (eightDearest)));
        require(succeeded && mine.epoch(EPOCH).count == 0, "none was started, and the call did not fail");
        (, uint256 empty) =
            frame.used(address(0), address(mine), gasGiven, abi.encodeCall(CoreMine.proveMany, (new CoreMine.Proof[](0))));
        uint256 report = (reported - empty) / 8;
        emit log_named_uint("as a call: reporting one proof as not started and reading the next", report);
        require(report * RESERVE_OVER_REPORT <= reserve, "the reserve covers reporting an item twice over");
    }

    /// The gas of a `proveMany` of the first `count` proofs, or of a `collectMany` of the first
    /// `count` collections, as a transaction; the node is put back as it was.
    function _gasOfMany(uint256 count) internal returns (uint256 used) {
        if (count == 0) return 0;
        CoreMine.Proof[] memory list = new CoreMine.Proof[](count);
        for (uint256 i = 0; i < count; i++) {
            list[i] = proofs[i];
        }
        uint256 state = miningVm.snapshotState();
        uint256 before = collecting ? token.totalSupply() : mine.epoch(EPOCH).count;
        vm.prank(SENDER);
        if (collecting) mine.collectMany(_collections(list));
        else mine.proveMany(list);
        used = gasVm.lastFrameGas().gasTotalUsed;
        if (collecting) require(token.totalSupply() - before == count * _reward(), "every collection was paid");
        else require(mine.epoch(EPOCH).count - before == count, "every proof was verified");
        miningVm.revertToState(state);
    }

    /// The gas of one item's own call, made as the mine; the node is put back as it was.
    function _needOf(bytes memory item) internal returns (uint256 need) {
        uint256 state = miningVm.snapshotState();
        bool succeeded;
        (succeeded, need) = frame.used(address(mine), address(mine), 0, item);
        require(succeeded, "the item succeeds");
        miningVm.revertToState(state);
    }

    // ------------------------------------------------------------------ collections

    function _verifyThemAll() internal {
        CoreMine.Proof[] memory list = new CoreMine.Proof[](limit);
        for (uint256 i = 0; i < limit; i++) {
            list[i] = proofs[i];
        }
        vm.startPrank(SENDER);
        mine.proveMany(list);
        mine.prove(proofs[limit]);
        mine.prove(proofs[limit + 1]);
        vm.stopPrank();
        require(mine.epoch(EPOCH).count == limit + 2, "every proof is verified");
        vm.warp(PROOFS_CLOSED);
        mine.advance();
    }

    /// The reward of each of the `limit + 2` claims of epoch 2.
    function _reward() internal view returns (uint256) {
        return B / (limit + 2);
    }

    function _measureCollections() internal {
        require(_reward() > 20 ether, "each collection creates twice: for the recipient and for the payee");
        collecting = true;
        uint256 state = miningVm.snapshotState();
        vm.prank(SENDER);
        mine.collect(EPOCH, proofs[0].recipient);
        uint256 single = gasVm.lastFrameGas().gasTotalUsed;
        miningVm.revertToState(state);
        emit log_named_uint("as a transaction: collect, one reward by itself, two creations", single);
        uint256 one = _gasOfMany(1);
        uint256 eight = _gasOfMany(8);
        uint256 full = _gasOfMany(limit);
        emit log_named_uint("as a transaction: collectMany, 1 collection", one);
        emit log_named_uint("as a transaction: collectMany, 8 collections", eight);
        emit log_named_uint("  for each collection", eight / 8);
        emit log_named_uint("as a transaction: collectMany, the largest number of collections", full);
        emit log_named_uint("  for each collection", full / limit);
        collecting = false;

        // The dearest collection is the first the token ever serves: nothing has been created.
        require(token.totalSupply() == 0, "nothing has been created yet");
        uint256 need = _needOf(abi.encodeCall(CoreMine.collectItem, (EPOCH, proofs[0].recipient, SENDER)));
        emit log_named_uint("as a call: one collection, two creations, the first the token serves (the dearest)", need);
        require(need * LEAST_OVER_NEED_PERCENT / 100 <= least, "the least gas of an item covers the dearest collection");
    }

    // ------------------------------------------------------------------ what fits a block

    /// For each kind of block in the chain's settings file: how many items fit it sent one a
    /// transaction, and how many sent in calls of several, found by sending them. A call of
    /// several fits what is left of a block when, sent with that much gas as its limit, every
    /// one of its items is done: the limit must leave the last item the least gas of an item,
    /// which is more than the call then uses. Then the bound the largest number of items is
    /// chosen under: a call at that number, every item of which uses the most gas an item may be
    /// given, with a start of an epoch carried, fits the largest kind of block with a tenth of
    /// it to spare.
    function _recordWhatFits(string memory settings, string memory chain, string memory what, uint256 startCarried)
        internal
    {
        (string[] memory names, uint256[] memory limits) = _blockKinds(settings);

        uint256 state = miningVm.snapshotState();
        vm.prank(SENDER);
        if (collecting) mine.collect(EPOCH, proofs[0].recipient);
        else mine.prove(proofs[0]);
        uint256 single = gasVm.lastFrameGas().gasTotalUsed;
        miningVm.revertToState(state);
        uint256 full = _gasOfMany(limit);

        uint256 largest;
        for (uint256 k = 0; k < names.length; k++) {
            if (limits[k] > largest) largest = limits[k];
            string memory kind = string.concat(chain, ", block kind `", names[k], "`: ");
            emit log_named_uint(string.concat(kind, "gas limit, from the settings file"), limits[k]);
            emit log_named_uint(string.concat(kind, what, " that fit, one a transaction"), limits[k] / single);
            uint256 calls;
            uint256 left = limits[k];
            while (_everyItemIsDoneWithin(limit, left)) {
                left -= full;
                calls++;
            }
            uint256 rest = _mostThatFit(left);
            emit log_named_uint(string.concat(kind, what, " that fit, in calls of several"), calls * limit + rest);
            emit log_named_uint(string.concat(kind, "  of which in the last call"), rest);
            emit log_named_uint(string.concat(kind, "  the largest single call that fits, in ", what), calls == 0 ? rest : limit);
        }

        // Call data is priced at its dearest, 16 gas a byte.
        uint256 callData = 16 * abi.encode(dearest).length;
        uint256 bound = startCarried + limit * (most + reserve + callData);
        emit log_named_uint(string.concat(chain, ": gas limit of the largest kind of block"), largest);
        emit log_named_uint("a call at the largest number, every item using the most gas of an item, at most", bound);
        require(full <= largest, "a call at the largest number of items fits the largest kind of block");
        require(
            bound <= largest * (100 - BLOCK_HEADROOM_PERCENT) / 100,
            "and still fits, with headroom, when every item uses the most gas an item may be given"
        );
    }

    /// The kinds of block the settings file lists, each with its gas limit, however many there
    /// are.
    function _blockKinds(string memory settings) internal view returns (string[] memory names, uint256[] memory limits) {
        uint256 count;
        while (settingsVm.keyExistsJson(settings, _at("block_kinds", count, ".name"))) count++;
        require(count != 0, "the settings file lists at least one kind of block");
        names = new string[](count);
        limits = new uint256[](count);
        for (uint256 k = 0; k < count; k++) {
            names[k] = vm.parseJsonString(settings, _at("block_kinds", k, ".name"));
            limits[k] = vm.parseJsonUint(settings, _at("block_kinds", k, ".gas_limit"));
        }
    }

    /// The largest number of items, up to the limit, whose one call has every item done when it
    /// is sent with `gasLimit` as the gas limit of its transaction.
    function _mostThatFit(uint256 gasLimit) internal returns (uint256 fits) {
        uint256 above = limit + 1;
        while (above - fits > 1) {
            uint256 middle = (fits + above) / 2;
            if (_everyItemIsDoneWithin(middle, gasLimit)) fits = middle;
            else above = middle;
        }
    }

    /// Whether a call of the first `count` items, sent as a transaction with this gas limit,
    /// succeeds with every item done; the node is put back as it was.
    function _everyItemIsDoneWithin(uint256 count, uint256 gasLimit) internal returns (bool done) {
        CoreMine.Proof[] memory list = new CoreMine.Proof[](count);
        for (uint256 i = 0; i < count; i++) {
            list[i] = proofs[i];
        }
        bytes memory call_ = collecting
            ? abi.encodeCall(CoreMine.collectMany, (_collections(list)))
            : abi.encodeCall(CoreMine.proveMany, (list));
        uint256 state = miningVm.snapshotState();
        uint256 before = collecting ? token.totalSupply() : mine.epoch(EPOCH).count;
        vm.prank(SENDER);
        (bool succeeded,) = address(mine).call{gas: gasLimit}(call_);
        uint256 change = (collecting ? token.totalSupply() : mine.epoch(EPOCH).count) - before;
        done = succeeded && change == count * (collecting ? _reward() : 1);
        miningVm.revertToState(state);
    }

    // ------------------------------------------------------------------ the least gas, held

    /// Three proofs of full size, the dearest last, sent with every amount of gas from well
    /// above their need down to where none can start. On this build's chain layer the least gas
    /// of an item is above the dearest proof's need, so a proof is either verified or reported
    /// as not started: none is ever started with too little and left to run out, and the call
    /// never fails. (A later proof can be started where an earlier one was not: less is kept
    /// back once fewer items are still to report.)
    function testOnThisChainLayerNoProofIsStartedWithTooLittleGasAtAnyGasForTheCall() public {
        _prepareTheProofs();
        CoreMine.Proof[] memory list = new CoreMine.Proof[](3);
        list[0] = proofs[0];
        list[1] = proofs[1];
        list[2] = dearest;
        uint256 enoughToReport = 3 * reserve + 300_000;
        uint256[4] memory seen;
        for (uint256 gasGiven = 3 * most + enoughToReport; gasGiven >= enoughToReport; gasGiven -= 3_000) {
            uint256 state = miningVm.snapshotState();
            (bool succeeded, Outcome[] memory outcomes) = _proveMany(list, gasGiven);
            require(succeeded, "the call does not fail");
            uint256 verified;
            for (uint256 i = 0; i < 3; i++) {
                if (_isDone(outcomes[i])) {
                    require(_verified(list[i].recipient), "a proof reported as verified has its claim");
                    verified++;
                } else {
                    require(
                        _isSkippedFor(outcomes[i], CoreMine.ItemGasBelowMinimum.selector),
                        "a proof that is not verified was not started: none ran out of gas"
                    );
                    require(!_verified(list[i].recipient), "and left no claim");
                }
            }
            require(mine.epoch(EPOCH).count == verified, "the count is the number verified");
            seen[verified]++;
            miningVm.revertToState(state);
        }
        require(seen[0] != 0 && seen[1] != 0 && seen[2] != 0 && seen[3] != 0, "from all three verified down to none");
    }
}
