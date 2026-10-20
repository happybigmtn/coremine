// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {CoreMine} from "../../../src/core/CoreMine.sol";
import {CoreToken} from "../../../src/core/CoreToken.sol";
import {ChainRules} from "../../../src/chains/common/ChainRules.sol";
import {vm} from "../../Vm.sol";

/// @notice The core mine through its second chain layer: the generic EVM layer of a named
/// independent configuration (`chains/evm/ChainLayer.sol`), with the configuration `copper-local`
/// whose `ChainConfiguration` is generated into `test/chains/evm/configuration/`
/// (`tests/test_coremine_generic_kit.py` keeps it equal to what `coremine.build` generates).
/// The rest of the suite runs the same core through PRRP's HyperEVM layer. Run with
///   FOUNDRY_PROFILE=evm forge test --root contracts/perp --offline
///
/// What depends on the layer is tested here: which deployments it admits, the mine's figures it
/// sets, and the block reference and hash an epoch is started and seeded from.
contract CoreMineOverTheGenericLayerTest {
    string constant CONFIGURATION = "../../configurations/copper-local.json";
    uint256 constant CHAIN_ID = 31338;

    string json;

    function setUp() public {
        json = vm.readFile(CONFIGURATION);
        vm.chainId(CHAIN_ID);
        vm.warp(vm.parseJsonUint(json, ".earliest_start"));
    }

    function deploy(uint256 squarings) external returns (CoreMine) {
        return new CoreMine(
            vm.parseJsonBytes(json, ".modulus"),
            squarings,
            vm.parseJsonUint(json, ".work_window"),
            vm.parseJsonUint(json, ".proof_window"),
            vm.parseJsonUint(json, ".epoch_budget"),
            vm.parseJsonUint(json, ".era_length"),
            vm.parseJsonUint(json, ".primality_rounds"),
            vm.parseJsonUint(json, ".earliest_start"),
            bytes32(vm.parseJsonBytes(json, ".airdrop_root")),
            CoreToken.Metadata(
                vm.parseJsonString(json, ".name"),
                vm.parseJsonString(json, ".symbol"),
                vm.parseJsonUint(json, ".airdrop_ceiling")
            )
        );
    }

    function approved() private returns (CoreMine) {
        return this.deploy(vm.parseJsonUint(json, ".squarings"));
    }

    function testTheApprovedConfigurationDeploysOnItsChainNumber() public {
        CoreMine mine = approved();
        require(mine.squarings() == 65536, "the configuration's own values");
        require(address(mine.token()) != address(0), "the token is created with its own approval");
    }

    function testAnyOtherValueIsRefusedOnThatChainNumber() public {
        vm.expectPartialRevert(ChainRules.ConfigurationNotApproved.selector);
        this.deploy(65537);
    }

    function testEveryOtherChainNumberIsRefusedTheLocalOneIncluded() public {
        vm.chainId(31337);
        vm.expectRevert(abi.encodeWithSelector(ChainRules.ChainNotListed.selector, uint256(31337)));
        approved();
    }

    function testTheMineReportsTheFiguresTheGenericLayerDeclares() public {
        CoreMine mine = approved();
        (uint256 least, uint256 most) = mine.itemGas();
        require(least == 450_000 && most == 500_000, "the least and the most gas of an item");
        require(mine.maxCollections() == 24, "collections in one mine");
        require(mine.maxLeaves() == 2_500, "leaves in one recordLeaves");
        require(mine.SEED_BLOCKS() == 256, "a hash is readable for 256 blocks");
    }

    function testAnEpochStartsAtTheBlockNumberAndIsSeededFromThatBlocksHash() public {
        CoreMine mine = approved();
        vm.roll(100);
        mine.advance();
        require(mine.epoch(1).startBlock == 100, "the ordinary block number is the reference");
        require(mine.stateOf(1) == CoreMine.State.SeedPending, "no seed in the starting block");
        vm.roll(101);
        bytes32 startingBlockHash = blockhash(100);
        require(startingBlockHash != bytes32(0), "the test chain gives the hash");
        require(mine.layerBlockHash(100) == startingBlockHash, "the layer's hash is the ordinary block hash");
        mine.advance();
        CoreMine.Epoch memory started = mine.epoch(1);
        bytes32 expected = keccak256(
            abi.encodePacked(
                "PERP-seed", CHAIN_ID, address(mine), uint256(1), started.prevSeed, started.prevDigest, startingBlockHash
            )
        );
        require(started.seed == expected, "the seed of section 2 from the starting block's hash");
        require(mine.stateOf(1) == CoreMine.State.WorkWindow, "seeded");
    }

    function testAnEpochWhoseStartingBlockHashIsNoLongerReadableIsVoid() public {
        CoreMine mine = approved();
        vm.roll(100);
        mine.advance();
        vm.roll(100 + 256);
        require(mine.stateOf(1) == CoreMine.State.SeedPending, "256 blocks on, the hash is still readable");
        vm.roll(100 + 257);
        require(mine.stateOf(1) == CoreMine.State.Void, "257 blocks on, no seed can be fixed");
    }
}
