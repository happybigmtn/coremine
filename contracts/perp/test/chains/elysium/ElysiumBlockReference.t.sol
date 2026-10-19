// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpChainLayer} from "prrp-chain/PrrpChainLayer.sol";
import {PrrpChainRules} from "../../../src/chains/common/PrrpChainRules.sol";
import {vm} from "../../Vm.sol";

/// Test only: the chain layer of this build with its block reference read made public.
contract LayerReading is PrrpChainLayer {
    function blockReference() external view returns (uint256) {
        return _blockReference();
    }
}

/// Stand-ins for the built-in contract at `0x64`, whose code a test places there.
contract BuiltInAnswering {
    fallback(bytes calldata) external returns (bytes memory) {
        return abi.encode(uint256(4_242));
    }
}

contract BuiltInRefusing {
    fallback(bytes calldata) external returns (bytes memory) {
        revert("no");
    }
}

contract BuiltInSilent {
    fallback(bytes calldata) external returns (bytes memory) {
        return "";
    }
}

contract BuiltInShort {
    fallback(bytes calldata) external returns (bytes memory) {
        return hex"01";
    }
}

/// @notice Elysium's block reference comes from `arbBlockNumber()` of the built-in contract at
/// `0x64`. A missing or malformed answer must fail the call, never be read as block 0: an epoch
/// started at block 0 would take its seed from a block that is no block of this chain.
/// Run with `FOUNDRY_PROFILE=elysium forge test --root contracts/perp --offline`.
contract ElysiumBlockReferenceTest {
    LayerReading private layer;

    function setUp() public {
        layer = new LayerReading();
    }

    function _place(address standIn) private {
        vm.etch(address(0x64), standIn.code);
    }

    function testTheBlockReferenceIsTheBuiltInContractsAnswer() public {
        _place(address(new BuiltInAnswering()));
        require(layer.blockReference() == 4_242, "the answer of arbBlockNumber()");
    }

    function testARefusalFailsTheReadInsteadOfGivingBlockZero() public {
        _place(address(new BuiltInRefusing()));
        vm.expectRevert(PrrpChainRules.BlockReferenceUnavailable.selector);
        layer.blockReference();
    }

    function testAnEmptyAnswerFailsTheReadInsteadOfGivingBlockZero() public {
        _place(address(new BuiltInSilent()));
        vm.expectRevert(PrrpChainRules.BlockReferenceUnavailable.selector);
        layer.blockReference();
    }

    function testAnAnswerOfAnotherSizeFailsTheReadInsteadOfGivingBlockZero() public {
        _place(address(new BuiltInShort()));
        vm.expectRevert(PrrpChainRules.BlockReferenceUnavailable.selector);
        layer.blockReference();
    }

    function testNoContractAtAllFailsTheReadInsteadOfGivingBlockZero() public {
        vm.etch(address(0x64), "");
        vm.expectRevert(PrrpChainRules.BlockReferenceUnavailable.selector);
        layer.blockReference();
    }
}
