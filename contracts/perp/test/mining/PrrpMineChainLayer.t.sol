// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpChainRules} from "../../src/chains/common/PrrpChainRules.sol";
import {PrrpMine} from "../../src/mining/PrrpMine.sol";
import {PrrpToken} from "../../src/token/PrrpToken.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";
import {PUBLIC_CHAIN} from "prrp-chain-facts/ChainFacts.sol";

/// @notice Test only: the mine built over a chain layer whose block reference and block hashes
/// the test sets. Nothing of the mine is changed; only the layer's two answers are replaced.
contract MineOnASettableLayer is PrrpMine {
    uint256 private _layerReference;
    mapping(uint256 blockReference => bytes32) private _layerHashes;

    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function setLayerReference(uint256 blockReference) external {
        _layerReference = blockReference;
    }

    function setLayerHash(uint256 blockReference, bytes32 blockHash) external {
        _layerHashes[blockReference] = blockHash;
    }

    function _blockReference() internal view override returns (uint256) {
        return _layerReference;
    }

    function _blockHashAt(uint256 blockReference) internal view override returns (bytes32) {
        return _layerHashes[blockReference];
    }
}

/// @notice Test only: the mine with an approved configuration and all four of its own constants
/// set, and every constant of the exchange left as the chain layer has it, which is not set.
/// The approved configuration is the test values below with the test modulus; a test on that
/// modulus never validates the setup assumption.
///
/// It creates no token. The token the mine's constructor creates is checked against its own
/// approved configuration, which this stand-in cannot set from here, and on a public chain
/// nothing is approved for it; what is tested here is what the mine itself requires.
contract MineWithItsOwnConstantsSet is PrrpMine {
    constructor(bytes memory modulus_, uint256[7] memory values)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], bytes32(0))
    {}

    function _approvedConfiguration(bytes32 contractName) internal pure override returns (bytes32) {
        if (contractName != "PrrpMine") return bytes32(0);
        return keccak256(
            abi.encode(
                // vectors.json, modulus.modulus_identifier
                bytes32(0x0e63b2c38d2744de4e4a2032212d664e7368bdfffc26833283e07a8aea3ee947),
                uint256(1000),
                uint256(1000),
                uint256(1000),
                uint256(41_666_666666666666666666),
                uint256(3),
                uint256(64),
                // the hint width and the longest path, which ticket 39 added to the fingerprint
                uint256(16),
                uint256(24),
                uint256(1_000_000),
                // the airdrop root, the ninth constructor value
                bytes32(0)
            )
        );
    }

    function _createToken(uint256, uint256, uint256, uint256, bytes32) internal pure override returns (PrrpToken) {
        return PrrpToken(address(0));
    }

    function _miningItemMinGas() internal pure virtual override returns (uint256) {
        return 150_000;
    }

    function _miningItemMaxGas() internal pure virtual override returns (uint256) {
        return 2_000_000;
    }

    function _miningBatchMaxItems() internal pure virtual override returns (uint256) {
        return 8;
    }

    function _recordLeavesMaxLeaves() internal pure virtual override returns (uint256) {
        return 64;
    }

    // The exchange's constants, not set: HyperEVM's own layer has set four of these five
    // since ticket 67, and this build states what the mine does over a layer that has set none.
    function _gasEscrow() internal pure override returns (uint256) {
        return NOT_SET;
    }

    function _batchElementMinGas() internal pure override returns (uint256) {
        return NOT_SET;
    }

    function _batchElementMaxGas() internal pure override returns (uint256) {
        return NOT_SET;
    }

    function _batchMaxElements() internal pure override returns (uint256) {
        return NOT_SET;
    }

    function _liquidationMaxPositions() internal pure override returns (uint256) {
        return NOT_SET;
    }

    /// What the mine was built over, for the tests to state.
    function exchangeConstants() external pure returns (uint256[5] memory) {
        return [
            _gasEscrow(),
            _batchElementMinGas(),
            _batchElementMaxGas(),
            _batchMaxElements(),
            _liquidationMaxPositions()
        ];
    }
}

contract MineWithoutItemMinGas is MineWithItsOwnConstantsSet {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithItsOwnConstantsSet(modulus_, values) {}

    function _miningItemMinGas() internal pure override returns (uint256) {
        return NOT_SET;
    }
}

contract MineWithoutItemMaxGas is MineWithItsOwnConstantsSet {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithItsOwnConstantsSet(modulus_, values) {}

    function _miningItemMaxGas() internal pure override returns (uint256) {
        return NOT_SET;
    }
}

contract MineWithoutBatchMaxItems is MineWithItsOwnConstantsSet {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithItsOwnConstantsSet(modulus_, values) {}

    function _miningBatchMaxItems() internal pure override returns (uint256) {
        return NOT_SET;
    }
}

contract MineWithoutMaxLeaves is MineWithItsOwnConstantsSet {
    constructor(bytes memory modulus_, uint256[7] memory values) MineWithItsOwnConstantsSet(modulus_, values) {}

    function _recordLeavesMaxLeaves() internal pure override returns (uint256) {
        return NOT_SET;
    }
}

/// @notice The mine and the chain layer (specification annex `decentralized-operation.md`,
/// sections 10.1 and 11): the mine reads the executing block's reference number and an earlier
/// block's hash only through the layer, and on a public chain number it requires its own four
/// constants and none of the exchange's.
///
/// The settable-layer mine is placed at the address the published vectors use
/// (`docs/specs/perp-mining-vectors/vectors.json`, chain 31337), so the expected seed is the
/// published one. The layer's block references are far from the local node's block numbers, and
/// the node is given other hashes, so that a read of the node's own block number or block hash
/// would show.
contract PrrpMineChainLayerTest {
    address constant VECTOR_MINE = 0xA1A2A3a4A5A6A7A8a9aAabaCAdaEaFB0B1b2B3B4;

    uint256 constant T0 = 1_000_000;
    uint256 constant NODE_BLOCK = 500;
    uint256 constant LAYER_BLOCK = 9_000_000;

    // vectors.json: the starting-block hashes of epochs[0] and epochs[1] and the seed of epochs[0].
    bytes32 constant HASH_ONE = 0x773a9888ae2b0be2587f518d84d6db6e0802fbed0d75341f640f303fce3572a3;
    bytes32 constant HASH_TWO = 0xfec2577a35c34f831916468a8b60f8b688d5777a4b25832297cc9481c6515aa1;
    bytes32 constant SEED_ONE = 0x6d33ee1a3146c315881bedec8b9f531b68e960bb9af31ee673bff2f89d10dfa6;

    MineOnASettableLayer mine;
    bytes modulus;

    function _values() internal pure returns (uint256[7] memory) {
        return [uint256(1000), 1000, 1000, 41_666_666666666666666666, 3, 64, T0];
    }

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        MineOnASettableLayer built = new MineOnASettableLayer(modulus, _values());
        vm.etch(VECTOR_MINE, address(built).code);
        mine = MineOnASettableLayer(VECTOR_MINE);
        vm.roll(NODE_BLOCK);
        vm.warp(T0);
        mine.setLayerReference(LAYER_BLOCK);
    }

    // ------------------------------------------------------------------ block reference and hash

    function testAnEpochsStartingBlockIsTheLayersReference() public {
        mine.advance();
        require(mine.epoch(1).startBlock == 9_000_000, "the layer's reference, not the node's block 500");
    }

    function testTheSeedFollowsTheLayersHashOfTheLayersReference() public {
        mine.advance();
        // The node's own number does not move and the node's own hashes are other values.
        miningVm.setBlockhash(NODE_BLOCK - 1, HASH_TWO);
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);
        mine.setLayerReference(LAYER_BLOCK + 1);

        mine.advance();
        require(mine.epoch(1).seed == SEED_ONE, "the published seed for the hash the layer gave");
        require(mine.seededCount() == 1, "counted");
    }

    function testTheSeedIsNotAvailableWhileTheLayersReferenceHasNotMoved() public {
        mine.advance();
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);
        vm.roll(NODE_BLOCK + 5);
        miningVm.setBlockhash(NODE_BLOCK, HASH_ONE);

        require(mine.advance() == CoreMine.Step.Nothing, "nothing to do in the layer's starting block");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.SeedNotAvailable.selector, 1));
        mine.recordCommitment(1, bytes32(uint256(1)));
    }

    function testAnEpochIsVoidWhenTheLayersReferenceHasMovedPastTheReadableHashes() public {
        mine.advance();
        mine.setLayerHash(LAYER_BLOCK, HASH_ONE);

        // 256 of the layer's blocks later the seed can still be fixed, however far the node's
        // own block number has run.
        vm.roll(NODE_BLOCK + 100_000);
        mine.setLayerReference(LAYER_BLOCK + 256);
        require(mine.stateOf(1) == CoreMine.State.SeedPending, "still pending at 256 layer blocks");

        // One layer block more and the epoch is void, though the node's number is where it was.
        vm.roll(NODE_BLOCK + 1);
        mine.setLayerReference(LAYER_BLOCK + 257);
        require(mine.stateOf(1) == CoreMine.State.Void, "void at 257 layer blocks");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.EpochVoid.selector, 1));
        mine.recordCommitment(1, bytes32(uint256(1)));
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts epoch 2 instead of fixing a seed");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed for the void epoch");
    }

    function testAZeroHashFromTheLayerFixesNoSeedWhateverTheNodeWouldAnswer() public {
        mine.advance();
        vm.roll(NODE_BLOCK + 1);
        miningVm.setBlockhash(NODE_BLOCK, HASH_ONE);
        mine.setLayerReference(LAYER_BLOCK + 1);

        require(mine.advance() == CoreMine.Step.Nothing, "advance fixes nothing and does not fail");
        require(mine.epoch(1).seed == bytes32(0) && mine.seededCount() == 0, "no seed from the layer's zero hash");
    }

    // ------------------------------------------------------------------ the mine's own constants

    function testTheMineDeploysOnAPublicChainWithEveryExchangeConstantUnset() public {
        vm.chainId(PUBLIC_CHAIN);
        MineWithItsOwnConstantsSet deployed = new MineWithItsOwnConstantsSet(modulus, _values());
        require(deployed.workWindow() == 1000 && deployed.earliestStart() == T0, "deployed on the public chain");

        uint256[5] memory exchange = deployed.exchangeConstants();
        for (uint256 i = 0; i < 5; i++) {
            require(exchange[i] == 0, "every exchange constant is unset");
        }
    }

    function testTheMineRefusesAPublicChainWhileAnyOneOfItsOwnConstantsIsUnset() public {
        uint256[7] memory values = _values();
        vm.chainId(PUBLIC_CHAIN);

        vm.expectRevert(
            abi.encodeWithSelector(
                PrrpChainRules.ChainConstantNotSet.selector, PUBLIC_CHAIN, bytes32("mining item minimum gas")
            )
        );
        new MineWithoutItemMinGas(modulus, values);

        vm.expectRevert(
            abi.encodeWithSelector(
                PrrpChainRules.ChainConstantNotSet.selector, PUBLIC_CHAIN, bytes32("mining item maximum gas")
            )
        );
        new MineWithoutItemMaxGas(modulus, values);

        vm.expectRevert(
            abi.encodeWithSelector(
                PrrpChainRules.ChainConstantNotSet.selector, PUBLIC_CHAIN, bytes32("mining batch maximum items")
            )
        );
        new MineWithoutBatchMaxItems(modulus, values);

        vm.expectRevert(
            abi.encodeWithSelector(
                PrrpChainRules.ChainConstantNotSet.selector, PUBLIC_CHAIN, bytes32("recordLeaves maximum leaves")
            )
        );
        new MineWithoutMaxLeaves(modulus, values);
    }

    function testAnUnsetConstantHoldsUpNoLocalDeployment() public {
        uint256[7] memory values = _values();
        require(new MineWithoutItemMinGas(modulus, values).workWindow() == 1000, "local, minimum gas unset");
        require(new MineWithoutMaxLeaves(modulus, values).workWindow() == 1000, "local, leaves unset");
    }

    function testAnApprovedMineWithItsConstantsSetStillRefusesOtherValuesAndOtherChains() public {
        uint256[7] memory values = _values();
        values[0] = 999;
        vm.chainId(PUBLIC_CHAIN);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new MineWithItsOwnConstantsSet(modulus, values);

        vm.chainId(999);
        vm.expectRevert(abi.encodeWithSelector(PrrpChainRules.ChainNotListed.selector, 999));
        new MineWithItsOwnConstantsSet(modulus, _values());
    }
}
