// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {CoreMine} from "../../src/core/CoreMine.sol";
import {vm} from "../Vm.sol";
import {MineWithALeavesLimit} from "./PrrpMineCommitments.t.sol";

/// Test-only exposure of the actual CoreMine helper, not a new mining entry.
contract MineWithModexpScratchProbe is MineWithALeavesLimit {
    constructor(bytes memory modulus_)
        MineWithALeavesLimit(modulus_, [uint256(1000), 1000, 1000, 1000, 3, 64, 1_000_000])
    {}

    function scratchProbe(bytes memory base, bytes memory exponent, bytes memory modulus_)
        external
        view
        returns (bytes memory result, uint256 allocatedBytes)
    {
        bytes32 beforeInputs = keccak256(abi.encode(base, exponent, modulus_));
        uint256 beforePointer;
        uint256 afterPointer;
        uint256 zeroSlot;
        assembly ("memory-safe") { beforePointer := mload(0x40) }
        result = _modexp(base, exponent, modulus_);
        assembly ("memory-safe") {
            afterPointer := mload(0x40)
            zeroSlot := mload(0x60)
        }
        allocatedBytes = afterPointer - beforePointer;
        require(zeroSlot == 0, "temporary input preserves the Solidity zero slot");
        require(beforeInputs == keccak256(abi.encode(base, exponent, modulus_)), "live inputs remain unchanged");
        bytes32 resultHash = keccak256(result);
        // A later real allocation reuses the temporary input region. The result
        // must be a separate retained buffer below that allocator boundary.
        bytes memory overwrite = new bytes(1024);
        for (uint256 i; i < overwrite.length; ++i) overwrite[i] = 0xa5;
        require(keccak256(result) == resultHash, "later allocations cannot alias the retained result");
    }

    /// Exact old helper retained only as an independent encoding/copy oracle.
    function allocatedReference(bytes memory base, bytes memory exponent, bytes memory modulus_)
        external
        view
        returns (bytes memory result)
    {
        bytes memory input = abi.encodePacked(base.length, exponent.length, modulus_.length, base, exponent, modulus_);
        result = new bytes(256);
        bool answered;
        uint256 size;
        assembly ("memory-safe") {
            answered := staticcall(gas(), 0x05, add(input, 0x20), mload(input), add(result, 0x20), 0x100)
            size := returndatasize()
        }
        if (!answered || size != 256) revert BuiltInOperationFailed();
    }

    function retainedSeries(bytes memory base, bytes memory exponent, bytes memory modulus_)
        external
        view
        returns (bytes memory first, bytes memory second)
    {
        first = _modexp(base, exponent, modulus_);
        bytes32 firstHash = keccak256(first);
        second = _modexp(first, hex"02", modulus_);
        bytes32 secondHash = keccak256(second);
        // Full verification retains g, a and b while allocating a512-byte product.
        _modexp(new bytes(512), hex"01", modulus_);
        require(keccak256(first) == firstHash && keccak256(second) == secondHash, "large-call outputs stay independent");
    }
}

/// SOURCE-ONLY candidate: these cases have not been compiled or executed.
contract PrrpMineModexpScratchTest {
    MineWithModexpScratchProbe probe;
    bytes modulus;

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        probe = new MineWithModexpScratchProbe(modulus);
    }

    function testScratchMatchesOldEncodingAtEveryLargeOperandWidth() public view {
        uint256[3] memory widths = [uint256(256), 288, 512];
        for (uint256 i; i < widths.length; ++i) {
            bytes memory base = _operand(widths[i]);
            for (uint256 j; j < 2; ++j) {
                bytes memory exponent;
                if (j == 0) exponent = hex"02";
                else exponent = abi.encodePacked((uint256(1) << 255) | 65537);
                bytes memory expected = probe.allocatedReference(base, exponent, modulus);
                (bytes memory result, uint256 allocated) = probe.scratchProbe(base, exponent, modulus);
                require(result.length == 256 && keccak256(result) == keccak256(expected), "same full-width precompile answer");
                require(allocated == 288, "only the256-byte result plus its length word is retained");
            }
        }
    }

    function testLaterCallsCannotOverwriteIndependentLiveOutputs() public view {
        bytes memory base = _operand(288);
        bytes memory exponent = abi.encodePacked(uint256(65537));
        bytes memory expectedFirst = probe.allocatedReference(base, exponent, modulus);
        bytes memory expectedSecond = probe.allocatedReference(expectedFirst, hex"02", modulus);
        (bytes memory first, bytes memory second) = probe.retainedSeries(base, exponent, modulus);
        require(keccak256(first) == keccak256(expectedFirst) && keccak256(second) == keccak256(expectedSecond), "separate live results survive scratch reuse");
    }

    function testSuccessfulCallWithEmptyReturndataStillRefuses() public {
        _expectBadReturn(0);
    }

    function testSuccessfulCallWithShortReturndataStillRefuses() public {
        _expectBadReturn(255);
    }

    function testSuccessfulCallWithLongReturndataStillRefuses() public {
        _expectBadReturn(257);
    }

    function _expectBadReturn(uint256 length) private {
        bytes memory base = _operand(288);
        bytes memory exponent = hex"02";
        bytes memory request = abi.encodePacked(base.length, exponent.length, modulus.length, base, exponent, modulus);
        vm.mockCall(address(0x05), request, new bytes(length));
        vm.expectRevert(CoreMine.BuiltInOperationFailed.selector);
        probe.scratchProbe(base, exponent, modulus);
    }

    function _operand(uint256 width) private pure returns (bytes memory result) {
        result = new bytes(width);
        for (uint256 i; i < width; ++i) result[i] = bytes1(uint8((17 * i + width) % 256));
    }
}
