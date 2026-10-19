// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreToken} from "../../src/core/CoreToken.sol";

import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";

/// @notice A token whose compiled airdrop root is zero creates nothing for anyone (implementation
/// review, `docs/reviews/prrp-implementation-review.md`, finding 1).
///
/// A path that cannot be read (more than 32 siblings, or a position with a bit beyond the path)
/// used to be reported as the root zero, which a token built with the root zero then accepted for
/// any account and amount. The local deployment command builds such a token by default.
contract PrrpTokenAirdropZeroRootTest {
    uint256 constant B = 1000 ether;
    uint256 constant W = 1000;
    uint256 constant H = 2;
    uint256 constant T0 = 1_000_000;

    address constant STRANGER = address(0x57A46E);
    address constant ANYONE = address(0xBEEF);

    PrrpToken token;

    function setUp() public {
        vm.chainId(31337);
        vm.roll(500);
        vm.warp(T0);
        // The token is the one the mine creates, as in a deployment: the root passes through the
        // mine's constructor.
        PrrpMine mine = new PrrpMine(
            vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n"), 1000, W, 1000, B, H, 8, T0, bytes32(0)
        );
        token = PrrpToken(address(mine.token()));
        require(token.airdropRoot() == bytes32(0), "the compiled root is zero");
    }

    function testAPathOfThirtyThreeSiblingsIsRefusedUnderAZeroRoot() public {
        uint256 ceiling = token.AIRDROP_CEILING();
        vm.prank(STRANGER);
        vm.expectRevert(CoreToken.AirdropNotEntitled.selector);
        token.claimAirdrop(ANYONE, ceiling, 0, new bytes32[](33));
        _requireNothingCreated();
    }

    function testAPositionBeyondThePathIsRefusedUnderAZeroRoot() public {
        vm.prank(STRANGER);
        vm.expectRevert(CoreToken.AirdropNotEntitled.selector);
        token.claimAirdrop(ANYONE, 5, 1, new bytes32[](0));
        vm.prank(STRANGER);
        vm.expectRevert(CoreToken.AirdropNotEntitled.selector);
        token.claimAirdrop(ANYONE, 5, 1 << 255, new bytes32[](3));
        _requireNothingCreated();
    }

    function testFuzzNoClaimIsAcceptedUnderAZeroRoot(
        address account,
        uint256 amount,
        uint256 position,
        uint8 siblings,
        bytes32 sibling
    ) public {
        bytes32[] memory path = new bytes32[](uint256(siblings) % 40);
        for (uint256 i = 0; i < path.length; i++) {
            path[i] = sibling;
        }
        vm.prank(STRANGER);
        vm.expectRevert(CoreToken.AirdropNotEntitled.selector);
        token.claimAirdrop(account, amount, position, path);
        _requireNothingCreated();
    }

    function _requireNothingCreated() internal view {
        require(token.totalSupply() == 0 && token.airdroppedTotal() == 0, "nothing created");
        require(!token.airdropClaimed(ANYONE), "not marked claimed");
    }
}
