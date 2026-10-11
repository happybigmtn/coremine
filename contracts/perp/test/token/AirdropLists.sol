// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {vm} from "../Vm.sol";

/// @notice Cheatcodes the airdrop tests need beyond `test/Vm.sol`: reading addresses and hashes
/// from a JSON file, finding the rows of one of its sections, and counting the calls made to a
/// contract. Same cheatcode address.
interface AirdropVm {
    function keyExistsJson(string calldata json, string calldata key) external view returns (bool);
    function toString(uint256 value) external pure returns (string memory);
    function parseJsonAddress(string calldata json, string calldata key) external pure returns (address);
    function parseJsonBytes32(string calldata json, string calldata key) external pure returns (bytes32);
    function parseJsonBytes32Array(string calldata json, string calldata key) external pure returns (bytes32[] memory);
    /// Expect exactly `count` calls to `callee` with `data` before the test ends.
    function expectCall(address callee, bytes calldata data, uint64 count) external;
}

AirdropVm constant airdropVm = AirdropVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// One claim as a file gives it: the root of its list and what the claim carries.
struct Claim {
    bytes32 root;
    address account;
    uint256 amount;
    uint256 position;
    bytes32[] path;
}

/// @notice TEST ONLY. Reads artificial airdrop lists and claims from the two files the Python
/// reference model wrote. It computes no leaf, node or root: every hash a test uses was written
/// by the model.
///
/// - `docs/specs/prrp-emission-vectors/vectors.json`, section `airdrop`: the published vectors
///   of ticket 95 (the lists `one_leaf` and `seven_leaves`, the claims `accepted` and `refused`).
/// - `test/fixtures/prrp_airdrop_test_lists.json`: lists whose entitlements sum to more than the
///   ceiling and a claim whose path of 33 siblings reaches its root, written by
///   `scripts/perp_airdrop_test_lists.py`.
abstract contract AirdropLists {
    string internal vectors;
    string internal overLists;

    function _readLists() internal {
        vectors = vm.readFile("../../docs/specs/prrp-emission-vectors/vectors.json");
        overLists = vm.readFile("test/fixtures/prrp_airdrop_test_lists.json");
    }

    /// The published claim the model accepts, by its name.
    function _accepted(string memory name) internal view returns (Claim memory) {
        return _named(".airdrop.accepted", name);
    }

    /// The published claim the model refuses, by its name.
    function _refused(string memory name) internal view returns (Claim memory) {
        return _named(".airdrop.refused", name);
    }

    /// Every leaf of the published list of seven, in ascending order of address.
    function _sevenLeaves() internal view returns (Claim[] memory) {
        return _leaves(vectors, ".airdrop.trees.seven_leaves");
    }

    /// Every leaf of a list that sums to more than the ceiling, by the list's name.
    function _overList(string memory name) internal view returns (Claim[] memory) {
        return _leaves(overLists, string.concat(".lists.", name));
    }

    /// A single claim of the test fixture, by its name.
    function _fixtureClaim(string memory name) internal view returns (Claim memory) {
        string memory at = string.concat(".claims.", name);
        return _claim(overLists, at, airdropVm.parseJsonBytes32(overLists, string.concat(at, ".root")));
    }

    function _named(string memory section, string memory name) private view returns (Claim memory) {
        for (uint256 row = 0; airdropVm.keyExistsJson(vectors, _row(section, row)); row++) {
            string memory at = _row(section, row);
            if (keccak256(bytes(vm.parseJsonString(vectors, string.concat(at, ".name")))) == keccak256(bytes(name))) {
                return _claim(vectors, at, airdropVm.parseJsonBytes32(vectors, string.concat(at, ".root")));
            }
        }
        revert(string.concat("no such vector: ", name));
    }

    function _leaves(string memory json, string memory list) private view returns (Claim[] memory leaves) {
        bytes32 root = airdropVm.parseJsonBytes32(json, string.concat(list, ".root"));
        string memory section = string.concat(list, ".leaves");
        uint256 rows;
        while (airdropVm.keyExistsJson(json, _row(section, rows))) rows++;
        leaves = new Claim[](rows);
        for (uint256 row = 0; row < rows; row++) {
            leaves[row] = _claim(json, _row(section, row), root);
        }
    }

    function _claim(string memory json, string memory at, bytes32 root) private pure returns (Claim memory claim) {
        claim.root = root;
        claim.account = airdropVm.parseJsonAddress(json, string.concat(at, ".account"));
        claim.amount = vm.parseJsonUint(json, string.concat(at, ".amount"));
        claim.position = vm.parseJsonUint(json, string.concat(at, ".position"));
        claim.path = airdropVm.parseJsonBytes32Array(json, string.concat(at, ".path"));
    }

    function _row(string memory section, uint256 row) private pure returns (string memory) {
        return string.concat(section, "[", airdropVm.toString(row), "]");
    }
}
