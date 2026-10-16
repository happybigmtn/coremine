// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreToken} from "../../src/core/CoreToken.sol";

/// Fixed PRRP configuration, retaining its existing deployment ABI and approval fingerprint.
contract PrrpToken is CoreToken {
    constructor(address creator_, uint256 budget_, uint256 window_, uint256 era_, uint256 start_, bytes32 root_)
        CoreToken(creator_, budget_, window_, era_, start_, root_, CoreToken.Metadata("PRRP", "PRRP", 15_350_877_192982456140344000))
    {}

    // Legacy toy fixture parameters remain available only through this named
    // adapter on the established local test chain, never generic/public builds.
    function _legacyLocalFixtures() internal view override returns (bool) { return block.chainid == 31337; }

    function APPROVED_CONFIGURATION() public pure override returns (bytes32) {
        return _approvedConfiguration("PrrpToken");
    }

    function _deploymentFingerprint(bytes32 legacy, string memory, string memory, uint256)
        internal pure override returns (bytes32) { return legacy; }
}
