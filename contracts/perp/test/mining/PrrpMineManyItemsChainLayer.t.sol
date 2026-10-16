// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpChainRules} from "../../src/chains/common/PrrpChainRules.sol";
import {PrrpMine} from "../../src/mining/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {MineWithItsOwnConstantsSet, MineWithoutBatchMaxItems} from "./PrrpMineChainLayer.t.sol";
import {PUBLIC_CHAIN} from "prrp-chain-facts/ChainFacts.sol";

/// @notice Test only: the mine with an approved configuration and its other constants set, over
/// a chain layer that has not set the reserve a call with several items keeps back.
contract MineWithoutBatchReserveGas is MineWithItsOwnConstantsSet {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithItsOwnConstantsSet(modulus_, values) {}

    function _miningBatchReserveGas() internal pure override returns (uint256) {
        return NOT_SET;
    }
}

/// @notice The four figures of a call with several items come from the chain layer
/// (specification annex `decentralized-operation.md`, sections 9.2, 10.1 and 11): the largest
/// number of items, the least and the most gas of an item, and the reserve kept back for each
/// item still to report. The mine holds none of them itself.
contract PrrpMineManyItemsChainLayerTest {
    uint256 constant T0 = 1_000_000;

    bytes modulus;

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
    }

    function _values() internal pure returns (uint256[7] memory) {
        return [uint256(1000), 1000, 1000, 41_666_666666666666666666, 3, 64, T0];
    }

    /// The figures ticket 38 states for the HyperEVM layer, as the mine of this build reports
    /// them. The gas record (`PrrpMineManyItemsGasTest`) holds them against what it measures.
    function testTheMineReportsTheFiguresTheHyperEvmLayerDeclares() public {
        PrrpMine mine =
            new PrrpMine(modulus, 1000, 1000, 1000, 41_666_666666666666666666, 3, 64, T0, bytes32(0));
        (uint256 least, uint256 most) = mine.itemGas();
        require(mine.maxItems() == 48, "48 items");
        require(least == 450_000 && most == 500_000, "450,000 and 500,000 gas");
        require(mine.itemReserveGas() == 20_000, "20,000 gas");
    }

    /// Over another layer the same mine reports that layer's figures.
    function testTheFiguresAreTheChainLayersAndNotTheMines() public {
        PrrpMine mine = new MineWithItsOwnConstantsSet(modulus, _values());
        (uint256 least, uint256 most) = mine.itemGas();
        require(mine.maxItems() == 8 && least == 150_000 && most == 2_000_000, "the figures of that test layer");
    }

    function testTheMineRefusesAPublicChainWhileTheReserveIsUnset() public {
        require(new MineWithoutBatchReserveGas(modulus, _values()).itemReserveGas() == 0, "it deploys locally");
        vm.chainId(PUBLIC_CHAIN);
        vm.expectRevert(
            abi.encodeWithSelector(PrrpChainRules.ChainConstantNotSet.selector, PUBLIC_CHAIN, bytes32("mining batch reserve gas"))
        );
        new MineWithoutBatchReserveGas(modulus, _values());
        require(new MineWithItsOwnConstantsSet(modulus, _values()).itemReserveGas() != 0, "and deploys with it set");
    }

    /// While a layer has not set the largest number of items, a call that carries an item is
    /// refused as a whole, and a call with none is advance.
    function testOverALayerThatSetsNoLimitEveryCallWithAnItemIsRefused() public {
        PrrpMine mine = new MineWithoutBatchMaxItems(modulus, _values());
        require(mine.maxItems() == 0, "not set");
        vm.warp(T0);

        vm.expectRevert(abi.encodeWithSelector(CoreMine.TooManyItems.selector, 1, 0));
        mine.proveMany(new CoreMine.Proof[](1));
        vm.expectRevert(abi.encodeWithSelector(CoreMine.TooManyItems.selector, 1, 0));
        mine.collectMany(new CoreMine.Collection[](1));
        require(mine.latestEpoch() == 0, "the refused calls started nothing");

        mine.collectMany(new CoreMine.Collection[](0));
        require(mine.latestEpoch() == 1, "a call with no item is advance");
    }
}
