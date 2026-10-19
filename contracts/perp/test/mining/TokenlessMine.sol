// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";

/// @notice Test only: the mine built without its token, for tests of the mine's own arithmetic
/// at values the token's schedule refuses (a first budget or an era length too large to sum).
/// It names the zero address as its token and nothing can be collected from it. Nothing else of
/// the mine is changed.
contract MineThatCreatesNoToken is PrrpMine {
    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function _createToken(uint256, uint256, uint256, uint256, bytes32) internal pure override returns (PrrpToken) {
        return PrrpToken(address(0));
    }
}
