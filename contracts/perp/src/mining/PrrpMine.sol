// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {TestnetRelease} from "../release/TestnetRelease.sol";

/// @notice The mining contract: mining epochs that anyone can start, each with a seed fixed in a
/// later block from the hash of its starting block
/// (specification annex `token-and-mining.md`, sections 2, 3.1 and 3.2).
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
/// The labels in the hashes (`PERP-seed`, `PERP-digest`) are protocol bytes that published test
/// vectors depend on. They are not a token name and must not be changed to match one.
contract PrrpMine is TestnetRelease {
    /// @notice The fingerprint of the constructor values this release approves for a public
    /// chain. Zero: nothing is approved yet, so a public chain refuses every deployment.
    bytes32 public constant APPROVED_CONFIGURATION = bytes32(0);

    /// @notice A seed can be fixed only while the chain still returns the starting block's hash:
    /// in the 256 blocks after it.
    uint256 public constant SEED_BLOCKS = 256;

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
    /// no seed. `digest` is the commitment digest; nothing in this contract updates it yet.
    struct Epoch {
        uint256 startBlock;
        uint256 start;
        uint256 commitDeadline;
        uint256 proofDeadline;
        bytes32 prevSeed;
        bytes32 prevDigest;
        bytes32 seed;
        bytes32 digest;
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

    event EpochStarted(
        uint256 indexed number, uint256 startBlock, uint256 start, uint256 commitDeadline, uint256 proofDeadline
    );
    event SeedFixed(uint256 indexed number, bytes32 seed);

    error ModulusNot256Bytes(uint256 length);
    error BeforeEarliestStart(uint256 time, uint256 earliestStart);
    error WorkWindowOpen(uint256 number, uint256 commitDeadline);
    error EpochNotStarted(uint256 number);
    /// `seed_not_available`: the call arrived in the epoch's starting block.
    error SeedNotAvailable(uint256 number);
    /// `epoch_void`.
    error EpochVoid(uint256 number);
    error StartingBlockHashZero(uint256 number);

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
            APPROVED_CONFIGURATION
        );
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

    /// @notice The state of epoch `number` at the executing block.
    function stateOf(uint256 number) public view returns (State) {
        if (number == 0 || number > latestEpoch) return State.NotStarted;
        Epoch storage stored = _epochs[number];
        if (stored.seed == bytes32(0)) return _seedDeadlinePassed(stored) ? State.Void : State.SeedPending;
        if (block.timestamp < stored.commitDeadline) return State.WorkWindow;
        if (block.timestamp < stored.proofDeadline) return State.ProofWindow;
        return State.Final;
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
        started.startBlock = block.number;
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
        emit EpochStarted(number, started.startBlock, started.start, started.commitDeadline, started.proofDeadline);
    }

    /// @notice Fix the seed of epoch `number` from the hash of its starting block. Anyone may
    /// call, in a block later than the starting block, while that block's hash can still be read
    /// and before the commitment deadline. For an epoch that already has its seed the call
    /// succeeds and changes nothing: it stores nothing, does not count again and emits no event.
    function fixSeed(uint256 number) external {
        if (number == 0 || number > latestEpoch) revert EpochNotStarted(number);
        Epoch storage stored = _epochs[number];
        if (stored.seed != bytes32(0)) return;
        if (_seedDeadlinePassed(stored)) revert EpochVoid(number);
        if (block.number == stored.startBlock) revert SeedNotAvailable(number);
        bytes32 startingBlockHash = blockhash(stored.startBlock);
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

    // ------------------------------------------------------------------ internals

    /// Whether an epoch without a seed can no longer get one: more than 256 blocks have passed
    /// since its starting block, or its commitment deadline has been reached.
    function _seedDeadlinePassed(Epoch storage stored) private view returns (bool) {
        return block.number - stored.startBlock > SEED_BLOCKS || block.timestamp >= stored.commitDeadline;
    }

    function _initialDigest(uint256 number) private view returns (bytes32) {
        return keccak256(abi.encodePacked("PERP-digest", block.chainid, address(this), number));
    }
}
