// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";
import {CoreToken} from "../../src/core/CoreToken.sol";
import {PrrpToken} from "./PrrpToken.sol";

/// Fixed PRRP configuration, retaining its existing deployment ABI and approval fingerprint.
contract PrrpMine is CoreMine {
    constructor(bytes memory modulus_, uint256 steps_, uint256 window_, uint256 proof_, uint256 budget_,
        uint256 era_, uint256 rounds_, uint256 start_, bytes32 root_)
        CoreMine(modulus_, steps_, window_, proof_, budget_, era_, rounds_, start_, root_,
            CoreToken.Metadata("PRRP", "PRRP", 15_350_877_192982456140344000)) {}

    // Legacy toy fixture parameters remain available only through this named
    // adapter on the established local test chain, never generic/public builds.
    function _legacyLocalFixtures() internal view override returns (bool) { return block.chainid == 31337; }

    function APPROVED_CONFIGURATION() public pure override returns (bytes32) {
        return _approvedConfiguration("PrrpMine");
    }

    function _deploymentFingerprint(bytes32 legacy, string memory, string memory, uint256)
        internal pure override returns (bytes32) { return legacy; }

    function _createToken(uint256 budget_, uint256 window_, uint256 era_, uint256 start_, bytes32 root_,
        CoreToken.Metadata memory) internal override returns (CoreToken)
    { return _createToken(budget_, window_, era_, start_, root_); }

    function _createToken(uint256 budget_, uint256 window_, uint256 era_, uint256 start_, bytes32 root_)
        internal virtual returns (PrrpToken)
    { return new PrrpToken(address(this), budget_, window_, era_, start_, root_); }
}
