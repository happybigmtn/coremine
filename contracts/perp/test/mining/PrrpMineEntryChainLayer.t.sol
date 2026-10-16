// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpChainRules} from "../../src/chains/common/PrrpChainRules.sol";
import {PrrpMine} from "../../src/mining/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {MineWithItsOwnConstantsSet} from "./PrrpMineChainLayer.t.sol";
import {MineThatTakesFiftyCollections} from "./PrrpMineEntryGas.t.sol";
import {PUBLIC_CHAIN, LAYER_BATCH_MAX_ITEMS} from "prrp-chain-facts/ChainFacts.sol";

/// @notice Test only: the mine with an approved configuration and its other constants set, over
/// a chain layer that has not set the largest number of collections in one `mine`.
contract MineWithoutMaxCollections is MineWithItsOwnConstantsSet {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithItsOwnConstantsSet(modulus_, values) {}

    function _mineMaxCollections() internal pure override returns (uint256) {
        return NOT_SET;
    }
}

/// @notice The largest number of collections in one `mine` comes from the chain layer
/// (specification annex `decentralized-operation.md`, sections 9.4, 10.1 and 11). The mine holds
/// no such number itself.
contract PrrpMineEntryChainLayerTest {
    uint256 constant T0 = 1_000_000;

    bytes modulus;

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
    }

    function _values() internal pure returns (uint256[7] memory) {
        return [uint256(1000), 1000, 1000, 41_666_666666666666666666, 3, 64, T0];
    }

    /// The figure ticket 202 states for the HyperEVM layer, as the mine of this build reports
    /// it. The gas record (`PrrpMineEntryGasTest`) holds it against what it measures.
    function testTheMineReportsTheNumberTheHyperEvmLayerDeclares() public {
        PrrpMine mine = new PrrpMine(modulus, 1000, 1000, 1000, 41_666_666666666666666666, 3, 64, T0, bytes32(0));
        require(mine.maxCollections() == 24, "24 collections");
    }

    /// Over another layer the same mine reports that layer's number, and the largest number of
    /// items of the other calls is a separate answer.
    function testTheNumberIsTheChainLayersAndNotTheMines() public {
        PrrpMine mine = new MineThatTakesFiftyCollections(modulus, _values());
        require(mine.maxCollections() == 50, "the number of that test layer");
        require(mine.maxItems() == LAYER_BATCH_MAX_ITEMS, "the largest number of items of a batch is untouched");
    }

    function testTheMineRefusesAPublicChainWhileTheNumberIsUnset() public {
        require(new MineWithoutMaxCollections(modulus, _values()).maxCollections() == 0, "it deploys locally");
        vm.chainId(PUBLIC_CHAIN);
        vm.expectRevert(
            abi.encodeWithSelector(PrrpChainRules.ChainConstantNotSet.selector, PUBLIC_CHAIN, bytes32("mine maximum collections"))
        );
        new MineWithoutMaxCollections(modulus, _values());
        require(new MineWithItsOwnConstantsSet(modulus, _values()).maxCollections() != 0, "and deploys with it set");
    }

    /// While a layer has not set the number, a `mine` that carries a collection is refused as a
    /// whole, and one that carries none is taken.
    function testOverALayerThatSetsNoNumberEveryCallWithACollectionIsRefused() public {
        PrrpMine mine = new MineWithoutMaxCollections(modulus, _values());
        vm.warp(T0);
        CoreMine.Commitment memory noCommitment;
        CoreMine.Proof memory noProof;

        vm.expectRevert(abi.encodeWithSelector(CoreMine.TooManyItems.selector, 1, 0));
        mine.mine(noCommitment, noProof, new CoreMine.Collection[](1));
        require(mine.latestEpoch() == 0, "the refused call started nothing");

        mine.mine(noCommitment, noProof, new CoreMine.Collection[](0));
        require(mine.latestEpoch() == 1, "a call with no collection is taken, and advances");
    }
}
