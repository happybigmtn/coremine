// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {CoreConfiguration} from "./CoreConfiguration.sol";
import {ERC20} from "@openzeppelin/contracts/token/ERC20/ERC20.sol";
import {ECDSA} from "@openzeppelin/contracts/utils/cryptography/ECDSA.sol";
import {EIP712} from "@openzeppelin/contracts/utils/cryptography/EIP712.sol";
import {PrrpChainLayer} from "prrp-chain/PrrpChainLayer.sol";

/// @notice A configured 18-decimal mining token with no transfer fee, no rebase and no callback
/// (specification annex `token-and-mining.md`, sections 1.1 to 1.4).
///
/// PRRP is created in two ways only, each with its own lifetime counter that destroying PRRP
/// never lowers, so total supply is always `minedTotal + airdroppedTotal` less what was destroyed.
///
/// One address, given to the constructor, can create mined PRRP: the mining contract. No function
/// changes it, and the token has no owner, role, pause or blocklist. Everything it creates is
/// counted in `minedTotal`.
///
/// Anyone can have the airdrop entitlement of a listed address created for that address, once, by
/// a Merkle proof (`claimAirdrop`). The list is the root `airdropRoot`, a constructor value kept
/// in the token's code that no function changes, so no key and no distributor is involved. Claims
/// are accepted from `earliestStart` while the mining contract reports the first era; from the
/// first seeded epoch of the second era every claim is refused and what was not claimed is never
/// created. Everything claimed is counted in `airdroppedTotal`, which never passes
/// `AIRDROP_CEILING`. The mining contract has no part in this path beyond reporting its era.
///
/// The token enforces the emission schedule by its own clock, whatever its creator asks for. Time
/// since `earliestStart` (`t0`) is cut into work windows of `workWindow` (`W`) seconds. Window `i`,
/// counting from 1, has budget `epochBudget` (`B`) halved `floor((i - 1) / eraLength)` times, the
/// remainder dropped each time; `eraLength` (`H`) windows make an era, and windows after the
/// seventy-sixth era have no budget. At any time the mined ceiling is the sum of the budgets of
/// the whole windows elapsed, and a creation is refused unless `minedTotal` stays within it.
///
/// A holder can approve a spender by signature (EIP-2612 `permit`), so that an approval needs no
/// transaction from the holder, and can destroy its own PRRP.
///
/// Balances, allowances, signature recovery and the signing domain come from OpenZeppelin
/// Contracts v5.7.0 (MIT licence; the notice is kept with the library's sources).
contract CoreToken is ERC20, EIP712, PrrpChainLayer {
    struct Metadata { string name; string symbol; uint256 airdropCeiling; }

    /// @notice The fingerprint of the schedule the release's chain layer approves for a public
    /// chain number: the hash of `B`, `W`, `H`, `t0` and the airdrop root, each as 32 bytes in
    /// that order, then bound to the token name, symbol and airdrop ceiling. These are
    /// checked against the build's approved deployment configuration. The
    /// creator is not part of it: it is the address of a mine that does not exist until it is
    /// deployed, and no release can name it in advance. Zero would mean that nothing is approved.
    function APPROVED_CONFIGURATION() public pure virtual returns (bytes32) {
        return _approvedConfiguration("CoreToken");
    }

    /// @notice The last era whose windows have a budget.
    uint256 public constant LAST_ERA = 76;
    /// @notice The deployment's immutable lifetime ceiling of `airdroppedTotal`, in minor units.
    uint256 public immutable AIRDROP_CEILING;
    /// @notice The most sibling hashes the path of an airdrop claim may have.
    uint256 public constant AIRDROP_LONGEST_PATH = 32;

    /// @notice The only address that can create mined PRRP.
    address public immutable creator;
    /// @notice `B`: the budget of each work window of the first era, in base units.
    uint256 public immutable epochBudget;
    /// @notice `W`: the work-window length in seconds.
    uint256 public immutable workWindow;
    /// @notice `H`: the era length in work windows. The budget halves from one era to the next.
    uint256 public immutable eraLength;
    /// @notice `t0`: the earliest time at which mining may start.
    uint256 public immutable earliestStart;

    /// @notice Everything the creator has ever created. Destroying PRRP does not lower it.
    uint256 public minedTotal;

    /// @notice The Merkle root of the list of airdrop entitlements. No function changes it.
    bytes32 public immutable airdropRoot;
    /// @notice Everything ever created by airdrop claims. Destroying PRRP does not lower it.
    uint256 public airdroppedTotal;
    /// @notice Whether the airdrop entitlement of each account has been created.
    mapping(address account => bool) public airdropClaimed;

    /// @notice The next nonce a signed approval by each holder must carry.
    mapping(address holder => uint256) public nonces;

    bytes32 private constant PERMIT_TYPEHASH =
        keccak256("Permit(address owner,address spender,uint256 value,uint256 nonce,uint256 deadline)");

    error ZeroCreator();
    error ZeroWorkWindow();
    error ZeroEraLength();
    error ScheduleTooLarge();
    error NotCreator(address caller);
    error MintBeforeFirstWindowEnds(uint256 time);
    error MintAboveCeiling(uint256 minedTotalAfter, uint256 ceiling);
    error PermitExpired(uint256 deadline);
    error PermitSignerMismatch(address signer, address owner);
    /// `airdrop_already_claimed`: the entitlement of this account has been created.
    /// `airdrop_closed`: the earliest start has not come, or the second era has begun.
    error AirdropClosed();
    error AirdropAlreadyClaimed(address account);
    /// `airdrop_not_entitled`: the leaf of this account and amount is not under the root by the
    /// position and path supplied.
    error AirdropNotEntitled();
    /// The claim would take the airdropped total past its ceiling. No list whose entitlements sum
    /// to the ceiling or less can cause it, and the specification names no code for it.
    error AirdropAboveCeiling(uint256 amount, uint256 remaining);

    /// @notice The airdrop entitlement of `account`, `amount`, was created.
    event AirdropClaimed(address indexed account, uint256 amount);

    constructor(
        address creator_,
        uint256 epochBudget_,
        uint256 workWindow_,
        uint256 eraLength_,
        uint256 earliestStart_,
        bytes32 airdropRoot_,
        Metadata memory metadata_
    ) ERC20(metadata_.name, metadata_.symbol) EIP712(metadata_.name, "1") {
        _requireApprovedDeployment(
            _deploymentFingerprint(keccak256(abi.encode(epochBudget_, workWindow_, eraLength_, earliestStart_, airdropRoot_)), metadata_.name, metadata_.symbol, metadata_.airdropCeiling),
            APPROVED_CONFIGURATION()
        );
        if (creator_ == address(0)) revert ZeroCreator();
        if (workWindow_ == 0) revert ZeroWorkWindow();
        if (eraLength_ == 0) revert ZeroEraLength();
        // Every ceiling is below 2 x B x H, so no later sum can overflow. It also keeps B below
        // 2^255, which `_onesIn` relies on.
        if (epochBudget_ > type(uint256).max / 2 / eraLength_) revert ScheduleTooLarge();
        if (!_legacyLocalFixtures()) {
            CoreConfiguration.schedule(epochBudget_, workWindow_, eraLength_, earliestStart_, metadata_.airdropCeiling);
        }
        creator = creator_;
        epochBudget = epochBudget_;
        workWindow = workWindow_;
        eraLength = eraLength_;
        earliestStart = earliestStart_;
        airdropRoot = airdropRoot_;
        AIRDROP_CEILING = metadata_.airdropCeiling;
    }

    /// Only the fixed PRRP adapter overrides this for its inherited local fixtures.
    /// Generic deployments cannot enable the exception through metadata or arguments.
    function _legacyLocalFixtures() internal view virtual returns (bool) { return false; }

    function _deploymentFingerprint(bytes32 legacy, string memory name_, string memory symbol_, uint256 airdropCeiling_)
        internal pure virtual returns (bytes32)
    {
        return keccak256(abi.encode(legacy, name_, symbol_, airdropCeiling_));
    }

    /// @notice The most mined PRRP that may ever have been created by the current time.
    function minedCeiling() public view returns (uint256) {
        if (block.timestamp < earliestStart) return 0;
        uint256 windows = (block.timestamp - earliestStart) / workWindow;
        uint256 wholeEras = windows / eraLength;
        if (wholeEras >= LAST_ERA) return eraLength * _sumOfFirstHalvings(LAST_ERA);
        return eraLength * _sumOfFirstHalvings(wholeEras) + (windows % eraLength) * (epochBudget >> wholeEras);
    }

    /// @notice Create `amount` of mined PRRP for `to`. Only the creator, only once a whole work
    /// window has passed since `earliestStart`, and only up to the mined ceiling.
    function mint(address to, uint256 amount) external {
        if (msg.sender != creator) revert NotCreator(msg.sender);
        uint256 ceiling = minedCeiling();
        if (ceiling == 0) revert MintBeforeFirstWindowEnds(block.timestamp);
        uint256 minedTotalAfter = minedTotal + amount;
        if (minedTotalAfter > ceiling) revert MintAboveCeiling(minedTotalAfter, ceiling);
        minedTotal = minedTotalAfter;
        _mint(to, amount);
    }

    /// @notice Create the airdrop entitlement of `account`: exactly `amount`, for `account` and
    /// nobody else, once. Anyone may call, and the caller receives nothing. `position` and `path`
    /// place the leaf of `account` and `amount` under `airdropRoot`.
    ///
    /// The checks run in this order: the time is at or after `earliestStart`; the mine reports
    /// the first era; `account` has not claimed; the leaf is under the root; the airdropped total
    /// stays within `AIRDROP_CEILING`.
    function claimAirdrop(address account, uint256 amount, uint256 position, bytes32[] calldata path) external {
        if (block.timestamp < earliestStart) revert AirdropClosed();
        if (!_mineReportsFirstEra()) revert AirdropClosed();
        if (airdropClaimed[account]) revert AirdropAlreadyClaimed(account);
        (bool readable, bytes32 root) = _airdropRootFrom(account, amount, position, path);
        if (!readable || root != airdropRoot) revert AirdropNotEntitled();
        // The counter never passes the ceiling, so the subtraction cannot underflow, and an amount
        // of any size is compared without an addition that could overflow.
        uint256 remaining = AIRDROP_CEILING - airdroppedTotal;
        if (amount > remaining) revert AirdropAboveCeiling(amount, remaining);
        airdropClaimed[account] = true;
        airdroppedTotal += amount;
        _mint(account, amount);
        emit AirdropClaimed(account, amount);
    }

    /// @notice Destroy `amount` of the caller's own PRRP. Nobody can destroy another holder's.
    function burn(uint256 amount) external {
        _burn(msg.sender, amount);
    }

    /// @notice Set `spender`'s allowance over `owner`'s PRRP to `value`, on `owner`'s signature.
    /// Anyone may deliver the signature. It is good once, until `deadline`.
    function permit(address owner, address spender, uint256 value, uint256 deadline, uint8 v, bytes32 r, bytes32 s)
        external
    {
        if (block.timestamp > deadline) revert PermitExpired(deadline);
        bytes32 digest =
            _hashTypedDataV4(keccak256(abi.encode(PERMIT_TYPEHASH, owner, spender, value, nonces[owner]++, deadline)));
        address recovered = ECDSA.recover(digest, v, r, s);
        if (recovered != owner) revert PermitSignerMismatch(recovered, owner);
        _approve(owner, spender, value);
    }

    /// @notice The EIP-712 domain separator signed approvals are bound to.
    function DOMAIN_SEPARATOR() external view returns (bytes32) {
        return _domainSeparatorV4();
    }

    /// @dev Whether the mining contract's `currentEra()` answers 1: the one read the token makes
    /// of its creator. The mine reports 1 before any seed has been fixed and afterwards the era of
    /// the most recently seeded epoch. The read cannot change state, and a creator that fails to
    /// answer, or answers with anything but one word, has not reported the first era.
    function _mineReportsFirstEra() private view returns (bool) {
        (bool answered, bytes memory answer) = creator.staticcall(abi.encodeWithSignature("currentEra()"));
        return answered && answer.length == 32 && abi.decode(answer, (uint256)) == 1;
    }

    /// @dev The root that the leaf of `account` and `amount` reaches by `position` and `path`, the
    /// sibling hashes from the leaf upward. Bit `k` of the position says whether the node held at
    /// level `k` is the left one (0) or the right one (1). Not `readable`, with no
    /// root, when the path has more than 32 siblings or the position has a bit beyond the path:
    /// said beside the root and not by a value of it, so that no compiled root, zero included,
    /// can be reached by a path that was not read.
    ///
    /// A leaf is hashed with the prefix 0x00 and an inner node with 0x01. Without them an inner
    /// node whose left child is the label and an account would be, byte for byte, a leaf.
    function _airdropRootFrom(address account, uint256 amount, uint256 position, bytes32[] calldata path)
        private
        pure
        returns (bool readable, bytes32 node)
    {
        uint256 siblings = path.length;
        if (siblings > AIRDROP_LONGEST_PATH || position >> siblings != 0) return (false, bytes32(0));
        readable = true;
        node = keccak256(abi.encodePacked(bytes1(0x00), "PRRP-airdrop", account, amount));
        for (uint256 level = 0; level < siblings; level++) {
            node = (position >> level) & 1 == 0
                ? keccak256(abi.encodePacked(bytes1(0x01), node, path[level]))
                : keccak256(abi.encodePacked(bytes1(0x01), path[level], node));
        }
    }

    /// @dev `B + (B >> 1) + ... + (B >> (count - 1))`: the budgets of one window from each of the
    /// first `count` eras. No loop: halving `x` until nothing is left and adding up every value
    /// gives `2x` less the number of one bits in `x`, so the first `count` terms are that total
    /// for `B` less that total for `B >> count`.
    function _sumOfFirstHalvings(uint256 count) private view returns (uint256) {
        uint256 budget = epochBudget;
        uint256 rest = budget >> count;
        return (2 * budget - _onesIn(budget)) - (2 * rest - _onesIn(rest));
    }

    /// @dev The number of one bits in `x`, for `x` below 2^255, by the usual pairwise sums.
    function _onesIn(uint256 x) private pure returns (uint256) {
        unchecked {
            x -= (x >> 1) & 0x5555555555555555555555555555555555555555555555555555555555555555;
            x = (x & 0x3333333333333333333333333333333333333333333333333333333333333333)
                + ((x >> 2) & 0x3333333333333333333333333333333333333333333333333333333333333333);
            x = (x + (x >> 4)) & 0x0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f;
            return (x * 0x0101010101010101010101010101010101010101010101010101010101010101) >> 248;
        }
    }
}
