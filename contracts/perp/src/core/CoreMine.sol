// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpChainLayer} from "prrp-chain/PrrpChainLayer.sol";
import {CoreConfiguration} from "./CoreConfiguration.sol";
import {CoreToken} from "./CoreToken.sol";
import {ECDSA} from "@openzeppelin/contracts/utils/cryptography/ECDSA.sol";
import {MessageHashUtils} from "@openzeppelin/contracts/utils/cryptography/MessageHashUtils.sol";

/// @notice The mining contract: mining epochs that start, and get their seed, as a side effect of
/// any call, each seed fixed in a later block from the hash of the epoch's starting block, a
/// budget stored for each epoch under the halving schedule, and the commitments and roots
/// recorded during its work window, and the proofs checked during its proof window, each of which
/// makes its recipient a verified claim, and the reward of each verified claim, which anyone
/// collects once the epoch is final (specification annex `token-and-mining.md`, sections 1.5, 2
/// and 3.1 to 3.8; annex `decentralized-operation.md`, sections 3.1, 4.1, 4.2, 9.2 and 9.3).
///
/// The contract has no owner, role, pause or adjustable value. Its fixed mining parameters
/// are constructor arguments kept in the contract's code, where no call can change them.
///
/// The constructor creates the configured token, so each names the other from the first block: the
/// token is built with this contract as its only mining creator and with the same `B`, `W`, `H`
/// and `t0`, and `token` here is the address that creation returned. No call changes either.
/// The airdrop root and token metadata are handed to the token at construction.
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
/// During an epoch's proof window anyone submits, for any recipient, the result of its delay
/// computation with a proof value and a hint, and the relay tip and payee its commitment was made
/// with. The mine alone decides: it computes the base, the work fingerprint and the commitment
/// itself, looks for the commitment among the epoch's records, tests the candidate prime and
/// checks the proof with the chain's built-in modular exponentiation. A recipient that passes
/// becomes a verified claim of that epoch, at most once, kept in one storage slot.
///
/// An epoch is final once its proof deadline has passed: its count of verified claims can no
/// longer change, and no transaction makes it so. From then on anyone collects the reward of a
/// verified claim, once. The reward is the epoch's stored budget divided by its count, the
/// remainder dropped. The token creates the claim's relay tip, or the whole reward if that is
/// smaller, for the address stored with the claim, and the rest for the recipient. The sender
/// of a collection receives nothing for sending it, and an uncollected reward never expires.
///
/// Several proofs go in one transaction with `proveMany`, and several collections with
/// `collectMany`. Each item succeeds or is skipped by itself and is reported in an event; one
/// item's failure, running out of gas included, never undoes another, and never fails the call
/// or the advance it carried. The mine keeps the items apart by calling itself once for each,
/// with the sender of the transaction passed on, a least and a most amount of gas for an item
/// and a reserve kept back for every item still to report; those figures, the largest number of
/// items and the rule for what a call hands on are the chain layer's.
///
/// One transaction collects, proves and commits with `mine`: advance, then each collection, then
/// one proof, then one direct commitment, each part optional and each item kept apart in the same
/// way. A miner near the end of the work window of the latest epoch `L` sends the commitment for
/// `L`, the proof for `L - 1` and collections for `L - 2` and older. The largest number of
/// collections in one such call is the chain layer's as well.
///
/// The labels in the hashes (`PERP-seed`, `PERP-digest`, `PERP-base`, `PERP-commit`, `PERP-prime`,
/// `PERP-mr`, `PRRP-tip`) are protocol bytes that published test vectors depend on. They are not
/// a token name and must not be changed to match one.
contract CoreMine is PrrpChainLayer {
    /// @notice The fingerprint of the one complete mining configuration that the release's chain
    /// layer approves for a public chain number: the hash of the modulus identifier, `T`, `W`,
    /// `P`, `B`, `H`, `R`, the hint width, the longest path, `t0` and the airdrop root, each as
    /// 32 bytes in that order. The constructor refuses every other set of values there. Zero
    /// would mean that nothing is approved, and a public chain would refuse every deployment.
    function APPROVED_CONFIGURATION() public pure virtual returns (bytes32) {
        return _approvedConfiguration("CoreMine");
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
    uint256 public constant INTERFACE_VERSION = 2;

    /// @notice The kind byte of a record in the commitment digest: a direct commitment, a root.
    bytes1 public constant KIND_DIRECT = 0x00;
    bytes1 public constant KIND_ROOT = 0x01;

    /// @notice The width of a proof's hint in bits: the hint is the two bytes that follow the
    /// statement in the hash that gives the candidate prime.
    uint256 public constant HINT_BITS = 16;

    /// @notice The longest path of a commitment under a root, in sibling hashes. A list given to
    /// `recordLeaves` therefore never holds more than two to the power of this many commitments.
    uint256 public constant MAX_PATH = 24;

    /// @notice The largest number the 88 bits of a stored claim's tip hold. `B` is below it on
    /// every deployment meant for use, where the largest tip is therefore `B`.
    uint256 public constant TIP_BITS_LIMIT = type(uint88).max;

    /// @notice The largest number of entries one page of `claims` holds. Each entry is one read
    /// of storage, so the work of a page is bounded whatever the caller asks for.
    uint256 public constant MAX_CLAIMS_PAGE = 100;

    /// The length in bytes of a value modulo `N`.
    uint256 private constant VALUE_BYTES = 256;
    /// The address of the chain's built-in modular exponentiation.
    uint256 private constant MODEXP = 0x05;
    /// Where the tip and the address to pay begin in the word that holds a claim.
    uint256 private constant CLAIM_TIP_SHIFT = 8;
    uint256 private constant CLAIM_PAID_TO_SHIFT = 96;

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

    /// @notice What the mine holds for a recipient in an epoch: nothing, a verified claim whose
    /// reward has not been collected, or one whose reward has been.
    enum ClaimState {
        None,
        Verified,
        Collected
    }

    /// @notice One entry of `claims`: what `claim` returns for one epoch.
    struct Claim {
        ClaimState state;
        uint256 tip;
        address paidTo;
    }

    /// @notice One proof submission (section 3.6). `result` is `y` and `proofValue` is `π`, each
    /// exactly 256 bytes, most significant byte first, in canonical form. `tip` and `payee` are
    /// the terms the commitment was made with. For a commitment recorded directly `underRoot` is
    /// false and the last three fields are not read; for one under a root they are the root, the
    /// leaf's position and the sibling hashes from the leaf upward.
    struct Proof {
        uint256 number;
        address recipient;
        bytes result;
        bytes proofValue;
        uint16 hint;
        uint256 tip;
        address payee;
        bool underRoot;
        bytes32 root;
        uint256 position;
        bytes32[] path;
        bytes tipAuthorization;
    }

    /// @notice One item of `collectMany`: the epoch and the recipient whose reward is collected.
    struct Collection {
        uint256 number;
        address recipient;
    }

    /// @notice The commitment part of `mine`: a direct commitment for epoch `number`. A part
    /// whose epoch is zero is absent, since epochs are numbered from 1.
    struct Commitment {
        uint256 number;
        bytes32 commitment;
    }

    /// @notice What the contract reports for one mining epoch. `startBlock` is the chain
    /// layer's reference number of the starting block. `seed` is zero while the epoch has no
    /// seed. `digest` is the commitment digest: it starts as the initial digest, every new
    /// direct commitment and root extends it, and it is frozen from the commitment deadline on.
    /// `budget` is the epoch's stored budget in base units, set at the start and never changed.
    /// `count` is the number of verified claims.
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
        uint256 count;
    }

    /// What the contract stores for one mining epoch: the fields of `Epoch` without the two
    /// deadlines, which are the start plus `W` and plus `W + P`. The starting block's reference
    /// number and the start are 64 bits each and share a storage slot with the count of
    /// verified claims.
    struct StoredEpoch {
        uint64 startBlock;
        uint64 start;
        uint64 count;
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

    /// @notice The PRRP token, which this contract's constructor created and which names this
    /// contract as the only address that can create mined PRRP.
    CoreToken public immutable token;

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
    /// A claim is one word: from the lowest bit, 8 bits of state, 88 bits of tip and the 160
    /// bits of the address to pay. Zero is "no claim". It is written when the claim is verified,
    /// and once more, in its state only, when its reward is collected.
    mapping(uint256 number => mapping(address recipient => uint256)) private _claims;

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
    /// `recipient` has a verified claim for epoch `number`: the tip it offered, the address the
    /// tip is to be paid to, and the sender of the proof. The address to pay is a topic, so that
    /// a relayer finds the claims whose tip is owed to it by a filtered query.
    event ClaimVerified(
        uint256 indexed number, address indexed recipient, uint256 tip, address indexed paidTo, address submitter
    );
    /// The reward of `recipient` for epoch `number` was collected by `caller`: `toRecipient` was
    /// created for the recipient and `tipPaid` for `paidTo`, the address stored with the claim.
    /// The two sum to the reward. An amount of zero was not created. Both addresses that can be
    /// paid are topics: every payment to an address is in the events that name it as `recipient`
    /// and in those that name it as `paidTo`.
    event Collected(
        uint256 indexed number,
        address indexed recipient,
        uint256 toRecipient,
        uint256 tipPaid,
        address indexed paidTo,
        address caller
    );

    /// Item `index` of a `proveMany`, a proof for `recipient` in epoch `number`, was skipped and
    /// left nothing behind. `reason` is the first four bytes of the refusal a single `prove`
    /// names for it (`ClaimAlreadyVerified`, `NotInProofWindow`, `CommitmentMissing` and the
    /// others), `ItemGasBelowMinimum` or `PathTooLong` for an item that was not started, and
    /// zero for an item that failed without naming a reason, which is how running out of gas
    /// ends unless the gas ran out inside the built-in operation (`BuiltInOperationFailed`).
    event ProofSkipped(uint256 indexed number, address indexed recipient, uint256 index, bytes4 reason);
    /// Item `index` of a `collectMany`, the reward of `recipient` for epoch `number`, was skipped
    /// and left nothing behind: no creation and no mark. `reason` is read as in `ProofSkipped`;
    /// the refusals of a single `collect` are `EpochNotFinal`, `NoVerifiedClaim` and
    /// `AlreadyCollected`, and a creation the token refused carries the token's reason.
    event CollectionSkipped(uint256 indexed number, address indexed recipient, uint256 index, bytes4 reason);
    /// The commitment part of a `mine`, `commitment` for epoch `number`, was skipped and left
    /// nothing behind. `reason` is read as in `ProofSkipped`; the refusals of a single
    /// `recordCommitment` are `EpochNotStarted`, `SeedNotAvailable`, `EpochVoid` and
    /// `WorkWindowClosed`.
    event CommitmentSkipped(uint256 indexed number, bytes32 indexed commitment, bytes4 reason);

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
    /// The recipient already has a verified claim for the epoch.
    error ClaimAlreadyVerified(uint256 number, address recipient);
    /// A proof arrived while the epoch was not in its proof window.
    error NotInProofWindow(uint256 number, State state);
    /// `tip_above_maximum`: the tip is above `maxTip()`, the first-era budget `B`.
    error TipAboveMaximum(uint256 tip, uint256 maximum);
    /// The result, or the proof value, is not exactly 256 bytes.
    error ResultNot256Bytes(uint256 length);
    error ProofValueNot256Bytes(uint256 length);
    /// The result is not above one, or is above `(N - 1) / 2`.
    error ResultOutOfRange();
    /// The proof value is zero, or is above `(N - 1) / 2`.
    error ProofValueOutOfRange();
    /// `commitment_missing`: the commitment the mine computed from the result, the tip and the
    /// payee is not recorded directly for the epoch, or the root, position and path supplied do
    /// not place it under a recorded root of the epoch.
    error CommitmentMissing(uint256 number, bytes32 commitment);
    /// The base the mine computed is zero or one.
    error BaseZeroOrOne();
    /// The candidate prime the hint gives failed a round of the primality test.
    error CandidateNotPrime(uint256 candidate);
    /// The proof value does not connect the base to the result.
    error ProofEquationNotSatisfied();
    /// The chain's built-in modular exponentiation failed or returned another length.
    error BuiltInOperationFailed();
    /// A collection arrived before the epoch's proof deadline, or for an epoch that is void or
    /// has not started.
    error EpochNotFinal(uint256 number, State state);
    /// The recipient has no verified claim for the epoch.
    error NoVerifiedClaim(uint256 number, address recipient);
    /// The reward of the recipient for the epoch has been collected.
    error AlreadyCollected(uint256 number, address recipient);
    /// A call with several items holds more of them than `maxItems()`. While the chain layer
    /// has not set that limit, every call that carries an item is refused.
    error TooManyItems(uint256 count, uint256 limit);
    /// `proveItem` or `collectItem` was called by an address other than the mine itself.
    error OnlyTheMineItself(address caller);
    /// The reason of a skipped item that was not started: after what the call keeps back for the
    /// items it has still to report, less than the least gas of an item could be given to it.
    error ItemGasBelowMinimum();
    /// The reason of a skipped proof that was not started: its path is longer than `MAX_PATH`.
    error PathTooLong(uint256 length);
    /// A nonzero tip needs the recipient's signature, or the recipient as transaction sender.
    error TipNotAuthorized();
    /// A proof names the zero address as its recipient, which the token cannot pay.
    error ZeroRecipient();

    /// @notice EIP-191 digest signed by the recipient for these exact tip terms. The fixed
    /// label separates this authorization from every other signature made by that key.
    function tipAuthorizationHash(uint256 number, uint256 tip, address payee) public view returns (bytes32) {
        return MessageHashUtils.toEthSignedMessageHash(
            keccak256(abi.encodePacked("PRRP-mine-tip", block.chainid, address(this), number, tip, payee))
        );
    }

    constructor(
        bytes memory modulus_,
        uint256 squarings_,
        uint256 workWindow_,
        uint256 proofWindow_,
        uint256 epochBudget_,
        uint256 eraLength_,
        uint256 primalityRounds_,
        uint256 earliestStart_,
        bytes32 airdropRoot_,
        CoreToken.Metadata memory metadata_
    ) {
        if (modulus_.length != 256) revert ModulusNot256Bytes(modulus_.length);
        bytes32 id = keccak256(modulus_);
        _requireApprovedDeployment(
            _deploymentFingerprint(keccak256(
                abi.encode(
                    id,
                    squarings_,
                    workWindow_,
                    proofWindow_,
                    epochBudget_,
                    eraLength_,
                    primalityRounds_,
                    HINT_BITS,
                    MAX_PATH,
                    earliestStart_,
                    airdropRoot_
                )
            ), metadata_.name, metadata_.symbol, metadata_.airdropCeiling),
            APPROVED_CONFIGURATION()
        );
        _requireMiningConstants();
        if (eraLength_ == 0) revert ZeroEraLength();
        if (!_legacyLocalFixtures()) {
            CoreConfiguration.schedule(epochBudget_, workWindow_, eraLength_, earliestStart_, metadata_.airdropCeiling);
            if (squarings_ == 0 || squarings_ > CoreConfiguration.NATIVE_MAX)
                revert CoreConfiguration.UnsupportedConfiguration("squarings");
            if (proofWindow_ == 0 || proofWindow_ > CoreConfiguration.NATIVE_MAX)
                revert CoreConfiguration.UnsupportedConfiguration("proof_window");
            if (primalityRounds_ != 64) revert CoreConfiguration.UnsupportedConfiguration("primality_rounds");
            if (uint8(modulus_[0]) & 128 == 0 || uint8(modulus_[255]) & 1 == 0)
                revert CoreConfiguration.UnsupportedConfiguration("modulus");
            CoreConfiguration.deadline(earliestStart_ > block.timestamp ? earliestStart_ : block.timestamp,
                workWindow_, proofWindow_);
        }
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
        token = _createToken(epochBudget_, workWindow_, eraLength_, earliestStart_, airdropRoot_, metadata_);
    }

    /// The token this deployment is bound to: created here, with this contract as its only
    /// mining creator and with this contract's `B`, `W`, `H` and `t0`. The token refuses a work
    /// window of zero, a schedule too large to sum and, on a public chain, a configuration its
    /// chain layer does not approve; this deployment then fails as a whole.
    ///
    /// `virtual` only so that a test of something else can build a mine without this token, as
    /// the chain layer's answers are. No contract under `src/` overrides it.
    function _createToken(
        uint256 epochBudget_,
        uint256 workWindow_,
        uint256 eraLength_,
        uint256 earliestStart_,
        bytes32 airdropRoot_,
        CoreToken.Metadata memory metadata_
    ) internal virtual returns (CoreToken) {
        return new CoreToken(address(this), epochBudget_, workWindow_, eraLength_, earliestStart_, airdropRoot_, metadata_);
    }

    function _legacyLocalFixtures() internal view virtual returns (bool) { return false; }

    function _deploymentFingerprint(bytes32 legacy, string memory name_, string memory symbol_, uint256 airdropCeiling_)
        internal pure virtual returns (bytes32)
    {
        return keccak256(abi.encode(legacy, name_, symbol_, airdropCeiling_));
    }

    // ------------------------------------------------------------------ reads

    /// @notice `N` as exactly 256 bytes, most significant byte first.
    function modulus() public view returns (bytes memory) {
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
        reported.count = stored.count;
    }

    /// @notice The largest relay tip a proof may carry: the first-era budget `B`. A local
    /// deployment whose `B` does not fit the 88 bits of a stored tip takes no tip that does not
    /// fit them either, so that no stored tip is ever cut short.
    function maxTip() public view returns (uint256) {
        return epochBudget < TIP_BITS_LIMIT ? epochBudget : TIP_BITS_LIMIT;
    }

    /// @notice Whether epoch `number` is final, and if it is, the reward of each of its verified
    /// claims: its stored budget divided by its count, the remainder dropped, and zero for an
    /// epoch with no verified claim. An epoch is final from its proof deadline on, by the clock
    /// alone. A void epoch and an epoch not yet started are never final. The reward is zero
    /// while the epoch is not final, because its count can still grow.
    function rewardOf(uint256 number) external view returns (bool isFinal, uint256 reward) {
        if (stateOf(number) != State.Final) return (false, 0);
        StoredEpoch storage stored = _epochs[number];
        uint256 count = stored.count;
        return (true, count == 0 ? 0 : stored.budget / count);
    }

    /// @notice The claim of `recipient` for epoch `number`: its state, the relay tip it offered
    /// and the address the tip is to be paid to. All zero when there is no claim.
    function claim(uint256 number, address recipient)
        external
        view
        returns (ClaimState state, uint256 tip, address paidTo)
    {
        uint256 stored = _claims[number][recipient];
        state = ClaimState(uint8(stored));
        tip = uint88(stored >> CLAIM_TIP_SHIFT);
        paidTo = address(uint160(stored >> CLAIM_PAID_TO_SHIFT));
    }

    /// @notice The claims of `recipient` for the epochs from `firstEpoch` on, one entry for each
    /// epoch in the order of the epochs: entry `i` is what `claim(firstEpoch + i, recipient)`
    /// returns. A page ends with the latest epoch, so it is empty when `firstEpoch` is after it,
    /// and holds at most `MAX_CLAIMS_PAGE` entries however many are asked for: a client reads on
    /// from the epoch after the last entry it received until a page comes back empty.
    function claims(address recipient, uint256 firstEpoch, uint256 count)
        external
        view
        returns (Claim[] memory page)
    {
        uint256 last = latestEpoch;
        if (firstEpoch > last) return page;
        uint256 left = last - firstEpoch + 1;
        if (count > left) count = left;
        if (count > MAX_CLAIMS_PAGE) count = MAX_CLAIMS_PAGE;
        page = new Claim[](count);
        for (uint256 i = 0; i < count; i++) {
            uint256 stored = _claims[firstEpoch + i][recipient];
            page[i] = Claim(
                ClaimState(uint8(stored)),
                uint88(stored >> CLAIM_TIP_SHIFT),
                address(uint160(stored >> CLAIM_PAID_TO_SHIFT))
            );
        }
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

    /// @notice The largest number of items one `proveMany` or one `collectMany` takes: the chain
    /// layer's constant. Zero while the layer has not set it, and both then refuse every call
    /// that carries an item.
    function maxItems() public pure returns (uint256) {
        return _miningBatchMaxItems();
    }

    /// @notice The gas of one item of a call with several items, from the chain layer: an item is
    /// started only if at least `least` can be given to it, and it is given no more than `most`.
    function itemGas() public pure returns (uint256 least, uint256 most) {
        return (_miningItemMinGas(), _miningItemMaxGas());
    }

    /// @notice What a call with several items keeps back, from the chain layer, for each item it
    /// has still to report: enough to report that item as skipped and to read the next one.
    function itemReserveGas() public pure returns (uint256) {
        return _miningBatchReserveGas();
    }

    /// @notice The largest number of collections one `mine` takes: the chain layer's constant.
    /// Zero while the layer has not set it, and `mine` then refuses every call that carries a
    /// collection.
    function maxCollections() public pure returns (uint256) {
        return _mineMaxCollections();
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

    /// @notice Submit a proof for `proof.recipient` in epoch `proof.number`. Anyone may call, for
    /// any recipient, while the epoch's proof window is open. The mine performs the checks of
    /// section 3.6 in order and refuses on the first failure; a refusal fails the whole call and
    /// undoes the advance it carried. A proof that passes makes the recipient a verified claim of
    /// the epoch and adds one to the epoch's count. The address to pay is the payee when that is
    /// not the zero address; otherwise the sender of this call when the tip is above zero;
    /// otherwise the zero address.
    ///
    /// The call runs advance first, with one check ahead of it: a recipient that already has a
    /// verified claim is refused after that one storage read. Nothing can tell the two orders
    /// apart, because a refused call leaves nothing of its advance behind; a late copy of a proof
    /// only costs its sender less.
    function prove(Proof calldata proof) external {
        if (_claims[proof.number][proof.recipient] != 0) revert ClaimAlreadyVerified(proof.number, proof.recipient);
        _advance();
        _verify(proof, msg.sender);
    }

    /// @notice Collect the reward of `recipient` for epoch `number`. Anyone may call, for any
    /// recipient that has a verified claim, once the epoch is final; the caller receives nothing.
    /// With `R` the epoch's stored budget divided by its count of verified claims, the remainder
    /// dropped, and `paid` the smaller of the claim's tip and `R`, the claim is marked collected
    /// and the token creates `R - paid` for the recipient and `paid` for the address stored with
    /// the claim, each only when it is above zero. When `R` is zero the token is not called.
    ///
    /// The call runs advance first. A collection that is refused, or one of whose creations the
    /// token refuses, fails as a whole: nothing is created, the claim stays as it was, and the
    /// advance the call carried is undone with it.
    function collect(uint256 number, address recipient) external {
        _advance();
        _collect(number, recipient, msg.sender);
    }

    /// @notice Submit several proofs in one transaction, from none to `maxItems()` of them.
    /// Anyone may call. The call runs advance first, and what advance does stands whatever
    /// becomes of the items: sent when a start is due, it starts the epoch.
    ///
    /// Each proof is checked as `prove` checks one and succeeds or is skipped by itself. One
    /// that passes emits `ClaimVerified`, with the sender of this transaction as its submitter
    /// and, for an open tip, as the address to pay. One that is refused, or runs out of gas,
    /// leaves nothing behind and is reported in `ProofSkipped` with its place in the list and
    /// the reason; it never undoes another item, and the call itself still succeeds.
    ///
    /// How the items are kept apart: the mine calls itself once for each item, so that an item's
    /// failure is undone alone. An item is given no more than the most gas of an item, and is
    /// started only if the least gas of an item can be given to it after the call has kept back
    /// its reserve for every item not yet reported, counted with the chain layer's rule for what
    /// a call hands on (at most 63 of every 64 units of gas). A proof whose result or proof value is not 256
    /// bytes, or whose path is longer than `MAX_PATH`, is skipped before it is started, whatever
    /// else is wrong with it, so that reading an item costs no more than the reserve covers.
    function proveMany(Proof[] calldata proofs) external {
        uint256 count = proofs.length;
        _requireItemCount(count);
        _advance();
        for (uint256 i = 0; i < count; i++) {
            Proof calldata proof = proofs[i];
            (bool done, bytes4 reason) = _runProof(proof, count - i);
            if (!done) emit ProofSkipped(proof.number, proof.recipient, i, reason);
        }
    }

    /// @notice Collect, prove and commit in one transaction. Anyone may call, for any recipient.
    /// In order: advance; each of the `collections`, from none to `maxCollections()` of them;
    /// the `proof`; the `commitment`, recorded directly. Each part is optional: a proof or a
    /// commitment whose epoch is zero is absent and is neither run nor reported. A miner that
    /// runs continuously sends, near the end of the work window of the latest epoch `L`, the
    /// commitment for `L`, the proof for `L - 1` and collections for `L - 2` and older; a
    /// collection names its own epoch and recipient and is tied to neither of the other parts.
    ///
    /// What advance does stands whatever becomes of the parts. Sent as the first call after a
    /// commitment deadline, the call starts the next epoch, and a commitment for that epoch is
    /// then skipped with `SeedNotAvailable`, because the epoch has no seed in its starting
    /// block; the start stands, which a refused `recordCommitment` sent alone would undo.
    ///
    /// Each item succeeds or is skipped by itself, exactly as the single entry point for it
    /// would take or refuse it, and none undoes another or fails the call. A collection is
    /// reported in `Collected` or in `CollectionSkipped` with its place in the list, the proof
    /// in `ClaimVerified` or in `ProofSkipped` with a place of zero, and the commitment in
    /// `CommitmentRecorded` or in `CommitmentSkipped`; a commitment already recorded for the
    /// epoch succeeds and emits nothing, as with `recordCommitment`. The sender of this
    /// transaction is the caller of each collection and the submitter of the proof, so an open
    /// tip named in the proof is stored for, and later paid to, that sender.
    ///
    /// The items are kept apart and given gas as the items of `proveMany` are: each is a call
    /// of the mine to itself, started only if the least gas of an item can be given to it
    /// after the reserve for every item still to report is kept back.
    function mine(Commitment calldata commitment, Proof calldata proof, Collection[] calldata collections)
        external
    {
        uint256 count = collections.length;
        uint256 limit = _mineMaxCollections();
        if (count > limit) revert TooManyItems(count, limit);
        _advance();
        // The proof and the commitment are still to report while the collections run.
        uint256 after_ = (proof.number == 0 ? 0 : 1) + (commitment.number == 0 ? 0 : 1);
        bool done;
        bytes4 reason;
        for (uint256 i = 0; i < count; i++) {
            Collection calldata item = collections[i];
            (done, reason) = _runItem(
                abi.encodeCall(this.collectItem, (item.number, item.recipient, msg.sender)), count - i + after_
            );
            if (!done) emit CollectionSkipped(item.number, item.recipient, i, reason);
        }
        if (proof.number != 0) {
            (done, reason) = _runProof(proof, after_);
            if (!done) emit ProofSkipped(proof.number, proof.recipient, 0, reason);
        }
        if (commitment.number != 0) {
            (done, reason) =
                _runItem(abi.encodeCall(this.commitItem, (commitment.number, commitment.commitment)), 1);
            if (!done) emit CommitmentSkipped(commitment.number, commitment.commitment, reason);
        }
    }

    /// @notice Collect several rewards in one transaction, from none to `maxItems()` of them,
    /// each for its own epoch and recipient. Anyone may call; the caller receives nothing. The
    /// call runs advance first, and what advance does stands whatever becomes of the items.
    ///
    /// Each item is collected as `collect` collects one and succeeds or is skipped by itself.
    /// One that is paid emits `Collected`, with the sender of this transaction as its caller.
    /// One that cannot be paid (the epoch is not final, the recipient has no verified claim, or
    /// the reward has been collected), one of whose creations the token refuses, and one that
    /// runs out of gas leave nothing behind, neither a creation nor the collected mark, and are
    /// reported in `CollectionSkipped`; none undoes another item, and the call itself still
    /// succeeds. The items are kept apart and given gas as the items of `proveMany` are.
    function collectMany(Collection[] calldata collections) external {
        uint256 count = collections.length;
        _requireItemCount(count);
        _advance();
        for (uint256 i = 0; i < count; i++) {
            Collection calldata item = collections[i];
            (bool done, bytes4 reason) =
                _runItem(abi.encodeCall(this.collectItem, (item.number, item.recipient, msg.sender)), count - i);
            if (!done) emit CollectionSkipped(item.number, item.recipient, i, reason);
        }
    }

    /// @notice One proof of a call with several items. Only the mine itself may call: it is the
    /// call by which the mine undoes one item alone. `sender` is the sender of the transaction
    /// that carries the item, which the mine passes on because here the caller is the mine. No
    /// advance runs here; the call that carries the item ran it.
    function proveItem(Proof calldata proof, address sender) external {
        if (msg.sender != address(this)) revert OnlyTheMineItself(msg.sender);
        if (_claims[proof.number][proof.recipient] != 0) revert ClaimAlreadyVerified(proof.number, proof.recipient);
        _verify(proof, sender);
    }

    /// @notice One collection of a call with several items. Only the mine itself may call, as
    /// for `proveItem`; `sender` is the sender of the transaction that carries the item.
    function collectItem(uint256 number, address recipient, address sender) external {
        if (msg.sender != address(this)) revert OnlyTheMineItself(msg.sender);
        _collect(number, recipient, sender);
    }

    /// @notice The commitment part of a `mine`. Only the mine itself may call, as for
    /// `proveItem`. No advance runs here; the call that carries the item ran it.
    function commitItem(uint256 number, bytes32 commitment) external {
        if (msg.sender != address(this)) revert OnlyTheMineItself(msg.sender);
        (bool added, bytes32 digest) = _recordAfterAdvance(number, _commitments[number], KIND_DIRECT, commitment);
        if (added) emit CommitmentRecorded(number, commitment, digest);
    }

    // ------------------------------------------------------------------ internals

    /// A call with several items carries no more of them than the chain layer's limit.
    function _requireItemCount(uint256 count) private pure {
        uint256 limit = _miningBatchMaxItems();
        if (count > limit) revert TooManyItems(count, limit);
    }

    /// Run one proof of a call with several items for the sender of the transaction. A proof
    /// whose result or proof value is not 256 bytes, or whose path is longer than `MAX_PATH`, is
    /// not started, so that reading an item costs no more than the reserve covers.
    function _runProof(Proof calldata proof, uint256 unreported) private returns (bool done, bytes4 reason) {
        if (proof.result.length != VALUE_BYTES) return (false, ResultNot256Bytes.selector);
        if (proof.proofValue.length != VALUE_BYTES) return (false, ProofValueNot256Bytes.selector);
        if (proof.path.length > MAX_PATH) return (false, PathTooLong.selector);
        // Bound the new dynamic field before copying it into an isolated item's calldata.
        if (proof.tipAuthorization.length > 65) return (false, TipNotAuthorized.selector);
        return _runItem(abi.encodeCall(this.proveItem, (proof, msg.sender)), unreported);
    }

    /// Run one item as a call of the mine to itself, so that its failure undoes it alone.
    /// `unreported` counts this item and those after it.
    ///
    /// The gas given is what is left above the reserve for every unreported item, and no more
    /// than the most gas of an item. It is also no more than a call can hand on by the chain
    /// layer's rule, which on HyperEVM is the gas left less one unit in every 64: asking for
    /// more would hand on less than was counted, and an item could then start with less than
    /// the least gas of an item. When the amount is below that least, the item is not started.
    ///
    /// Of a failed item's reply only the first word is read, whatever its length.
    function _runItem(bytes memory item, uint256 unreported) private returns (bool done, bytes4 reason) {
        uint256 keep = _miningBatchReserveGas() * unreported;
        uint256 left = gasleft();
        uint256 given = left > keep ? left - keep : 0;
        uint256 handedOn = _callGasHandedOn(left);
        if (given > handedOn) given = handedOn;
        uint256 most = _miningItemMaxGas();
        if (given > most) given = most;
        if (given < _miningItemMinGas()) return (false, ItemGasBelowMinimum.selector);
        assembly ("memory-safe") {
            done := call(given, address(), 0, add(item, 0x20), mload(item), 0, 0x20)
            if iszero(done) { if gt(returndatasize(), 3) { reason := shl(224, shr(224, mload(0))) } }
        }
    }

    /// A collection after advance (section 3.7). `caller` is the sender of the collecting
    /// transaction.
    function _collect(uint256 number, address recipient, address caller) private {
        State state = stateOf(number);
        if (state != State.Final) revert EpochNotFinal(number, state);
        uint256 stored = _claims[number][recipient];
        if (uint8(stored) == uint8(ClaimState.None)) revert NoVerifiedClaim(number, recipient);
        if (uint8(stored) != uint8(ClaimState.Verified)) revert AlreadyCollected(number, recipient);
        _claims[number][recipient] = (stored & ~uint256(type(uint8).max)) | uint256(ClaimState.Collected);

        StoredEpoch storage epoch_ = _epochs[number];
        // The recipient's own claim is counted, so the count is not zero.
        uint256 reward = epoch_.budget / epoch_.count;
        uint256 tip = uint88(stored >> CLAIM_TIP_SHIFT);
        uint256 paid = tip < reward ? tip : reward;
        address paidTo = address(uint160(stored >> CLAIM_PAID_TO_SHIFT));
        if (reward != paid) token.mint(recipient, reward - paid);
        if (paid != 0) token.mint(paidTo, paid);
        emit Collected(number, recipient, reward - paid, paid, paidTo, caller);
    }

    /// Steps 1 to 10 of section 3.6 for a recipient that has no claim yet, after advance.
    /// `submitter` is the sender of the proving transaction.
    function _verify(Proof calldata proof, address submitter) private {
        uint256 number = proof.number;
        State state = stateOf(number);
        if (state != State.ProofWindow) revert NotInProofWindow(number, state);
        if (proof.recipient == address(0)) revert ZeroRecipient();
        // Tested here, before the tip is stored in 88 bits: `maximum` fits them.
        uint256 tip = proof.tip;
        uint256 maximum = maxTip();
        if (tip > maximum) revert TipAboveMaximum(tip, maximum);

        if (tip != 0 && submitter != proof.recipient) {
            (address signer, ECDSA.RecoverError problem,) = ECDSA.tryRecoverCalldata(
                tipAuthorizationHash(number, tip, proof.payee), proof.tipAuthorization
            );
            if (problem != ECDSA.RecoverError.NoError || signer == address(0) || signer != proof.recipient) {
                revert TipNotAuthorized();
            }
        }

        _checkProof(proof);

        address paidTo = proof.payee;
        if (paidTo == address(0) && tip != 0) paidTo = submitter;
        _claims[number][proof.recipient] = uint256(ClaimState.Verified) | (tip << CLAIM_TIP_SHIFT)
            | (uint256(uint160(paidTo)) << CLAIM_PAID_TO_SHIFT);
        _epochs[number].count += 1;
        emit ClaimVerified(number, proof.recipient, tip, paidTo, submitter);
    }

    /// Steps 2 to 9 of section 3.6 after the tip: the two values' lengths and ranges, the
    /// commitment, the base, the candidate prime and its test, and the proof equation.
    function _checkProof(Proof calldata proof) private view {
        if (proof.result.length != VALUE_BYTES) revert ResultNot256Bytes(proof.result.length);
        if (proof.proofValue.length != VALUE_BYTES) revert ProofValueNot256Bytes(proof.proofValue.length);
        bytes memory y = proof.result;
        bytes memory pi = proof.proofValue;
        bytes memory n = modulus();
        bytes memory half = _half();
        if (_below(y, 2) || _greater(y, half)) revert ResultOutOfRange();
        if (_below(pi, 1) || _greater(pi, half)) revert ProofValueOutOfRange();

        _requireCommitted(proof, y);

        bytes32 seed = _epochs[proof.number].seed;
        bytes memory g = _base(proof.number, seed, proof.recipient, n, half);
        uint256 prime = _candidatePrime(proof.number, seed, proof.recipient, g, y, proof.hint);
        _requirePrime(prime);
        // q = 2^T mod l, a = pi^l mod N, b = g^q mod N, z = a * b mod N.
        bytes memory a = _modexp(pi, abi.encodePacked(prime), n);
        bytes memory b = _modexp(g, abi.encodePacked(_modexpWord(2, squarings, prime)), n);
        bytes memory z = _modexp(_product(a, b), hex"01", n);
        if (!_equal(z, y) && !_equal(z, _minus(n, y))) revert ProofEquationNotSatisfied();
    }

    /// Step 3: the work fingerprint `w` from the epoch, the recipient and the result, the
    /// commitment `c` from `w`, the tip and the payee, and `c` on record for the epoch, directly
    /// or under a recorded root by the position and path supplied.
    function _requireCommitted(Proof calldata proof, bytes memory y) private view {
        uint256 number = proof.number;
        bytes32 fingerprint =
            keccak256(abi.encodePacked("PERP-commit", block.chainid, address(this), number, proof.recipient, y));
        bytes32 commitment = keccak256(abi.encodePacked("PRRP-tip", fingerprint, proof.tip, proof.payee));
        if (proof.underRoot) {
            (bool readable, bytes32 root) = _rootOfPath(commitment, proof.position, proof.path);
            if (readable && root == proof.root && _roots[number][root]) return;
        } else if (_commitments[number][commitment]) {
            return;
        }
        revert CommitmentMissing(number, commitment);
    }

    /// Step 4, the base `g` of section 3.4: a hash of the statement expanded to nine blocks, the
    /// 288 bytes reduced and squared modulo `N`, in canonical form. No part comes from the caller.
    function _base(uint256 number, bytes32 seed, address recipient, bytes memory n, bytes memory half)
        private
        view
        returns (bytes memory g)
    {
        bytes32 h = keccak256(
            abi.encodePacked("PERP-base", block.chainid, address(this), modulusId, number, seed, squarings, recipient)
        );
        bytes memory wide = new bytes(288);
        for (uint256 i = 0; i < 9; i++) {
            bytes32 part = keccak256(abi.encodePacked(h, i));
            assembly ("memory-safe") {
                mstore(add(add(wide, 0x20), shl(5, i)), part)
            }
        }
        // The built-in operation reduces the 288 bytes modulo N before it squares them.
        g = _modexp(wide, hex"02", n);
        if (_greater(g, half)) g = _minus(n, g);
        if (_below(g, 2)) revert BaseZeroOrOne();
    }

    /// Step 5: the hash of the whole statement and the hint, with its top bit and its two lowest
    /// bits set.
    function _candidatePrime(
        uint256 number,
        bytes32 seed,
        address recipient,
        bytes memory g,
        bytes memory y,
        uint16 hint
    ) private view returns (uint256) {
        bytes memory statement =
            abi.encodePacked("PERP-prime", block.chainid, address(this), modulusId, number, seed, squarings, recipient);
        return uint256(keccak256(abi.encodePacked(statement, g, y, hint))) | (1 << 255) | 3;
    }

    /// Step 6: `R` rounds of the Miller-Rabin test, numbered from 0. Because the two lowest bits
    /// of the candidate are one, each round is a single check: the round's test value raised to
    /// `(l - 1) / 2` modulo `l` is 1 or `l - 1`.
    function _requirePrime(uint256 prime) private view {
        uint256 rounds = primalityRounds;
        // The top bit of the candidate is set, so the subtraction does not wrap.
        uint256 last = prime - 1;
        uint256 exponent = prime >> 1;
        for (uint256 round = 0; round < rounds; round++) {
            uint256 power = _modexpWord(_testValue(prime, round), exponent, prime);
            if (power != 1 && power != last) revert CandidateNotPrime(prime);
        }
    }

    /// The test value of one round for a candidate `l`: `2 + (U mod (l - 3))`, where `U` is the
    /// 512-bit number made of `hash("PERP-mr" ‖ l ‖ round ‖ 0x00)` and the same hash with a last
    /// byte of `0x01`, never cut to 256 bits. `internal` only so that a test can compare it with
    /// the published vectors; no contract under `src/` calls it from outside this one.
    function _testValue(uint256 prime, uint256 round) internal pure returns (uint256 testValue) {
        uint256 high;
        uint256 low;
        assembly ("memory-safe") {
            // The label, the candidate, the round and a last byte: 7 + 32 + 32 + 1 bytes.
            let input := mload(0x40)
            mstore(input, "PERP-mr")
            mstore(add(input, 7), prime)
            mstore(add(input, 39), round)
            mstore8(add(input, 71), 0x00)
            high := keccak256(input, 72)
            mstore8(add(input, 71), 0x01)
            low := keccak256(input, 72)
        }
        // U = high * 2^256 + low, and 2^256 is congruent to 2^256 - range modulo range. The top
        // bit of the candidate is set, so the range is not zero and nothing here wraps but the
        // subtraction from zero, which is meant to.
        unchecked {
            uint256 range = prime - 3;
            testValue = 2 + addmod(mulmod(high, 0 - range, range), low, range);
        }
    }

    /// The built-in modular exponentiation with a modulus of 256 bytes: it must succeed and
    /// return exactly 256 bytes. Internal only for the test harness; no deployed
    /// entry point exposes arbitrary modular-exponentiation operands.
    function _modexp(bytes memory base, bytes memory exponent, bytes memory modulus_)
        internal
        view
        returns (bytes memory result)
    {
        result = new bytes(VALUE_BYTES);
        bool answered;
        uint256 size;
        assembly ("memory-safe") {
            // Only the result survives this call. Temporary input starts after
            // that allocation, leaving the allocator and all live inputs/outputs
            // intact. No Solidity allocation occurs before the staticcall ends.
            let input := mload(0x40)
            mstore(input, mload(base))
            mstore(add(input, 0x20), mload(exponent))
            mstore(add(input, 0x40), mload(modulus_))
            let cursor := add(input, 0x60)
            mcopy(cursor, add(base, 0x20), mload(base))
            cursor := add(cursor, mload(base))
            mcopy(cursor, add(exponent, 0x20), mload(exponent))
            cursor := add(cursor, mload(exponent))
            mcopy(cursor, add(modulus_, 0x20), mload(modulus_))
            let length := sub(add(cursor, mload(modulus_)), input)
            answered := staticcall(gas(), MODEXP, input, length, add(result, 0x20), VALUE_BYTES)
            size := returndatasize()
        }
        if (!answered || size != VALUE_BYTES) revert BuiltInOperationFailed();
    }

    /// The built-in modular exponentiation on three 32-byte numbers.
    function _modexpWord(uint256 base, uint256 exponent, uint256 modulus_) private view returns (uint256 result) {
        bool answered;
        uint256 size;
        assembly ("memory-safe") {
            let input := mload(0x40)
            mstore(input, 0x20)
            mstore(add(input, 0x20), 0x20)
            mstore(add(input, 0x40), 0x20)
            mstore(add(input, 0x60), base)
            mstore(add(input, 0x80), exponent)
            mstore(add(input, 0xa0), modulus_)
            answered := staticcall(gas(), MODEXP, input, 0xc0, 0, 0x20)
            size := returndatasize()
            result := mload(0)
        }
        if (!answered || size != 0x20) revert BuiltInOperationFailed();
    }

    /// `(N - 1) / 2` as 256 bytes: `N`, which is odd, halved with the remainder dropped.
    function _half() private view returns (bytes memory) {
        return abi.encodePacked(
            _n0 >> 1,
            (_n0 << 255) | (_n1 >> 1),
            (_n1 << 255) | (_n2 >> 1),
            (_n2 << 255) | (_n3 >> 1),
            (_n3 << 255) | (_n4 >> 1),
            (_n4 << 255) | (_n5 >> 1),
            (_n5 << 255) | (_n6 >> 1),
            (_n6 << 255) | (_n7 >> 1)
        );
    }

    // The functions below read numbers of exactly 256 bytes, most significant byte first, as
    // eight words. Every loop runs eight times.

    /// Whether `x` is below `bound`, a number that fits one word.
    function _below(bytes memory x, uint256 bound) private pure returns (bool below) {
        assembly ("memory-safe") {
            let upper := 0
            for { let at := 0x20 } lt(at, 0x100) { at := add(at, 0x20) } { upper := or(upper, mload(add(x, at))) }
            below := and(iszero(upper), lt(mload(add(x, 0x100)), bound))
        }
    }

    /// Whether `x` is above `y`.
    function _greater(bytes memory x, bytes memory y) private pure returns (bool greater) {
        assembly ("memory-safe") {
            for { let at := 0x20 } lt(at, 0x120) { at := add(at, 0x20) } {
                let a := mload(add(x, at))
                let b := mload(add(y, at))
                if iszero(eq(a, b)) {
                    greater := gt(a, b)
                    break
                }
            }
        }
    }

    function _equal(bytes memory x, bytes memory y) private pure returns (bool) {
        return keccak256(x) == keccak256(y);
    }

    /// `x - y`, for `x` not below `y`.
    function _minus(bytes memory x, bytes memory y) private pure returns (bytes memory difference) {
        difference = new bytes(VALUE_BYTES);
        assembly ("memory-safe") {
            let borrow := 0
            for { let at := 0x100 } gt(at, 0) { at := sub(at, 0x20) } {
                let a := mload(add(x, at))
                let b := mload(add(y, at))
                mstore(add(difference, at), sub(sub(a, b), borrow))
                borrow := or(lt(a, b), and(eq(a, b), borrow))
            }
        }
    }

    /// `x * y` as 512 bytes, for two numbers of 256 bytes: the schoolbook product over words.
    /// The EVM multiplies modulo a number of one word at most, so the product is formed here and
    /// the built-in operation reduces it modulo `N`.
    function _product(bytes memory x, bytes memory y) private pure returns (bytes memory product) {
        product = new bytes(2 * VALUE_BYTES);
        assembly ("memory-safe") {
            // Word `i` of a number, counted from zero at the least significant, lies `i` words
            // before its last word.
            let lastOfX := add(x, 0x100)
            let lastOfY := add(y, 0x100)
            let lastOfProduct := add(product, 0x200)
            for { let i := 0 } lt(i, 8) { i := add(i, 1) } {
                let a := mload(sub(lastOfX, shl(5, i)))
                let carry := 0
                for { let j := 0 } lt(j, 8) { j := add(j, 1) } {
                    let b := mload(sub(lastOfY, shl(5, j)))
                    // The two words of a * b.
                    let low := mul(a, b)
                    let wrapped := mulmod(a, b, not(0))
                    let high := sub(sub(wrapped, low), lt(wrapped, low))
                    // Add what the place holds and the carry; the sum never passes two words.
                    let at := sub(lastOfProduct, shl(5, add(i, j)))
                    let held := mload(at)
                    low := add(low, held)
                    high := add(high, lt(low, held))
                    low := add(low, carry)
                    high := add(high, lt(low, carry))
                    mstore(at, low)
                    carry := high
                }
                mstore(sub(lastOfProduct, shl(5, add(i, 8))), carry)
            }
        }
    }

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
        // Refuse before persisting an unrepresentable native timestamp/deadline.
        CoreConfiguration.deadline(block.timestamp, workWindow, proofWindow);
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

    /// Run advance, then record. A refusal fails the whole call, and what advance did in it is
    /// undone with it.
    function _record(uint256 number, mapping(bytes32 value => bool) storage recorded, bytes1 kind, bytes32 value)
        private
        returns (bool added, bytes32 digest)
    {
        _advance();
        return _recordAfterAdvance(number, recorded, kind, value);
    }

    /// Record `value` under one kind for epoch `number` and extend the epoch's digest with it.
    /// `recorded` is that epoch's set of values of that kind. Nothing is accepted from the
    /// commitment deadline on, a repeat included, so the digest is frozen there.
    function _recordAfterAdvance(
        uint256 number,
        mapping(bytes32 value => bool) storage recorded,
        bytes1 kind,
        bytes32 value
    ) private returns (bool added, bytes32 digest) {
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
