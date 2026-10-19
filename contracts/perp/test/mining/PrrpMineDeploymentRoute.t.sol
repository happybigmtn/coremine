// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";
import {CoreToken} from "../../src/core/CoreToken.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {vm} from "../Vm.sol";
import {settingsVm} from "./PrrpMineManyItemsGas.t.sol";

/// @notice A cheatcode this test needs beyond the others': a number as text, to name the entries
/// of a settings file's list of block kinds. Same cheatcode address.
interface RouteVm {
    function toString(uint256 value) external pure returns (string memory);
}

RouteVm constant routeVm = RouteVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Test only: runs a creation program once and says how much gas the creation took. The
/// program is already in memory when the gas left is first read, and the gas left is read again
/// as soon as the creation returns, so the figure is that of the `CREATE` alone.
contract Deployer {
    function create(bytes memory creation) external returns (address made, uint256 used) {
        uint256 before = gasleft();
        assembly {
            made := create(0, add(creation, 0x20), mload(creation))
        }
        used = before - gasleft();
    }
}

/// @notice How the token and the mine are created (specification annex `token-and-mining.md`,
/// section 1.5; annex `deployment-and-gates.md`, section 6, gate 3): the first choice, in which
/// the mine's constructor creates the token, measured on the mine as it stands after every
/// ticket that adds to it. The annex has a deployment factory built only if this does not fit.
/// Run with `-vv` to see the record.
///
/// What is measured: the size of the mine's creation program, which carries the token's whole
/// creation program inside it, with its constructor values, against the limit on creation code;
/// the gas of that one deployment as a transaction, against the gas limit of each kind of block
/// of the chain whose settings file is read here; and the reads that show each contract naming
/// the other.
///
/// The chain is the one of `perp_services/chains/hyperevm-testnet.json`: its name, its chain
/// number, its kinds of block and their gas limits come from that file and are written nowhere
/// in this test. The limit on creation code, 49,152 bytes, is the one section 1.5 states for
/// HyperEVM.
///
/// The constructor values are those of the test-network release as ticket 39 recorded them, with
/// the RSA-2048 challenge number, read from the fixture that ticket wrote. THREE OF THEM ARE
/// PLACEHOLDERS (`T`, `t0` and the airdrop root). The real ones take the same number of bytes;
/// they change the price of the call data by the few bytes in which they differ and the rest of
/// the gas not at all, since both contracts keep these values in their code. The deployment is
/// on the local chain number: the mine as built refuses chain 998 until the last constant of its
/// chain layer is measured, and nothing here is a measurement taken on HyperEVM. The local node
/// prices everything as Ethereum does at Cancun.
///
/// How the gas of the transaction is counted. A transaction that creates a contract pays 21,000,
/// then 32,000 for the creation, 16 for each byte of its data that is not zero and 4 for each
/// that is, 2 for each 32 bytes of creation program, and then what the constructor uses and 200
/// for each byte of code it leaves. The first four are computed here from the bytes by that
/// rule. The rest is measured: the gas of a `CREATE` of the same program from a contract, which
/// pays the same 32,000 and the same 2 for each 32 bytes, so those two are taken off the
/// measured figure before the sum. Ticket 43 records the same deployment sent to a local node
/// as a transaction, whose receipt gives the same figure.
contract PrrpMineDeploymentRouteTest {
    event log_named_uint(string key, uint256 val);
    event log_named_string(string key, string val);
    event log_named_address(string key, address val);

    string constant SETTINGS = "../../perp_services/chains/hyperevm-testnet.json";
    string constant MODULUS = "test/fixtures/prrp_public_modulus_test_proof.json";

    /// `token-and-mining.md`, section 1.5: HyperEVM's limit on creation code, in bytes.
    uint256 constant CREATION_CODE_LIMIT = 49_152;
    /// The limit on the code a contract leaves, in bytes.
    uint256 constant DEPLOYED_CODE_LIMIT = 24_576;

    // token-and-mining.md, section 6, and the placeholders of the test-network release
    // (`configurations/prrp/chains/hyperevm/releases/testnet/mining-configuration.json`).
    uint256 constant T_PLACEHOLDER = 1_840_000_000;
    uint256 constant W = 3600;
    uint256 constant P = 3600;
    uint256 constant B = 41_666_666666666666666666;
    uint256 constant H = 3500;
    uint256 constant R = 64;
    uint256 constant T0_PLACEHOLDER = 4_102_444_800;
    bytes32 constant ROOT_PLACEHOLDER = 0x604c123889468c9fffb6e9e66c0c4abc59cfcc784133716346d9e24e5b4413a3;

    bytes creation;
    PrrpMine mine;
    PrrpToken token;
    /// The gas of the `CREATE` that made the mine and, inside it, the token.
    uint256 createGas;

    function setUp() public {
        vm.chainId(31337);
        bytes memory modulus = vm.parseJsonBytes(vm.readFile(MODULUS), ".n");
        require(modulus.length == 256, "the modulus is 256 bytes");
        creation = abi.encodePacked(
            type(PrrpMine).creationCode,
            abi.encode(modulus, T_PLACEHOLDER, W, P, B, H, R, T0_PLACEHOLDER, ROOT_PLACEHOLDER)
        );
        address made;
        (made, createGas) = new Deployer().create(creation);
        require(made != address(0), "the one creation succeeded");
        mine = PrrpMine(made);
        token = PrrpToken(address(mine.token()));
    }

    // ------------------------------------------------------------------ each names the other

    function testOneCreationLeavesAMineAndATokenThatNameEachOther() public {
        require(address(mine).code.length != 0 && address(token).code.length != 0, "both have code");
        emit log_named_address("the mine", address(mine));
        emit log_named_address("CoreMine.token()", address(token));
        emit log_named_address("CoreToken.creator()", token.creator());
        require(token.creator() == address(mine), "the token names the mine as its only mining creator");
        // The address of the first contract an address creates: the hash of the list of that
        // address and the count 1, in the chain's list encoding.
        address first = address(
            uint160(uint256(keccak256(abi.encodePacked(bytes1(0xd6), bytes1(0x94), address(mine), bytes1(0x01)))))
        );
        require(address(token) == first, "the token the mine names is the first contract the mine created");

        require(mine.epochBudget() == B && token.epochBudget() == B, "the same B, the one given");
        require(mine.workWindow() == W && token.workWindow() == W, "the same W, the one given");
        require(mine.eraLength() == H && token.eraLength() == H, "the same H, the one given");
        require(
            mine.earliestStart() == T0_PLACEHOLDER && token.earliestStart() == T0_PLACEHOLDER,
            "the same t0, the one given"
        );
        require(token.airdropRoot() == ROOT_PLACEHOLDER, "the airdrop root the mine was given");

        vm.expectRevert(abi.encodeWithSelector(CoreToken.NotCreator.selector, address(this)));
        token.mint(address(this), 1);
    }

    // ------------------------------------------------------------------ size

    function testTheCreationProgramOfBothContractsIsWithinTheLimitOnCreationCode() public {
        uint256 program = type(PrrpMine).creationCode.length;
        uint256 tokenProgram = type(PrrpToken).creationCode.length;
        emit log_named_uint("limit on creation code, bytes", CREATION_CODE_LIMIT);
        emit log_named_uint(
            "creation code of the mine with the token's inside it, with constructor values, bytes", creation.length
        );
        emit log_named_uint("of which constructor values, bytes", creation.length - program);
        emit log_named_uint("of which the token's creation code, bytes", tokenProgram);
        emit log_named_uint("left under the limit, bytes", CREATION_CODE_LIMIT - creation.length);
        emit log_named_uint("limit on deployed code, bytes", DEPLOYED_CODE_LIMIT);
        emit log_named_uint("deployed code of the mine, bytes", address(mine).code.length);
        emit log_named_uint("deployed code of the token, bytes", address(token).code.length);

        // Nine constructor values: eight of one word each, and the modulus, which is the place
        // it starts at, its length and its 256 bytes.
        require(creation.length - program == 8 * 32 + 2 * 32 + 256, "the constructor values are 576 bytes");
        require(program > tokenProgram, "the token's creation code is inside the mine's");
        require(creation.length <= CREATION_CODE_LIMIT, "the first choice fits the limit on creation code");
        require(
            address(mine).code.length <= DEPLOYED_CODE_LIMIT && address(token).code.length <= DEPLOYED_CODE_LIMIT,
            "and each contract fits the limit on deployed code"
        );
    }

    // ------------------------------------------------------------------ gas

    function testTheDeploymentFitsTheLargestKindOfBlockOfTheChainsSettingsFile() public {
        string memory settings = vm.readFile(SETTINGS);
        emit log_named_string("chain", vm.parseJsonString(settings, ".name"));
        emit log_named_uint("chain number", vm.parseJsonUint(settings, ".chain_id"));
        emit log_named_string("measured on", "the local node, priced as Ethereum at Cancun; chain number 31337");

        // What the transaction pays before the constructor runs, from its bytes.
        uint256 nonzero;
        for (uint256 i = 0; i < creation.length; i++) {
            if (creation[i] != 0) nonzero++;
        }
        uint256 data = 16 * nonzero + 4 * (creation.length - nonzero);
        uint256 words = 2 * ((creation.length + 31) / 32);
        // The `CREATE` paid the 32,000 and the 2 for each 32 bytes as well; the rest of it is the
        // constructors' run and the 200 for each byte of code left.
        uint256 run = createGas - 32_000 - words;
        uint256 transaction = 21_000 + 32_000 + data + words + run;
        emit log_named_uint("every transaction", 21_000);
        emit log_named_uint("a creation", 32_000);
        emit log_named_uint("call data, 16 a byte that is not zero and 4 a byte that is", data);
        emit log_named_uint("creation program, 2 for each 32 bytes", words);
        emit log_named_uint("measured: the constructors' run and the code they leave", run);
        emit log_named_uint("gas of the deployment as one transaction", transaction);

        // The run cannot have cost less than the code it left and the creation of the token.
        uint256 left = 200 * (address(mine).code.length + address(token).code.length);
        emit log_named_uint("of the measured part, 200 for each byte of code left by both", left);
        require(run > left + 32_000, "the measured part holds the code of both contracts and the token's creation");

        uint256 largest;
        string memory largestName;
        for (uint256 i = 0; settingsVm.keyExistsJson(settings, _kind(i, "")); i++) {
            string memory name = vm.parseJsonString(settings, _kind(i, ".name"));
            uint256 limit = vm.parseJsonUint(settings, _kind(i, ".gas_limit"));
            emit log_named_uint(string.concat("gas limit of a block of the kind \"", name, "\""), limit);
            emit log_named_string(
                string.concat("the deployment fits a block of the kind \"", name, "\""),
                transaction <= limit ? "yes" : "no"
            );
            if (limit > largest) (largest, largestName) = (limit, name);
        }
        require(largest != 0, "the settings file names at least one kind of block");
        emit log_named_string("largest kind of block", largestName);
        emit log_named_uint("its gas limit", largest);
        emit log_named_uint("share of it the deployment uses, hundredths of a percent", transaction * 10_000 / largest);
        require(transaction <= largest, "the deployment fits the largest kind of block");
    }

    function _kind(uint256 index, string memory field) private pure returns (string memory) {
        return string.concat(".block_kinds[", routeVm.toString(index), "]", field);
    }
}
