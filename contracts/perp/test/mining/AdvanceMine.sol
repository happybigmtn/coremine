// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";

/// @notice Test only: the mine built over a chain layer whose block reference the test sets and
/// whose answer for a block's hash the test chooses: a hash, a zero hash, no answer at all (the
/// read fails), an empty reply, or a reply that is not 32 bytes. Nothing of the mine is changed;
/// only the layer's two answers are replaced.
contract MineOnALayerTheTestSets is PrrpMine {
    enum Reply {
        Hash,
        Fails,
        Empty,
        FiveBytes
    }

    uint256 private _layerReference;
    Reply private _layerReply;
    mapping(uint256 blockReference => bytes32) private _layerHashes;

    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function setLayerReference(uint256 blockReference) external {
        _layerReference = blockReference;
    }

    /// The hash the layer returns for a block; zero until set.
    function setLayerHash(uint256 blockReference, bytes32 blockHash) external {
        _layerHashes[blockReference] = blockHash;
    }

    function setLayerReply(Reply reply) external {
        _layerReply = reply;
    }

    function _blockReference() internal view override returns (uint256) {
        return _layerReference;
    }

    function _blockHashAt(uint256 blockReference) internal view override returns (bytes32) {
        Reply reply = _layerReply;
        if (reply == Reply.Fails) revert("the chain gave no hash");
        if (reply == Reply.Empty) {
            assembly {
                return(0, 0)
            }
        }
        if (reply == Reply.FiveBytes) {
            assembly {
                mstore(0, 0x0102030405)
                return(27, 5)
            }
        }
        return _layerHashes[blockReference];
    }
}
