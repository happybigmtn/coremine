// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {ERC20} from "@openzeppelin/contracts/token/ERC20/ERC20.sol";
import {ECDSA} from "@openzeppelin/contracts/utils/cryptography/ECDSA.sol";
import {EIP712} from "@openzeppelin/contracts/utils/cryptography/EIP712.sol";
import {PrrpChainLayer} from "prrp-chain/PrrpChainLayer.sol";

/// @notice PRRP: an 18-decimal token with no transfer fee, no rebase and no callback
/// (specification annex `token-and-mining.md`, sections 1.1 to 1.3).
///
/// One address, given to the constructor, can create mined PRRP: the mining contract. No function
/// changes it, and the token has no owner, role, pause or blocklist. Everything it creates is
/// counted in `minedTotal`, which destroying PRRP never lowers.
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
contract PrrpToken is ERC20, EIP712, PrrpChainLayer {
    /// @notice The fingerprint of the constructor values the chain layer approves for a public
    /// chain. Zero: nothing is approved yet, so a public chain refuses every deployment.
    function APPROVED_CONFIGURATION() public pure returns (bytes32) {
        return _approvedConfiguration("PrrpToken");
    }

    /// @notice The last era whose windows have a budget.
    uint256 public constant LAST_ERA = 76;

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

    constructor(
        address creator_,
        uint256 epochBudget_,
        uint256 workWindow_,
        uint256 eraLength_,
        uint256 earliestStart_
    ) ERC20("PRRP", "PRRP") EIP712("PRRP", "1") {
        _requireApprovedDeployment(
            keccak256(abi.encode(creator_, epochBudget_, workWindow_, eraLength_, earliestStart_)),
            APPROVED_CONFIGURATION()
        );
        if (creator_ == address(0)) revert ZeroCreator();
        if (workWindow_ == 0) revert ZeroWorkWindow();
        if (eraLength_ == 0) revert ZeroEraLength();
        // Every ceiling is below 2 x B x H, so no later sum can overflow. It also keeps B below
        // 2^255, which `_onesIn` relies on.
        if (epochBudget_ > type(uint256).max / 2 / eraLength_) revert ScheduleTooLarge();
        creator = creator_;
        epochBudget = epochBudget_;
        workWindow = workWindow_;
        eraLength = eraLength_;
        earliestStart = earliestStart_;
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
