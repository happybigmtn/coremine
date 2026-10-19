// SPDX-License-Identifier: MIT
// Written for this project. Not taken from, and not built on, a library or another project's contracts.
pragma solidity ^0.8.30;

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";

/// @notice TEST ONLY, never part of a release: the mine, with its own constructor arguments in
/// their own order, over a chain layer that declares a largest number of leaves in one
/// `recordLeaves`. HyperEVM's own layer leaves that constant not set until it is measured on the
/// chain, so the mine of the default local deployment refuses every list and the reference
/// aggregator does not start against it. Nothing of the mine is changed; only that one answer of
/// the layer is replaced, with the value `MineWithALeavesLimit` of `PrrpMineCommitments.t.sol`
/// uses. The local-chain script of the client that mines
/// (`scripts/perp_mining_client_local_chain.py`) gives this build to the functions of the local
/// deployment command in the place of the mine, so that a commitment an aggregator records can
/// be followed from the client to a proof.
contract MineThatTakesLeaves is PrrpMine {
    constructor(
        bytes memory modulus_,
        uint256 squarings_,
        uint256 workWindow_,
        uint256 proofWindow_,
        uint256 epochBudget_,
        uint256 eraLength_,
        uint256 primalityRounds_,
        uint256 earliestStart_,
        bytes32 airdropRoot_
    )
        PrrpMine(
            modulus_,
            squarings_,
            workWindow_,
            proofWindow_,
            epochBudget_,
            eraLength_,
            primalityRounds_,
            earliestStart_,
            airdropRoot_
        )
    {}

    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return 4096;
    }
}
