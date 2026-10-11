// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpChainLayer} from "prrp-chain/PrrpChainLayer.sol";

/// @notice The mining contract: mining epochs that anyone can start, each with a seed fixed in a
/// later block from the hash of its starting block, a budget stored for each epoch under the
/// halving schedule, and the commitments and roots recorded during its work window
/// (specification annex `token-and-mining.md`, sections 2, 3.1, 3.2, 3.3 and 3.5).
///
/// The contract has no owner, role, pause or adjustable value. Its eight fixed values are
/// constructor arguments kept in the contract's code, where no call can change them.
///
/// Epochs are numbered from 1 in the order they start. Anyone starts epoch `n + 1` once the
/// commitment deadline of epoch `n` has passed, or at once if epoch `n` is void. Starting stores
/// the block number and both deadlines, and copies the seed and digest of the most recent seeded
/// epoch, so that nothing done afterwards changes what the new seed depends on. The seed is then
/// fixed by anyone in a later block, while the starting block's hash can still be read and
/// before the commitment deadline. An epoch whose seed is not fixed in that time is void.
///
/// An era is `H` epochs whose seed was fixed; a void epoch is not counted, so an era has no fixed
/// length in time. Starting an epoch also stores its budget: `B` halved once for each era
/// completed before the place the epoch will take among seeded epochs if its seed is fixed, the
/// remainder dropped each time, and zero from the seventy-seventh era on. A stored budget never
/// changes. `currentEra` is the one read of the era that other contracts use. After the
/// seventy-sixth era `emissionEnded` is true and the mine runs on as before.
///
/// While an epoch's work window is open anyone records, for any recipient, a direct commitment
/// (the fingerprint of a delay computation's result) or a root that covers many commitments.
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

    /// @notice The kind byte of a record in the commitment digest: a direct commitment, a root.
    bytes1 public constant KIND_DIRECT = 0x00;
    bytes1 public constant KIND_ROOT = 0x01;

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

    /// @notice What the contract stores for one mining epoch. `seed` is zero while the epoch has
    /// no seed. `digest` is the commitment digest: it starts as the initial digest, every new
    /// direct commitment and root extends it, and it is frozen from the commitment deadline on.
    /// `budget` is the epoch's stored budget in base units, set at the start and never changed.
    struct Epoch {
        uint256 startBlock;
        uint256 start;
        uint256 commitDeadline;
        uint256 proofDeadline;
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
    mapping(uint256 number => Epoch) private _epochs;
    mapping(uint256 number => mapping(bytes32 commitment => bool)) private _commitments;
    mapping(uint256 number => mapping(bytes32 root => bool)) private _roots;

    event EpochStarted(
        uint256 indexed number, uint256 startBlock, uint256 start, uint256 commitDeadline, uint256 proofDeadline
    );
    event SeedFixed(uint256 indexed number, bytes32 seed);
    /// A new direct commitment of epoch `number`, with the epoch's digest after it.
    event CommitmentRecorded(uint256 indexed number, bytes32 indexed commitment, bytes32 digest);
    /// A new root of epoch `number`, with the epoch's digest after it.
    event RootRecorded(uint256 indexed number, bytes32 indexed root, bytes32 digest);

    error ModulusNot256Bytes(uint256 length);
    error ZeroEraLength();
    error BeforeEarliestStart(uint256 time, uint256 earliestStart);
    error WorkWindowOpen(uint256 number, uint256 commitDeadline);
    error EpochNotStarted(uint256 number);
    /// `seed_not_available`: the call arrived in the epoch's starting block.
    error SeedNotAvailable(uint256 number);
    /// `epoch_void`.
    error EpochVoid(uint256 number);
    error StartingBlockHashZero(uint256 number);
    /// A commitment or a root arrived at or after the epoch's commitment deadline.
    error WorkWindowClosed(uint256 number, uint256 commitDeadline);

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

    /// @notice The latest epoch started, with its state, and whether the next epoch can be
    /// started now. Before epoch 1 starts: number zero, state `NotStarted`, everything else zero.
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
            bool nextCanStart
        )
    {
        number = latestEpoch;
        Epoch storage stored = _epochs[number];
        return (
            number,
            stored.seed,
            stored.start,
            stored.commitDeadline,
            stored.proofDeadline,
            stateOf(number),
            canStartNext()
        );
    }

    /// @notice What is stored for epoch `number`; all zero for an epoch not yet started.
    function epoch(uint256 number) external view returns (Epoch memory) {
        return _epochs[number];
    }

    /// @notice Whether `commitment` is recorded as a direct commitment of epoch `number`.
    function commitmentRecorded(uint256 number, bytes32 commitment) external view returns (bool) {
        return _commitments[number][commitment];
    }

    /// @notice Whether `root` is recorded as a root of epoch `number`.
    function rootRecorded(uint256 number, bytes32 root) external view returns (bool) {
        return _roots[number][root];
    }

    /// @notice The state of epoch `number` at the executing block.
    function stateOf(uint256 number) public view returns (State) {
        if (number == 0 || number > latestEpoch) return State.NotStarted;
        Epoch storage stored = _epochs[number];
        if (stored.seed == bytes32(0)) return _seedDeadlinePassed(stored) ? State.Void : State.SeedPending;
        if (block.timestamp < stored.commitDeadline) return State.WorkWindow;
        if (block.timestamp < stored.proofDeadline) return State.ProofWindow;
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

    /// @notice Whether `startNextEpoch` would succeed in the executing block.
    function canStartNext() public view returns (bool) {
        uint256 number = latestEpoch;
        if (number == 0) return block.timestamp >= earliestStart;
        Epoch storage stored = _epochs[number];
        return block.timestamp >= stored.commitDeadline || stateOf(number) == State.Void;
    }

    // ------------------------------------------------------------------ actions

    /// @notice Start the next epoch. Anyone may call: epoch 1 from `earliestStart`, and epoch
    /// `n + 1` once the commitment deadline of epoch `n` has passed, or at once if it is void.
    function startNextEpoch() external returns (uint256 number) {
        uint256 previous = latestEpoch;
        if (previous == 0) {
            if (block.timestamp < earliestStart) revert BeforeEarliestStart(block.timestamp, earliestStart);
        } else if (!canStartNext()) {
            revert WorkWindowOpen(previous, _epochs[previous].commitDeadline);
        }

        number = previous + 1;
        latestEpoch = number;
        Epoch storage started = _epochs[number];
        started.startBlock = _blockReference();
        started.start = block.timestamp;
        started.commitDeadline = block.timestamp + workWindow;
        started.proofDeadline = block.timestamp + workWindow + proofWindow;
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
        emit EpochStarted(number, started.startBlock, started.start, started.commitDeadline, started.proofDeadline);
    }

    /// @notice Fix the seed of epoch `number` from the hash of its starting block. Anyone may
    /// call, in a block later than the starting block, while that block's hash can still be read
    /// and before the commitment deadline. For an epoch that already has its seed the call
    /// succeeds and changes nothing: it stores nothing, does not count again and emits no event.
    function fixSeed(uint256 number) external {
        _fixSeedIfNone(number);
    }

    /// @notice Record a direct commitment for epoch `number`: the fingerprint of a delay
    /// computation's result for some recipient. Anyone may call, for any recipient, while the
    /// epoch's work window is open. A call that arrives while the epoch has no seed and the seed
    /// can still be fixed fixes it first. Recording a commitment already recorded as a direct
    /// commitment of this epoch succeeds and changes nothing.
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

    // ------------------------------------------------------------------ internals

    /// Whether an epoch without a seed can no longer get one: more than 256 blocks have passed
    /// since its starting block, or its commitment deadline has been reached.
    function _seedDeadlinePassed(Epoch storage stored) private view returns (bool) {
        return _blockReference() - stored.startBlock > SEED_BLOCKS || block.timestamp >= stored.commitDeadline;
    }

    /// The one rule by which a seed is stored, shared by `fixSeed` and the commitment entry
    /// points. Returns the epoch with its seed fixed; does nothing when it already has one.
    function _fixSeedIfNone(uint256 number) private returns (Epoch storage stored) {
        if (number == 0 || number > latestEpoch) revert EpochNotStarted(number);
        stored = _epochs[number];
        if (stored.seed != bytes32(0)) return stored;
        if (_seedDeadlinePassed(stored)) revert EpochVoid(number);
        if (_blockReference() == stored.startBlock) revert SeedNotAvailable(number);
        bytes32 startingBlockHash = _blockHashAt(stored.startBlock);
        if (startingBlockHash == bytes32(0)) revert StartingBlockHashZero(number);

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

    /// Record `value` under one kind for epoch `number` and extend the epoch's digest with it.
    /// `recorded` is that epoch's set of values of that kind. Nothing is accepted from the
    /// commitment deadline on, a repeat included, so the digest is frozen there.
    function _record(uint256 number, mapping(bytes32 value => bool) storage recorded, bytes1 kind, bytes32 value)
        private
        returns (bool added, bytes32 digest)
    {
        Epoch storage stored = _fixSeedIfNone(number);
        if (block.timestamp >= stored.commitDeadline) revert WorkWindowClosed(number, stored.commitDeadline);
        if (recorded[value]) return (false, stored.digest);
        recorded[value] = true;
        digest = keccak256(abi.encodePacked(stored.digest, kind, value));
        stored.digest = digest;
        return (true, digest);
    }

    /// The era of the epoch that takes `place` among seeded epochs, both counted from 1.
    function _eraOfPlace(uint256 place) private view returns (uint256) {
        return (place - 1) / eraLength + 1;
    }

    function _initialDigest(uint256 number) private view returns (bytes32) {
        return keccak256(abi.encodePacked("PERP-digest", block.chainid, address(this), number));
    }
}
