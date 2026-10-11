// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpChainLayer} from "prrp-chain/PrrpChainLayer.sol";

/// @notice The mining contract: mining epochs that start, and get their seed, as a side effect of
/// any call, each seed fixed in a later block from the hash of the epoch's starting block, a
/// budget stored for each epoch under the halving schedule, and the commitments and roots
/// recorded during its work window (specification annex `token-and-mining.md`, sections 2, 3.1,
/// 3.2, 3.3 and 3.5; annex `decentralized-operation.md`, sections 4.1 and 9.3).
///
/// The contract has no owner, role, pause or adjustable value. Its eight fixed values are
/// constructor arguments kept in the contract's code, where no call can change them.
///
/// Epochs are numbered from 1 in the order they start. Epoch `n + 1` may start once the
/// commitment deadline of epoch `n` has passed, or at once if epoch `n` is void. Starting stores
/// the starting block's reference number and the start, from which both deadlines follow, and
/// copies the seed and digest of the most recent seeded epoch, so that nothing done afterwards
/// changes what the new seed depends on. The seed is then fixed in a later block, while the
/// starting block's hash can still be read and before the commitment deadline. An epoch whose
/// seed is not fixed in that time is void.
///
/// Nobody is appointed or paid to do either. Every state-changing entry point first runs one
/// step, advance, which starts the epoch that is due or fixes the seed that is waiting: the
/// first of the two that applies, and nothing else. `advance()` is that step by itself. Advance
/// never fails the call that carries it: when the chain layer gives no usable hash it fixes
/// nothing, emits `AdvanceSkipped` with the reason, and the entry point goes on to its own work.
/// In the other direction, an entry point that does one piece of work and is refused fails as a
/// whole, and the start or the seed fix it carried is undone with it. A commitment or a root
/// therefore never starts an epoch: in the starting block the new epoch has no seed, so the
/// record is refused; sent in a later block it fixes the waiting seed and records.
///
/// An era is `H` epochs whose seed was fixed; a void epoch is not counted, so an era has no fixed
/// length in time. Starting an epoch also stores its budget: `B` halved once for each era
/// completed before the place the epoch will take among seeded epochs if its seed is fixed, the
/// remainder dropped each time, and zero from the seventy-seventh era on. A stored budget never
/// changes. `currentEra` is the one read of the era that other contracts use. After the
/// seventy-sixth era `emissionEnded` is true and the mine runs on as before.
///
/// While an epoch's work window is open anyone records, for any recipient, a direct commitment
/// (the fingerprint of a delay computation's result) or a root that covers many commitments, or
/// has the mine compute the root of a list of commitments and publish the list in an event.
/// Each new record extends the epoch's digest; a repeat under the same kind changes nothing; a
/// value recorded under one kind never counts as recorded under the other. The contract does not
/// check what a commitment commits to: any number of them, true or false, may exist for one
/// recipient, none occupies a slot, and only a later proof gives one any effect.
///
/// The labels in the hashes (`PERP-seed`, `PERP-digest`) are protocol bytes that published test
/// vectors depend on. They are not a token name and must not be changed to match one.
contract PrrpMine is PrrpChainLayer {
    /// @notice The fingerprint of the constructor values the chain layer approves for a public
    /// chain. Zero: nothing is approved yet, so a public chain refuses every deployment.
    function APPROVED_CONFIGURATION() public pure returns (bytes32) {
        return _approvedConfiguration("PrrpMine");
    }

    /// @notice A seed can be fixed only while the chain still returns the starting block's hash:
    /// in the blocks after it for which the chain layer says a hash stays readable.
    uint256 public constant SEED_BLOCKS = READABLE_BLOCK_HASHES;

    /// @notice The last era whose epochs have a budget. An epoch assigned to a later era stores
    /// a budget of zero.
    uint256 public constant LAST_ERA = 76;

    /// @notice The version of the mine's interface: its entry points, its commitment encoding
    /// and its proof submission. A miner, a client or a relayer reads it at startup and refuses
    /// to run against a version it was not built for.
    uint256 public constant INTERFACE_VERSION = 1;

    /// @notice The kind byte of a record in the commitment digest: a direct commitment, a root.
    bytes1 public constant KIND_DIRECT = 0x00;
    bytes1 public constant KIND_ROOT = 0x01;

    /// @notice The longest path of a commitment under a root, in sibling hashes. A list given to
    /// `recordLeaves` therefore never holds more than two to the power of this many commitments.
    uint256 public constant MAX_PATH = 24;

    /// @notice The states of section 3.2. `NotStarted` is the mine before epoch 1, and any epoch
    /// number not yet reached.
    enum State {
        NotStarted,
        SeedPending,
        WorkWindow,
        ProofWindow,
        Final,
        Void
    }

    /// @notice What advance does in a call: nothing, fix the seed of the latest epoch, or start
    /// the next epoch. Never two of them.
    enum Step {
        Nothing,
        FixSeed,
        StartEpoch
    }

    /// @notice Why advance fixed no seed though one was waiting: the chain layer's read of the
    /// starting block's hash failed or returned nothing, returned a zero hash, or returned a
    /// reply that is not one 32-byte word.
    enum SkipReason {
        NoHash,
        ZeroHash,
        MalformedReply
    }

    /// @notice What the contract reports for one mining epoch. `startBlock` is the chain
    /// layer's reference number of the starting block. `seed` is zero while the epoch has no
    /// seed. `digest` is the commitment digest: it starts as the initial digest, every new
    /// direct commitment and root extends it, and it is frozen from the commitment deadline on.
    /// `budget` is the epoch's stored budget in base units, set at the start and never changed.
    struct Epoch {
        uint64 startBlock;
        uint64 start;
        uint256 commitDeadline;
        uint256 proofDeadline;
        bytes32 prevSeed;
        bytes32 prevDigest;
        bytes32 seed;
        bytes32 digest;
        uint256 budget;
    }

    /// What the contract stores for one mining epoch: the fields of `Epoch` without the two
    /// deadlines, which are the start plus `W` and plus `W + P`. The starting block's reference
    /// number and the start are 64 bits each and share a storage slot.
    struct StoredEpoch {
        uint64 startBlock;
        uint64 start;
        bytes32 prevSeed;
        bytes32 prevDigest;
        bytes32 seed;
        bytes32 digest;
        uint256 budget;
    }

    /// @notice The hash of the 256-byte encoding of `N`, by which hashes identify the modulus.
    bytes32 public immutable modulusId;
    /// @notice `T`: the number of squarings in one delay computation.
    uint256 public immutable squarings;
    /// @notice `W`: the work-window length in seconds.
    uint256 public immutable workWindow;
    /// @notice `P`: the proof-window length in seconds.
    uint256 public immutable proofWindow;
    /// @notice `B`: the epoch budget of the first era, in base units.
    uint256 public immutable epochBudget;
    /// @notice `H`: the era length, in seeded epochs.
    uint256 public immutable eraLength;
    /// @notice `R`: the number of rounds of the primality test.
    uint256 public immutable primalityRounds;
    /// @notice `t0`: the earliest time at which epoch 1 may start.
    uint256 public immutable earliestStart;

    // `N`, most significant word first.
    uint256 private immutable _n0;
    uint256 private immutable _n1;
    uint256 private immutable _n2;
    uint256 private immutable _n3;
    uint256 private immutable _n4;
    uint256 private immutable _n5;
    uint256 private immutable _n6;
    uint256 private immutable _n7;

    /// @notice The number of the latest epoch started; zero before epoch 1 starts.
    uint256 public latestEpoch;
    /// @notice The number of epochs whose seed has been fixed.
    uint256 public seededCount;

    /// The most recent epoch that has a seed; zero while none has.
    uint256 private _lastSeeded;
    mapping(uint256 number => StoredEpoch) private _epochs;
    mapping(uint256 number => mapping(bytes32 commitment => bool)) private _commitments;
    mapping(uint256 number => mapping(bytes32 root => bool)) private _roots;

    event EpochStarted(
        uint256 indexed number, uint256 startBlock, uint256 start, uint256 commitDeadline, uint256 proofDeadline
    );
    event SeedFixed(uint256 indexed number, bytes32 seed);
    /// Advance found the latest epoch's seed waiting and the chain layer gave no usable hash for
    /// its starting block. Nothing was fixed, and the call that carried advance went on.
    event AdvanceSkipped(SkipReason reason);
    /// A new direct commitment of epoch `number`, with the epoch's digest after it.
    event CommitmentRecorded(uint256 indexed number, bytes32 indexed commitment, bytes32 digest);
    /// A new root of epoch `number`, with the epoch's digest after it.
    event RootRecorded(uint256 indexed number, bytes32 indexed root, bytes32 digest);
    /// The whole list of a `recordLeaves` for epoch `number`, with its root. Emitted by every
    /// such call, a repeat included, so that a miner can rebuild its path from the chain alone:
    /// the position of `commitments[i]` is `i`.
    event LeavesRecorded(uint256 indexed number, bytes32 indexed root, bytes32[] commitments);

    error ModulusNot256Bytes(uint256 length);
    error ZeroEraLength();
    error EpochNotStarted(uint256 number);
    /// `seed_not_available`: the epoch has no seed yet and can still get one. The call arrived
    /// in the epoch's starting block, or the chain layer gave no usable hash for that block.
    error SeedNotAvailable(uint256 number);
    /// `epoch_void`.
    error EpochVoid(uint256 number);
    /// A commitment or a root arrived at or after the epoch's commitment deadline.
    error WorkWindowClosed(uint256 number, uint256 commitDeadline);
    /// A list given to `recordLeaves` was empty or longer than the chain layer's limit. While
    /// the layer's limit is not set, every list is refused.
    error LeafCountOutOfRange(uint256 count, uint256 limit);

    constructor(
        bytes memory modulus_,
        uint256 squarings_,
        uint256 workWindow_,
        uint256 proofWindow_,
        uint256 epochBudget_,
        uint256 eraLength_,
        uint256 primalityRounds_,
        uint256 earliestStart_
    ) {
        if (modulus_.length != 256) revert ModulusNot256Bytes(modulus_.length);
        bytes32 id = keccak256(modulus_);
        _requireApprovedDeployment(
            keccak256(
                abi.encode(
                    id,
                    squarings_,
                    workWindow_,
                    proofWindow_,
                    epochBudget_,
                    eraLength_,
                    primalityRounds_,
                    earliestStart_
                )
            ),
            APPROVED_CONFIGURATION()
        );
        _requireMiningConstants();
        if (eraLength_ == 0) revert ZeroEraLength();
        uint256[8] memory words = abi.decode(modulus_, (uint256[8]));
        (_n0, _n1, _n2, _n3) = (words[0], words[1], words[2], words[3]);
        (_n4, _n5, _n6, _n7) = (words[4], words[5], words[6], words[7]);
        modulusId = id;
        squarings = squarings_;
        workWindow = workWindow_;
        proofWindow = proofWindow_;
        epochBudget = epochBudget_;
        eraLength = eraLength_;
        primalityRounds = primalityRounds_;
        earliestStart = earliestStart_;
    }

    // ------------------------------------------------------------------ reads

    /// @notice `N` as exactly 256 bytes, most significant byte first.
    function modulus() external view returns (bytes memory) {
        return abi.encodePacked(_n0, _n1, _n2, _n3, _n4, _n5, _n6, _n7);
    }

    /// @notice The latest epoch started, with its state, and what advance would do in the
    /// executing block: start the next epoch, fix this epoch's seed, or nothing. Before epoch 1
    /// starts: number zero, state `NotStarted`, and a start due from `earliestStart`. While a
    /// seed is waiting and the chain layer gives no usable hash for the starting block, the
    /// answer is nothing, which is what advance would then do.
    function latest()
        external
        view
        returns (
            uint256 number,
            bytes32 seed,
            uint256 start,
            uint256 commitDeadline,
            uint256 proofDeadline,
            State state,
            Step due
        )
    {
        number = latestEpoch;
        StoredEpoch storage stored = _epochs[number];
        if (number != 0) {
            start = stored.start;
            commitDeadline = _commitDeadline(stored);
            proofDeadline = commitDeadline + proofWindow;
        }
        (due,,,) = _plan();
        return (number, stored.seed, start, commitDeadline, proofDeadline, stateOf(number), due);
    }

    /// @notice What the mine holds for epoch `number`, with its two deadlines; all zero for an
    /// epoch not yet started.
    function epoch(uint256 number) external view returns (Epoch memory reported) {
        if (number == 0 || number > latestEpoch) return reported;
        StoredEpoch storage stored = _epochs[number];
        reported.startBlock = stored.startBlock;
        reported.start = stored.start;
        reported.commitDeadline = _commitDeadline(stored);
        reported.proofDeadline = reported.commitDeadline + proofWindow;
        reported.prevSeed = stored.prevSeed;
        reported.prevDigest = stored.prevDigest;
        reported.seed = stored.seed;
        reported.digest = stored.digest;
        reported.budget = stored.budget;
    }

    /// @notice Whether `commitment` is recorded as a direct commitment of epoch `number`.
    function commitmentRecorded(uint256 number, bytes32 commitment) external view returns (bool) {
        return _commitments[number][commitment];
    }

    /// @notice Whether `root` is recorded as a root of epoch `number`.
    function rootRecorded(uint256 number, bytes32 root) external view returns (bool) {
        return _roots[number][root];
    }

    /// @notice The largest number of commitments one `recordLeaves` takes: the chain layer's
    /// constant, and two to the power of `MAX_PATH` if the layer names more than that, since
    /// no path reaches further. Zero while the layer has not set it, and `recordLeaves` then
    /// refuses every list.
    function maxLeaves() public pure returns (uint256 limit) {
        limit = _recordLeavesMaxLeaves();
        if (limit > 1 << MAX_PATH) limit = 1 << MAX_PATH;
    }

    /// @notice Whether `commitment` is under a root recorded for epoch `number`, by the position
    /// and the path supplied: the path check of section 3.5. The path is the list of sibling
    /// hashes from the leaf upward, at most `MAX_PATH` of them, and the position is below two to
    /// the power of their number; at level `k`, counted from zero at the leaf, the node held is
    /// the left one when bit `k` of the position is zero and the right one otherwise. A miner
    /// asks this before it relies on a root it did not record itself.
    function commitmentUnderRoot(uint256 number, bytes32 commitment, uint256 position, bytes32[] calldata path)
        external
        view
        returns (bool)
    {
        (bool readable, bytes32 root) = _rootOfPath(commitment, position, path);
        return readable && _roots[number][root];
    }

    /// @notice The chain layer's hash of the block with that reference number. The mine calls
    /// this on itself when it needs a starting block's hash, so that a read which fails inside
    /// the layer stops there and cannot fail the call that carried advance.
    function layerBlockHash(uint256 blockReference) external view returns (bytes32) {
        return _blockHashAt(blockReference);
    }

    /// @notice The state of epoch `number` at the executing block.
    function stateOf(uint256 number) public view returns (State) {
        if (number == 0 || number > latestEpoch) return State.NotStarted;
        StoredEpoch storage stored = _epochs[number];
        if (stored.seed == bytes32(0)) return _seedDeadlinePassed(stored) ? State.Void : State.SeedPending;
        uint256 commitDeadline = _commitDeadline(stored);
        if (block.timestamp < commitDeadline) return State.WorkWindow;
        if (block.timestamp < commitDeadline + proofWindow) return State.ProofWindow;
        return State.Final;
    }

    /// @notice The current era, the one value the FUN token, the airdrop claim and the exchange
    /// read: 1 before any seed has been fixed, and afterwards the era of the most recently seeded
    /// epoch. An epoch that has started and has no seed yet does not move it, so at a halving the
    /// read is one epoch behind the budget just stored, until that epoch's seed is fixed.
    function currentEra() external view returns (uint256) {
        uint256 seeded = seededCount;
        return seeded == 0 ? 1 : _eraOfPlace(seeded);
    }

    /// @notice `emission_ended`: whether the seventy-sixth era is complete, so that every epoch
    /// started from now on stores a budget of zero. It is a report and nothing else: the mine
    /// keeps running, epochs start, seeds are fixed and commitments are recorded as before, and
    /// what earlier epochs stored stays as it is.
    function emissionEnded() external view returns (bool) {
        return seededCount / eraLength >= LAST_ERA;
    }

    // ------------------------------------------------------------------ actions

    /// @notice Advance by itself: start the epoch that is due or fix the seed that is waiting,
    /// whichever applies first, and nothing else. Anyone may call. It succeeds when there is
    /// nothing to do, and returns what it did. What it does stands: a start made here is the
    /// one way to start an epoch without work of one's own to carry it.
    function advance() external returns (Step done) {
        return _advance();
    }

    /// @notice Record a direct commitment for epoch `number`: the fingerprint of a delay
    /// computation's result for some recipient. Anyone may call, for any recipient, while the
    /// epoch's work window is open. The call runs advance first, so one that arrives in a block
    /// after the start, while the epoch has no seed, fixes the seed and then records. A call
    /// that is refused fails as a whole and undoes the advance it carried: sent when a start is
    /// due it is refused with `seed_not_available`, because the epoch it would start has no
    /// seed in its starting block, and no epoch starts. Recording a commitment already recorded
    /// as a direct commitment of this epoch succeeds and changes nothing.
    function recordCommitment(uint256 number, bytes32 commitment) external {
        (bool added, bytes32 digest) = _record(number, _commitments[number], KIND_DIRECT, commitment);
        if (added) emit CommitmentRecorded(number, commitment, digest);
    }

    /// @notice Record a root for epoch `number`: the top of an aggregator's tree of commitments.
    /// Same conditions as `recordCommitment`. A value recorded as a direct commitment does not
    /// count as a root, and a root does not count as a direct commitment.
    function recordRoot(uint256 number, bytes32 root) external {
        (bool added, bytes32 digest) = _record(number, _roots[number], KIND_ROOT, root);
        if (added) emit RootRecorded(number, root, digest);
    }

    /// @notice Record the root of a list of commitments for epoch `number` and publish the list.
    /// The list holds from 1 to `maxLeaves()` commitments. Leaf `i` is `hash(0x00 ‖
    /// commitments[i])`; the row of leaf hashes is extended with 32 zero bytes, used as a node,
    /// up to the next power of two; each level pairs neighbours left to right with `hash(0x01 ‖
    /// left ‖ right)`; the position of commitment `i` is `i`. A zero node is not the hash of
    /// anything, so no commitment can be proven at a padded place.
    ///
    /// The root is recorded exactly as `recordRoot` records one, under the same conditions and
    /// after the same advance, and the digest is extended only when the root is new.
    /// `LeavesRecorded` is emitted on every call that is not refused, including one whose root
    /// was already recorded: a party that saw the pending call and recorded the bare root first
    /// cannot thereby erase the event the miners under that root need.
    function recordLeaves(uint256 number, bytes32[] calldata commitments) external {
        uint256 limit = maxLeaves();
        if (commitments.length == 0 || commitments.length > limit) {
            revert LeafCountOutOfRange(commitments.length, limit);
        }
        bytes32 root = _rootOfLeaves(commitments);
        (bool added, bytes32 digest) = _record(number, _roots[number], KIND_ROOT, root);
        if (added) emit RootRecorded(number, root, digest);
        emit LeavesRecorded(number, root, commitments);
    }

    // ------------------------------------------------------------------ internals

    /// What advance would do in the executing block. With `L` the latest epoch, the first of
    /// these that applies and nothing else: if `L` has no seed and its seed can still be fixed
    /// (the executing block is later than its starting block, that block's hash can still be
    /// read and the commitment deadline has not passed), fix the seed; if no epoch exists and
    /// the earliest start time has come, or `L` is void, or `L`'s commitment deadline has
    /// passed, start the next epoch.
    ///
    /// For a seed to fix it returns the starting block's hash. When the seed is waiting and the
    /// chain layer gives no usable hash, there is nothing to do, and `skipped` is true with the
    /// reason.
    function _plan() private view returns (Step due, bytes32 startingBlockHash, bool skipped, SkipReason reason) {
        uint256 number = latestEpoch;
        if (number == 0) {
            due = block.timestamp >= earliestStart ? Step.StartEpoch : Step.Nothing;
            return (due, bytes32(0), false, reason);
        }
        StoredEpoch storage stored = _epochs[number];
        if (stored.seed != bytes32(0)) {
            due = block.timestamp >= _commitDeadline(stored) ? Step.StartEpoch : Step.Nothing;
            return (due, bytes32(0), false, reason);
        }
        if (_seedDeadlinePassed(stored)) return (Step.StartEpoch, bytes32(0), false, reason);
        // The executing block is not later than the starting block.
        if (_blockReference() <= stored.startBlock) return (Step.Nothing, bytes32(0), false, reason);
        bool usable;
        (usable, startingBlockHash, reason) = _readBlockHash(stored.startBlock);
        if (!usable) return (Step.Nothing, bytes32(0), true, reason);
        return (Step.FixSeed, startingBlockHash, false, reason);
    }

    /// The step every state-changing entry point runs first: it does what is due, and never
    /// fails the call that carries it.
    function _advance() private returns (Step due) {
        bytes32 startingBlockHash;
        bool skipped;
        SkipReason reason;
        (due, startingBlockHash, skipped, reason) = _plan();
        if (due == Step.StartEpoch) {
            _startNextEpoch(latestEpoch);
        } else if (due == Step.FixSeed) {
            uint256 number = latestEpoch;
            _fixSeed(number, _epochs[number], startingBlockHash);
        } else if (skipped) {
            emit AdvanceSkipped(reason);
        }
    }

    /// The chain layer's hash of a block, read so that nothing the layer does can fail the
    /// caller: the read is a call of the mine to itself, and a failure, an empty reply, a reply
    /// of another size and a zero hash each come back as "not usable" with the reason.
    function _readBlockHash(uint256 blockReference)
        private
        view
        returns (bool usable, bytes32 blockHash, SkipReason reason)
    {
        bytes memory read = abi.encodeCall(this.layerBlockHash, (blockReference));
        bool answered;
        uint256 size;
        assembly ("memory-safe") {
            answered := staticcall(gas(), address(), add(read, 0x20), mload(read), 0, 0)
            size := returndatasize()
            if eq(size, 0x20) {
                returndatacopy(0, 0, 0x20)
                blockHash := mload(0)
            }
        }
        if (!answered || size == 0) return (false, bytes32(0), SkipReason.NoHash);
        if (size != 0x20) return (false, bytes32(0), SkipReason.MalformedReply);
        if (blockHash == bytes32(0)) return (false, bytes32(0), SkipReason.ZeroHash);
        return (true, blockHash, reason);
    }

    /// Start epoch `previous + 1`: store its starting block, start and deadlines, its initial
    /// digest, the seed and digest of the most recent seeded epoch, and its budget.
    function _startNextEpoch(uint256 previous) private {
        uint256 number = previous + 1;
        latestEpoch = number;
        StoredEpoch storage started = _epochs[number];
        uint256 startBlock = _blockReference();
        // 64 bits hold every block reference and every time a chain will reach: at Elysium's
        // 6.24 blocks a second, 2^64 references last about 93 billion years.
        started.startBlock = uint64(startBlock);
        started.start = uint64(block.timestamp);
        started.digest = _initialDigest(number);
        uint256 lastSeeded = _lastSeeded;
        if (lastSeeded == 0) {
            started.prevDigest = _initialDigest(0);
        } else {
            started.prevSeed = _epochs[lastSeeded].seed;
            started.prevDigest = _epochs[lastSeeded].digest;
        }
        // The previous epoch's seed can no longer be fixed, so the count is settled: this epoch
        // takes the next place among seeded epochs if its seed is fixed.
        // Zero from the seventy-seventh era on is a rule of its own, not what halving leaves,
        // so the shift is by 75 at most.
        uint256 era = _eraOfPlace(seededCount + 1);
        started.budget = era > LAST_ERA ? 0 : epochBudget >> (era - 1);
        emit EpochStarted(
            number, startBlock, block.timestamp, block.timestamp + workWindow, block.timestamp + workWindow + proofWindow
        );
    }

    /// The one place a seed is stored, and the only step that adds to `seededCount`.
    function _fixSeed(uint256 number, StoredEpoch storage stored, bytes32 startingBlockHash) private {
        bytes32 seed = keccak256(
            abi.encodePacked(
                "PERP-seed", block.chainid, address(this), number, stored.prevSeed, stored.prevDigest, startingBlockHash
            )
        );
        stored.seed = seed;
        _lastSeeded = number;
        seededCount += 1;
        emit SeedFixed(number, seed);
    }

    /// Whether an epoch without a seed can no longer get one: more than 256 blocks have passed
    /// since its starting block, or its commitment deadline has been reached.
    function _seedDeadlinePassed(StoredEpoch storage stored) private view returns (bool) {
        uint256 executing = _blockReference();
        uint256 startBlock = stored.startBlock;
        return (executing > startBlock && executing - startBlock > SEED_BLOCKS)
            || block.timestamp >= _commitDeadline(stored);
    }

    /// An epoch's commitment deadline: its start plus `W`. Its proof deadline is `P` later.
    function _commitDeadline(StoredEpoch storage stored) private view returns (uint256) {
        return stored.start + workWindow;
    }

    /// Run advance, then record `value` under one kind for epoch `number` and extend the epoch's
    /// digest with it. `recorded` is that epoch's set of values of that kind. A refusal fails the
    /// whole call, and what advance did in it is undone with it. Nothing is accepted from the
    /// commitment deadline on, a repeat included, so the digest is frozen there.
    function _record(uint256 number, mapping(bytes32 value => bool) storage recorded, bytes1 kind, bytes32 value)
        private
        returns (bool added, bytes32 digest)
    {
        _advance();
        if (number == 0 || number > latestEpoch) revert EpochNotStarted(number);
        StoredEpoch storage stored = _epochs[number];
        if (stored.seed == bytes32(0)) {
            if (_seedDeadlinePassed(stored)) revert EpochVoid(number);
            revert SeedNotAvailable(number);
        }
        uint256 commitDeadline = _commitDeadline(stored);
        if (block.timestamp >= commitDeadline) revert WorkWindowClosed(number, commitDeadline);
        if (recorded[value]) return (false, stored.digest);
        recorded[value] = true;
        digest = keccak256(abi.encodePacked(stored.digest, kind, value));
        stored.digest = digest;
        return (true, digest);
    }

    /// The root of the padded tree over a list of at least one commitment.
    ///
    /// The row of nodes is kept in memory past the free pointer and is halved in place level by
    /// level. A row of odd length is first extended by one node: the root of an all-zero subtree
    /// of that level's height, which is what the padded places to its right amount to. At the
    /// leaf level that is the zero node itself.
    ///
    /// An inner node is hashed where its two children lie: the prefix byte is written into the
    /// byte before the left child. That byte belongs to the node before it, which was consumed
    /// by the pair before, or to the spare word in front of the row.
    function _rootOfLeaves(bytes32[] calldata commitments) private pure returns (bytes32 root) {
        assembly ("memory-safe") {
            let count := commitments.length
            let row := add(mload(0x40), 0x20)
            mstore8(0, 0x00)
            {
                let from := commitments.offset
                let end := add(from, shl(5, count))
                for { let to := row } lt(from, end) {
                    from := add(from, 0x20)
                    to := add(to, 0x20)
                } {
                    mstore(0x01, calldataload(from))
                    mstore(to, keccak256(0, 0x21))
                }
            }
            let padding := 0
            for {} gt(count, 1) {} {
                if and(count, 1) {
                    mstore(add(row, shl(5, count)), padding)
                    count := add(count, 1)
                }
                // The all-zero subtree one level up, built past the end of the row.
                let spare := add(row, shl(5, add(count, 1)))
                mstore8(spare, 0x01)
                mstore(add(spare, 0x01), padding)
                mstore(add(spare, 0x21), padding)
                padding := keccak256(spare, 0x41)

                count := shr(1, count)
                // `from` is the byte before a left child, `to` the place of the pair's parent.
                let from := sub(row, 1)
                let end := add(from, shl(6, count))
                for { let to := row } lt(from, end) {
                    from := add(from, 0x40)
                    to := add(to, 0x20)
                } {
                    mstore8(from, 0x01)
                    mstore(to, keccak256(from, 0x41))
                }
            }
            root := mload(row)
        }
    }

    /// The root that `commitment` reaches by `position` and `path`. Not readable, and no root,
    /// when the path is longer than `MAX_PATH` or the position is not below two to the power of
    /// the number of siblings.
    function _rootOfPath(bytes32 commitment, uint256 position, bytes32[] calldata path)
        private
        pure
        returns (bool readable, bytes32 node)
    {
        uint256 siblings = path.length;
        if (siblings > MAX_PATH || position >> siblings != 0) return (false, bytes32(0));
        node = keccak256(abi.encodePacked(bytes1(0x00), commitment));
        for (uint256 level = 0; level < siblings; level++) {
            node = (position >> level) & 1 == 0
                ? keccak256(abi.encodePacked(bytes1(0x01), node, path[level]))
                : keccak256(abi.encodePacked(bytes1(0x01), path[level], node));
        }
        return (true, node);
    }

    /// The era of the epoch that takes `place` among seeded epochs, both counted from 1.
    function _eraOfPlace(uint256 place) private view returns (uint256) {
        return (place - 1) / eraLength + 1;
    }

    function _initialDigest(uint256 number) private view returns (bytes32) {
        return keccak256(abi.encodePacked("PERP-digest", block.chainid, address(this), number));
    }
}
