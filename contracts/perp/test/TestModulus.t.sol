// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {vm} from "./Vm.sol";

/// @notice The test modulus fixture: a 2048-bit number whose two factors are published beside it,
/// so that tests can produce valid proofs for long computations quickly. Knowing the factors is the
/// shortcut nobody is assumed to have for the real modulus; a test on this modulus never validates
/// the setup assumption. The fixture is a file and a constructor value, never a compiled constant.
contract TestModulusTest {
    string constant FIXTURE = "test/fixtures/test_modulus.json";

    function testTheTwoFactorsMultiplyToTheModulus() public view {
        string memory json = vm.readFile(FIXTURE);
        bytes memory n = vm.parseJsonBytes(json, ".n");
        bytes memory p = vm.parseJsonBytes(json, ".p");
        bytes memory q = vm.parseJsonBytes(json, ".q");

        require(n.length == 256, "modulus is 256 bytes");
        require(uint8(n[0]) >= 0x80, "modulus has 2048 bits");
        require(p.length == 128 && q.length == 128, "each factor is 128 bytes");
        require(keccak256(p) != keccak256(q), "two different factors");
        require(uint8(n[255]) & 1 == 1, "modulus is odd");
        require(keccak256(_multiply(p, q)) == keccak256(n), "p times q is n");
    }

    function testTheMultiplicationUsedHereAgreesWithKnownProducts() public pure {
        // (2^1024 - 1)^2 = 2^2048 - 2^1025 + 1
        bytes memory ones = new bytes(128);
        bytes memory square = new bytes(256);
        for (uint256 i = 0; i < 128; i++) {
            ones[i] = 0xff;
            square[i] = 0xff;
        }
        square[127] = 0xfe;
        square[255] = 0x01;
        require(keccak256(_multiply(ones, ones)) == keccak256(square), "largest inputs");

        // 3 * 5 = 15
        bytes memory three = new bytes(128);
        bytes memory five = new bytes(128);
        bytes memory fifteen = new bytes(256);
        three[127] = 0x03;
        five[127] = 0x05;
        fifteen[255] = 0x0f;
        require(keccak256(_multiply(three, five)) == keccak256(fifteen), "smallest inputs");
    }

    function testTheFixtureSaysItIsNotForDeployment() public view {
        string memory json = vm.readFile(FIXTURE);
        require(
            keccak256(bytes(vm.parseJsonString(json, ".WARNING")))
                == keccak256("TEST MODULUS. Factors are public. Not for any deployment."),
            "warning"
        );
    }

    /// Schoolbook product of two 128-byte big-endian numbers as 256 big-endian bytes, in 64-bit limbs.
    function _multiply(bytes memory a, bytes memory b) internal pure returns (bytes memory product) {
        uint256[16] memory x = _limbs(a);
        uint256[16] memory y = _limbs(b);
        product = new bytes(256);
        uint256 carry = 0;
        for (uint256 column = 0; column < 32; column++) {
            uint256 sum = carry;
            carry = 0;
            for (uint256 i = 0; i < 16; i++) {
                if (column < i || column - i > 15) continue;
                // At most 16 terms below 2^128 and a carry below 2^69: no overflow.
                sum += x[i] * y[column - i];
            }
            carry = sum >> 64;
            uint64 limb = uint64(sum);
            for (uint256 k = 0; k < 8; k++) {
                product[255 - (column * 8 + k)] = bytes1(uint8(limb >> (8 * k)));
            }
        }
        require(carry == 0, "product fits 2048 bits");
    }

    /// Sixteen 64-bit limbs, least significant first.
    function _limbs(bytes memory value) internal pure returns (uint256[16] memory limbs) {
        require(value.length == 128, "128 bytes");
        for (uint256 i = 0; i < 128; i++) {
            limbs[i / 8] |= uint256(uint8(value[127 - i])) << (8 * (i % 8));
        }
    }
}
