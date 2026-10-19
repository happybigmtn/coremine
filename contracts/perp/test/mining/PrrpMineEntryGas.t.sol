// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {gasVm} from "./PrrpMineAdvanceGas.t.sol";
import {vectorsVm} from "./PrrpMineCommitments.t.sol";
import {shortProofsVm} from "./PrrpMineCollectionCounts.t.sol";
import {settingsVm} from "./PrrpMineManyItemsGas.t.sol";
import {MineEntry} from "./MineEntry.sol";

/// @notice Test only: the mine over a chain layer that takes fifty collections in one `mine`,
/// more than any kind of block measured here has room for, so that a test can find how many
/// fit. Nothing of the mine is changed; only that one answer of the layer is replaced.
contract MineThatTakesFiftyCollections is PrrpMine {
    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function _mineMaxCollections() internal pure override returns (uint256) {
        return 50;
    }
}

/// @notice The gas record of `mine` (specification annex `token-and-mining.md`, sections 3.8 and
/// 3.9; annex `decentralized-operation.md`, sections 9.1 and 9.4): the worst-case gas of each
/// composition, a proof alone, with a start of an epoch, with a seed fix, with a commitment and
/// with collections that each create PRRP twice, and the largest number of collections the
/// chain layer compiles in, held against what fits an ordinary block. Run with `-vv` to see the
/// record.
///
/// The chain is the one whose settings file is read here, `perp_services/chains/
/// hyperevm-testnet.json`: its name, its chain number, its kinds of block and their gas limits
/// come from that file and are written nowhere in this test. An ordinary block is taken to be
/// the smallest kind of block the file lists, so that a call which fits it fits every kind.
///
/// What is measured is the built contract on the local node, which prices everything as Ethereum
/// does at Cancun, the built-in modular exponentiation included. It is not a measurement taken
/// on HyperEVM, and it says nothing of Elysium. The mine has 64 primality rounds, as planned.
/// The proofs are of full size: computations of 1,000 squarings on the test modulus, both
/// exponents of every proof with all 256 bits (`test/fixtures/
/// prrp_many_items_gas_test_proofs_consent_v2.json` for the fifty claims of epoch 2, `test/fixtures/
/// prrp_mine_entry_test_proofs_consent_v2.json` for the proofs of epoch 3).
///
/// Each composition is taken at its dearest. The proof is under a root at the end of the
/// longest path, with an open tip. Every collection creates PRRP twice, for a recipient and for
/// a payee that hold nothing yet, and the first of them is the first creation the token ever
/// serves. The commitment is new. The start and the seed fix are those of a later epoch.
///
/// Two figures are given for a composition. Its gas "as a transaction" is what it uses, with the
/// 21,000 gas and the call data of a transaction of its own (forge's `isolate` setting, on by
/// default). Its "least gas limit" is the smallest limit at which every part of it completes:
/// more than it uses, because an item is not started unless the least gas of an item can be
/// given to it. A call fits a block when its least gas limit does.
contract PrrpMineEntryGasTest is MineEntry {
    event log_named_uint(string key, uint256 val);
    event log_named_string(string key, string val);

    string constant SETTINGS = "../../perp_services/chains/hyperevm-testnet.json";
    string constant EARLIER_PROOFS = "test/fixtures/prrp_many_items_gas_test_proofs_consent_v2.json";
    uint256 constant ROUNDS = 64;
    uint256 constant CLAIMS = 50;
    /// The reward of each of the fifty claims of epoch 2: 41,666.666666666666666666 PRRP
    /// divided by fifty. It is above the tip, so each collection creates twice.
    uint256 constant REWARD = 833_333333333333333333;
    /// The share of an ordinary block that the least gas limit of the largest permitted call
    /// leaves unused.
    uint256 constant BLOCK_HEADROOM_PERCENT = 10;

    /// What advance has to do in a measured call.
    enum Carried {
        Nothing,
        Start,
        SeedFix
    }

    /// One composition: what advance does, which proof, whether a commitment for epoch 4 is
    /// sent, and how many collections.
    struct Composition {
        Carried carried;
        bool dearestProof;
        bool commitment;
        uint256 collections;
    }

    // The compositions of the record, by their place in `used` and `leastLimits`.
    uint256 constant ALONE = 0;
    uint256 constant PROOF = 1;
    uint256 constant WITH_START = 2;
    uint256 constant WITH_SEED = 3;
    uint256 constant WITH_COMMITMENT = 4;
    uint256 constant WITH_ONE = 5;
    uint256 constant WITH_ALL = 6;
    uint256 constant WHOLE = 7;
    uint256 constant WHOLE_AFTER_A_DEADLINE = 8;

    uint256[9] used;
    uint256[9] leastLimits;
    address[] claimants;
    CoreMine.Proof bare;
    CoreMine.Proof dearest;

    function setUp() public {
        _readVectors();
    }

    // ------------------------------------------------------------------ the record

    function testTheWorstCaseGasOfEachCompositionIsRecordedAndTheLargestCallFitsAnOrdinaryBlock() public {
        _build(T, ROUNDS, B, H);
        _prepare();
        string memory settings = vm.readFile(SETTINGS);
        string memory chain = vm.parseJsonString(settings, ".name");
        uint256 limit = mine.maxCollections();
        (uint256 least, uint256 most) = mine.itemGas();
        emit log_named_string("chain", chain);
        emit log_named_uint("chain number", vm.parseJsonUint(settings, ".chain_id"));
        emit log_named_string("measured on", "the local node, priced as Ethereum at Cancun; 64 primality rounds");
        emit log_named_uint("compiled, from the chain layer: largest number of collections in one mine", limit);
        emit log_named_uint("compiled, from the chain layer: least gas of an item", least);
        emit log_named_uint("compiled, from the chain layer: most gas of an item", most);
        emit log_named_uint("compiled, from the chain layer: reserve for each item still to report", mine.itemReserveGas());
        require(limit != 0, "the layer sets the largest number of collections");
        _requireOneTransactionACall();
        _recordEachComposition(limit);
        _holdAgainstTheBlocks(settings, chain);
    }

    /// The compositions, each at its dearest, in the order of `used` and `leastLimits`.
    function _recordEachComposition(uint256 limit) internal {
        _record(ALONE, "a proof alone, recorded directly, no tip", Composition(Carried.Nothing, false, false, 0));
        _record(
            PROOF, "the dearest proof alone: under a root, 24 siblings, open tip", Composition(Carried.Nothing, true, false, 0)
        );
        _record(WITH_START, "the dearest proof with a start of an epoch", Composition(Carried.Start, true, false, 0));
        _record(WITH_SEED, "the dearest proof with a seed fix", Composition(Carried.SeedFix, true, false, 0));
        _record(WITH_COMMITMENT, "the dearest proof with a commitment", Composition(Carried.Nothing, true, true, 0));
        _record(WITH_ONE, "the dearest proof with 1 collection", Composition(Carried.Nothing, true, false, 1));
        _record(
            WITH_ALL,
            "the dearest proof with the largest number of collections",
            Composition(Carried.Nothing, true, false, limit)
        );
        _record(
            WHOLE,
            "a seed fix, the largest number of collections, the dearest proof and a commitment",
            Composition(Carried.SeedFix, true, true, limit)
        );
        _record(
            WHOLE_AFTER_A_DEADLINE,
            "a start, the largest number of collections, the dearest proof and a commitment that is skipped",
            Composition(Carried.Start, true, true, limit)
        );

        uint256 proof = used[PROOF];
        emit log_named_uint("what each part adds to the dearest proof: a start of an epoch", used[WITH_START] - proof);
        emit log_named_uint("what each part adds to the dearest proof: a seed fix", used[WITH_SEED] - proof);
        emit log_named_uint("what each part adds to the dearest proof: a commitment", used[WITH_COMMITMENT] - proof);
        emit log_named_uint("what each part adds to the dearest proof: the first collection", used[WITH_ONE] - proof);
        if (limit > 1) {
            emit log_named_uint(
                "what each part adds to the dearest proof: each further collection",
                (used[WITH_ALL] - used[WITH_ONE]) / (limit - 1)
            );
        }
        require(used[ALONE] < proof, "the proof under a root is the dearer");
        require(
            used[WHOLE] > used[WITH_ALL] && used[WHOLE_AFTER_A_DEADLINE] > used[WITH_ALL],
            "the two whole calls are the dearest compositions"
        );
    }

    /// What fits each kind of block, and the rule the compiled number is held to: the least gas
    /// limit of the dearest permitted call leaves a tenth of an ordinary block unused.
    function _holdAgainstTheBlocks(string memory settings, string memory chain) internal {
        uint256 worst = leastLimits[WHOLE] > leastLimits[WHOLE_AFTER_A_DEADLINE]
            ? leastLimits[WHOLE]
            : leastLimits[WHOLE_AFTER_A_DEADLINE];
        (string[] memory names, uint256[] memory limits) = _blockKinds(settings);
        uint256 ordinary = type(uint256).max;
        for (uint256 k = 0; k < names.length; k++) {
            if (limits[k] < ordinary) ordinary = limits[k];
            string memory kind = string.concat(chain, ", block kind `", names[k], "`: ");
            emit log_named_uint(string.concat(kind, "gas limit, from the settings file"), limits[k]);
            emit log_named_uint(
                string.concat(kind, "proofs alone that fit, one mine a transaction"), limits[k] / used[ALONE]
            );
            if (worst <= limits[k]) {
                emit log_named_uint(
                    string.concat(kind, "left unused by the least gas limit of the dearest permitted call, in parts of 10,000"),
                    (limits[k] - worst) * 10_000 / limits[k]
                );
            }
        }
        emit log_named_uint(string.concat(chain, ": gas limit of an ordinary block, the smallest kind"), ordinary);
        emit log_named_uint("least gas limit of the dearest permitted call", worst);
        uint256 allowed = ordinary * (100 - BLOCK_HEADROOM_PERCENT) / 100;
        emit log_named_uint("an ordinary block less its headroom of a tenth", allowed);
        require(worst <= allowed, "the dearest permitted call fits an ordinary block with a tenth of it to spare");
        require(
            used[WHOLE] <= ordinary && used[WHOLE_AFTER_A_DEADLINE] <= ordinary, "and uses less gas than the block has"
        );
    }

    /// How many collections would fit, found on a mine that takes fifty: the largest number for
    /// which both whole calls, the one that carries a seed fix and the one that carries a start,
    /// complete within an ordinary block less a tenth. The number the HyperEVM layer compiles in
    /// is no larger.
    function testTheCompiledNumberOfCollectionsIsNoLargerThanWhatFitsAnOrdinaryBlockWithHeadroom() public {
        _build(T, ROUNDS, B, H);
        uint256 compiled = mine.maxCollections();
        _buildFrom(
            abi.encodePacked(
                type(MineThatTakesFiftyCollections).creationCode, abi.encode(modulus, [T, W, P, B, H, ROUNDS, T0])
            )
        );
        require(mine.maxCollections() == CLAIMS, "the mine of this test takes fifty");
        _prepare();
        string memory settings = vm.readFile(SETTINGS);
        (, uint256[] memory limits) = _blockKinds(settings);
        uint256 ordinary = type(uint256).max;
        for (uint256 k = 0; k < limits.length; k++) {
            if (limits[k] < ordinary) ordinary = limits[k];
        }
        uint256 allowed = ordinary * (100 - BLOCK_HEADROOM_PERCENT) / 100;

        uint256 fits;
        uint256 above = CLAIMS + 1;
        while (above - fits > 1) {
            uint256 middle = (fits + above) / 2;
            bool both = _completesWithin(Composition(Carried.SeedFix, true, true, middle), allowed)
                && _completesWithin(Composition(Carried.Start, true, true, middle), allowed);
            if (both) fits = middle;
            else above = middle;
        }
        emit log_named_string("chain", vm.parseJsonString(settings, ".name"));
        emit log_named_uint("an ordinary block less its headroom of a tenth", allowed);
        emit log_named_uint("collections that fit it beside a start or a seed fix, the dearest proof and a commitment", fits);
        emit log_named_uint("compiled, from the chain layer: largest number of collections in one mine", compiled);
        require(fits < CLAIMS, "the search was not cut short by the number of claims this test has");
        require(compiled != 0 && compiled <= fits, "the compiled number is no larger than what fits");
        require(
            !_completesWithin(Composition(Carried.SeedFix, true, true, fits + 1), allowed)
                || !_completesWithin(Composition(Carried.Start, true, true, fits + 1), allowed),
            "and one more than what fits does not"
        );
    }

    // ------------------------------------------------------------------ the three epochs

    /// Epoch 2 with fifty verified claims, each with a tip of 20 PRRP for a payee of its own;
    /// epoch 3 with two commitments, one recorded directly for a proof with no tip, the other
    /// under a root at the end of 24 siblings for a proof with an open tip; and the first second
    /// after the commitment deadline of epoch 3, with epoch 4 not started.
    function _prepare() internal {
        string memory file = vm.readFile(EARLIER_PROOFS);
        _loadTestKeys(file);
        require(vm.parseJsonUint(file, ".exponent_bits") == 256, "both exponents of every proof have all 256 bits");
        address[] memory recipients = shortProofsVm.parseJsonAddressArray(file, ".recipients");
        bytes[] memory results = shortProofsVm.parseJsonBytesArray(file, ".y");
        bytes[] memory proofValues = shortProofsVm.parseJsonBytesArray(file, ".pi");
        uint256[] memory hints = shortProofsVm.parseJsonUintArray(file, ".hints");
        CoreMine.Proof[] memory earlier = new CoreMine.Proof[](CLAIMS);
        for (uint256 i = 0; i < CLAIMS; i++) {
            earlier[i] = _submission(recipients[i], results[i], proofValues[i], hints[i], EARLIER_TIP, _payeeOf(i));
            claimants.push(recipients[i]);
        }
        Later memory later = _reachEpochThree("full", T, ROUNDS, earlier);
        require(
            vm.parseJsonUint(vm.readFile(ENTRY_PROOFS), ".full.exponent_bits") == 256,
            "both exponents of the proofs for epoch 3 have all 256 bits"
        );
        require(B / CLAIMS == REWARD && REWARD > EARLIER_TIP, "each collection creates twice");

        bytes32 commitment;
        (bare, commitment) = _later(later, 1, 0, address(0));
        mine.recordCommitment(PROVEN, commitment);
        (dearest, commitment) = _later(later, 0, EARLIER_TIP, address(0));
        dearest.underRoot = true;
        dearest.position = (1 << 24) - 1;
        dearest.path = new bytes32[](24);
        // The root this leaf reaches by 24 siblings on its left, by the rule of section 3.5.
        bytes32 node = keccak256(abi.encodePacked(bytes1(0x00), commitment));
        for (uint256 level = 0; level < 24; level++) {
            dearest.path[level] = keccak256(abi.encode("a sibling", level));
            node = keccak256(abi.encodePacked(bytes1(0x01), dearest.path[level], node));
        }
        dearest.root = node;
        mine.recordRoot(PROVEN, node);
        vm.warp(THREE_PROOFS_OPEN);
        require(mine.latestEpoch() == PROVEN && token.totalSupply() == 0, "epoch 4 not started, nothing created");
    }

    function _requireOneTransactionACall() internal {
        uint256 state = miningVm.snapshotState();
        _startAndFixSeed(HASH_FOUR);
        mine.advance();
        uint256 nothing = gasVm.lastFrameGas().gasTotalUsed;
        mine.advance();
        require(
            nothing == gasVm.lastFrameGas().gasTotalUsed && nothing > 21_000,
            "run with forge's isolate setting on: one transaction a call"
        );
        miningVm.revertToState(state);
    }

    // ------------------------------------------------------------------ one composition

    /// Bring the mine to where advance has that to do in the next call.
    function _arrange(Carried carried) internal {
        if (carried == Carried.Start) return;
        if (carried == Carried.Nothing) {
            _startAndFixSeed(HASH_FOUR);
            return;
        }
        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 4 starts");
        miningVm.setBlockhash(miningVm.getBlockNumber(), HASH_FOUR);
        vm.roll(miningVm.getBlockNumber() + 1);
    }

    /// Send the composition as a transaction from `SENDER`, with this gas limit (all the gas
    /// when zero). Returns its gas and whether every part completed: each collection paid, the
    /// proof verified, advance done, and the commitment recorded, or, in a call that starts
    /// the epoch the commitment is for, not recorded.
    function _send(Composition memory composition, uint256 gasLimit)
        internal
        returns (bool complete, uint256 gasUsed)
    {
        CoreMine.Collection[] memory items = new CoreMine.Collection[](composition.collections);
        for (uint256 i = 0; i < items.length; i++) {
            items[i] = CoreMine.Collection(EPOCH, claimants[i]);
        }
        CoreMine.Proof memory proof = composition.dearestProof ? dearest : bare;
        CoreMine.Commitment memory commitment;
        if (composition.commitment) commitment = CoreMine.Commitment(LATEST, keccak256("a commitment for epoch 4"));
        bytes memory call_ = abi.encodeCall(CoreMine.mine, (commitment, proof, items));
        bool succeeded;
        vm.prank(SENDER);
        if (gasLimit == 0) (succeeded,) = address(mine).call(call_);
        else (succeeded,) = address(mine).call{gas: gasLimit}(call_);
        gasUsed = gasVm.lastFrameGas().gasTotalUsed;
        if (!succeeded) return (false, gasUsed);
        (CoreMine.ClaimState state,, address paidTo) = mine.claim(PROVEN, proof.recipient);
        complete = token.totalSupply() == composition.collections * REWARD && state == CoreMine.ClaimState.Verified
            && paidTo == (composition.dearestProof ? SENDER : address(0)) && mine.latestEpoch() == LATEST
            && (mine.stateOf(LATEST) == CoreMine.State.WorkWindow) == (composition.carried != Carried.Start)
            && mine.commitmentRecorded(LATEST, commitment.commitment)
                == (composition.commitment && composition.carried != Carried.Start);
    }

    /// Whether the composition completes when sent with this gas limit; the node is put back.
    function _completesWithin(Composition memory composition, uint256 gasLimit) internal returns (bool complete) {
        uint256 state = miningVm.snapshotState();
        _arrange(composition.carried);
        (complete,) = _send(composition, gasLimit);
        miningVm.revertToState(state);
    }

    /// Print the composition's gas as a transaction and its least gas limit, and keep both; the
    /// node is put back as it was.
    function _record(uint256 place, string memory name, Composition memory composition) internal {
        uint256 state = miningVm.snapshotState();
        _arrange(composition.carried);
        (bool complete, uint256 gasUsed) = _send(composition, 0);
        require(complete, string.concat("every part completes: ", name));
        miningVm.revertToState(state);

        uint256 fails = 0;
        uint256 leastLimit = 2 * gasUsed + 1_000_000;
        require(_completesWithin(composition, leastLimit), "the search starts from a limit that is enough");
        while (leastLimit - fails > 1) {
            uint256 middle = (fails + leastLimit) / 2;
            if (_completesWithin(composition, middle)) leastLimit = middle;
            else fails = middle;
        }
        emit log_named_uint(string.concat("as a transaction: ", name), gasUsed);
        emit log_named_uint("  least gas limit at which every part completes", leastLimit);
        used[place] = gasUsed;
        leastLimits[place] = leastLimit;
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
}
