// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreToken} from "../../src/core/CoreToken.sol";

import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {airdropVm} from "./AirdropLists.sol";

/// Cheatcodes this file needs beyond `test/Vm.sol` and `AirdropLists.sol`. Same cheatcode address.
interface ManifestVm {
    function envOr(string calldata name, string calldata defaultValue) external view returns (string memory);
    function skip(bool skipTest) external;
}

ManifestVm constant manifestVm = ManifestVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice A token built with the root of a manifest written by the airdrop snapshot tool
/// (`scripts/perp_airdrop_snapshot.py`) accepts every leaf of that manifest.
///
/// The manifest is not a file of this workspace: it is the text of the environment variable
/// `PRRP_AIRDROP_MANIFEST_JSON`, set by `tests/test_perp_airdrop_snapshot.py` to a manifest the
/// tool has just written from a synthetic local chain. Without the variable every test here is
/// reported as skipped, so a plain `forge test` shows that nothing was checked. The test computes
/// no leaf, node or root; it presents what the manifest states to the token.
///
/// Every list is synthetic. A pass shows that the tool and the token agree on the tree, nothing
/// about the real list or a deployment.
contract PrrpTokenAirdropManifestTest {
    uint256 constant B = 1000 ether;
    uint256 constant W = 1000;
    uint256 constant H = 2;
    uint256 constant T0 = 1_000_000;

    // Specification, sections 1.2 and 6: 15,350,877.192982456140344 PRRP, in base units.
    uint256 constant CEILING = 15_350_877_192982456140344000;

    address constant STRANGER = address(0x57A46E);

    string manifest;
    PrrpToken token;
    uint256 leaves;

    function setUp() public {
        manifest = manifestVm.envOr("PRRP_AIRDROP_MANIFEST_JSON", "");
        if (bytes(manifest).length == 0) return;
        vm.chainId(31337);
        vm.roll(500);
        vm.warp(T0);
        PrrpMine mine =
            new PrrpMine(vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n"), 1000, W, 1000, B, H, 8, T0, bytes32(0));
        token = new PrrpToken(address(mine), B, W, H, T0, airdropVm.parseJsonBytes32(manifest, ".root"));
        leaves = vm.parseJsonUint(manifest, ".totals.leaves");
    }

    function testTheTokenAcceptsEveryLeafOfTheManifestAndCreatesTheCeilingExactly() public {
        if (_skipped()) return;
        require(leaves > 0, "the manifest has leaves");
        require(!airdropVm.keyExistsJson(manifest, _leaf(leaves)), "the manifest has no leaf beyond its count");
        uint256 created;
        for (uint256 row = 0; row < leaves; row++) {
            (address account, uint256 amount, uint256 position, bytes32[] memory path) = _read(row);
            vm.prank(STRANGER);
            token.claimAirdrop(account, amount, position, path);
            created += amount;
            require(token.balanceOf(account) == amount, "the entitled address has the manifest's amount");
            require(token.airdropClaimed(account), "marked claimed");
            require(token.airdroppedTotal() == created, "the counter follows the manifest");
        }
        require(token.airdroppedTotal() == CEILING, "the entitlements sum to the ceiling to the base unit");
        require(token.totalSupply() == CEILING, "nothing else was created");
        require(token.balanceOf(STRANGER) == 0, "the sender received nothing");
    }

    function testALeafOfTheManifestWithOneBaseUnitMoreIsRefused() public {
        if (_skipped()) return;
        (address account, uint256 amount, uint256 position, bytes32[] memory path) = _read(0);
        vm.expectRevert(CoreToken.AirdropNotEntitled.selector);
        token.claimAirdrop(account, amount + 1, position, path);
    }

    function _skipped() private returns (bool) {
        if (bytes(manifest).length != 0) return false;
        manifestVm.skip(true);
        return true;
    }

    function _read(uint256 row)
        private
        view
        returns (address account, uint256 amount, uint256 position, bytes32[] memory path)
    {
        string memory at = _leaf(row);
        account = airdropVm.parseJsonAddress(manifest, string.concat(at, ".account"));
        amount = vm.parseJsonUint(manifest, string.concat(at, ".amount"));
        position = vm.parseJsonUint(manifest, string.concat(at, ".position"));
        path = airdropVm.parseJsonBytes32Array(manifest, string.concat(at, ".path"));
    }

    function _leaf(uint256 row) private pure returns (string memory) {
        return string.concat(".leaves[", airdropVm.toString(row), "]");
    }
}
