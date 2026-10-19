// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";
import {CoreToken} from "../../src/core/CoreToken.sol";

import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {MiningVm, miningVm} from "../mining/MiningVm.sol";
import {AirdropLists, Claim, airdropVm} from "./AirdropLists.sol";

/// @notice The airdrop claim of the PRRP token (specification annex `token-and-mining.md`,
/// sections 1.2, 1.4 and 6).
///
/// Every list is artificial. The claims are read from files the Python reference model wrote and
/// which share no code with the token: the published vectors
/// `docs/specs/prrp-emission-vectors/vectors.json` (a list of one, a list of seven built by the
/// model's tree builder, and the accepted and refused claims), and
/// `test/fixtures/prrp_airdrop_test_lists.json` (lists that sum to more than the ceiling). No
/// leaf, node or root is computed here. Reproducing them shows that two implementations agree,
/// nothing about the real list or a deployment.
///
/// The token's creator is a real mining contract with short test values, so the era the token
/// reads is the one the mine reports. The modulus is the test modulus, whose factors are
/// published; a test on it never validates the setup assumption.
contract PrrpTokenAirdropTest is AirdropLists {
    event log_named_uint(string key, uint256 val);

    uint256 constant B = 1000 ether;
    uint256 constant W = 1000;
    uint256 constant H = 2;
    uint256 constant T0 = 1_000_000;
    uint256 constant FIRST_BLOCK = 500;

    // Specification, sections 1.2 and 6: 15,350,877.192982456140344 PRRP, in base units.
    uint256 constant CEILING = 15_350_877_192982456140344000;

    address constant STRANGER = address(0x57A46E);

    PrrpMine mine;
    PrrpToken token;

    function setUp() public {
        vm.chainId(31337);
        _readLists();
        vm.roll(FIRST_BLOCK);
        vm.warp(T0);
        mine = new PrrpMine(vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n"), 1000, W, 1000, B, H, 8, T0, bytes32(0));
    }

    // ------------------------------------------------------------------ a valid claim

    function testAClaimSentByAThirdPartyCreatesTheAmountForTheEntitledAddressOnly() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);

        vm.prank(STRANGER);
        token.claimAirdrop(claim.account, claim.amount, claim.position, claim.path);

        // The amount is the vector's, written out: 117,182.268648721039239267 PRRP.
        require(token.balanceOf(claim.account) == 117_182_268648721039239267, "the entitled address has its amount");
        require(token.balanceOf(STRANGER) == 0, "the sender receives nothing");
        require(token.totalSupply() == 117_182_268648721039239267, "nothing else was created");
        require(token.airdroppedTotal() == 117_182_268648721039239267, "the airdrop counter rose by the amount");
        require(token.minedTotal() == 0, "the mined counter did not move");
    }

    function testASecondClaimForTheSameAddressIsRefused() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        require(!token.airdropClaimed(claim.account), "not claimed at first");
        _send(claim);
        require(token.airdropClaimed(claim.account), "claimed afterwards");

        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAlreadyClaimed.selector, claim.account));
        _send(claim);
        vm.prank(claim.account);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAlreadyClaimed.selector, claim.account));
        token.claimAirdrop(claim.account, claim.amount, claim.position, claim.path);

        require(token.balanceOf(claim.account) == 117_182_268648721039239267, "created once");
        require(token.airdroppedTotal() == 117_182_268648721039239267, "counted once");
        require(!token.airdropClaimed(_sevenLeaves()[1].account), "another address has not claimed");
    }

    // ------------------------------------------------------------------ the tree

    function testAWrongAmountIsRefused() public {
        _requireNotEntitled(_refused("wrong-amount"));
    }

    function testAPathReadWithAWrongPositionIsRefused() public {
        _requireNotEntitled(_refused("wrong-position"));
    }

    function testAWrongPathIsRefused() public {
        Claim memory claim = _accepted("seven-leaves-first");
        for (uint256 level = 0; level < claim.path.length; level++) {
            Claim memory wrong = _accepted("seven-leaves-first");
            wrong.path[level] = bytes32(uint256(wrong.path[level]) ^ 1);
            _requireNotEntitled(wrong);
        }
        // The path of another leaf of the same list, and a path one sibling short.
        Claim memory other = _sevenLeaves()[1];
        claim.path = other.path;
        _requireNotEntitled(claim);
        claim = _accepted("seven-leaves-first");
        bytes32[] memory short = new bytes32[](2);
        (short[0], short[1]) = (claim.path[0], claim.path[1]);
        claim.path = short;
        _requireNotEntitled(claim);
    }

    function testAPositionAtOrAboveTwoToThePathLengthIsRefused() public {
        // Position 8 with three siblings: its three low bits are those of the right position, 0.
        _requireNotEntitled(_refused("position-not-below-two-to-the-path-length"));
        Claim memory claim = _accepted("seven-leaves-first");
        claim.position = 1 << 255;
        _requireNotEntitled(claim);
        // A root that is one leaf has an empty path, so only position zero is below two to the power of zero.
        claim = _accepted("one-leaf");
        claim.position = 1;
        _requireNotEntitled(claim);
    }

    function testAPathOfThirtyThreeSiblingsIsRefused() public {
        _requireNotEntitled(_refused("path-of-33-siblings"));
        // The published vector's 33 siblings do not reach its root. These do, so the length alone
        // refuses the claim.
        Claim memory claim = _fixtureClaim("path_of_33_reaching_its_root");
        require(claim.path.length == 33, "33 siblings");
        _requireNotEntitled(claim);
    }

    function testALeafPresentedAsAnInnerNodeIsRefused() public {
        _requireNotEntitled(_refused("leaf-presented-as-inner-node"));
    }

    function testAnAddressThatIsNotOnTheListIsRefused() public {
        Claim memory claim = _accepted("seven-leaves-first");
        claim.account = STRANGER;
        _requireNotEntitled(claim);
    }

    /// The published vectors of ticket 95 for the tree: every leaf of both lists and every
    /// accepted claim is accepted with the position and path the model wrote, and creates the
    /// amount the model wrote.
    function testThePublishedTreeVectorsAreReproduced() public {
        require(vm.parseJsonUint(vectors, ".airdrop.longest_path") == 32, "the longest path");
        require(
            vm.parseJsonUint(vectors, ".constants.airdrop_ceiling") == CEILING, "the ceiling the vectors were built for"
        );

        string[4] memory names = ["one-leaf", "seven-leaves-first", "seven-leaves-last", "path-of-32-siblings"];
        uint256[4] memory siblings = [uint256(0), 3, 2, 32];
        for (uint256 i = 0; i < names.length; i++) {
            Claim memory claim = _accepted(names[i]);
            require(claim.path.length == siblings[i], "the vector's path length");
            token = _token(claim.root);
            _send(claim);
            require(token.balanceOf(claim.account) == claim.amount, "an accepted vector creates its amount");
        }

        Claim[] memory leaves = _sevenLeaves();
        require(leaves.length == 7, "seven leaves");
        // The root, as the description of the vectors prints it.
        require(
            leaves[0].root == 0xa747372f7cf0d21b092bb4c68b0deb962b916fbe051feaba51b17b4f48c9b6c1, "the list's root"
        );
        token = _token(leaves[0].root);
        uint256 created;
        for (uint256 i = leaves.length; i > 0; i--) {
            _send(leaves[i - 1]);
            created += leaves[i - 1].amount;
            require(token.balanceOf(leaves[i - 1].account) == leaves[i - 1].amount, "each leaf creates its amount");
            require(token.airdroppedTotal() == created, "the counter is the sum so far");
        }
        // The seven entitlements sum to the ceiling exactly, so the ceiling is reached exactly.
        require(token.airdroppedTotal() == CEILING && token.totalSupply() == CEILING, "the whole airdrop, exactly");
    }

    // ------------------------------------------------------------------ when

    function testAClaimBeforeTheEarliestStartIsRefused() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        uint256[3] memory times = [uint256(1), T0 - 1000, T0 - 1];
        for (uint256 i = 0; i < times.length; i++) {
            vm.warp(times[i]);
            vm.expectRevert(CoreToken.AirdropClosed.selector);
            _send(claim);
        }
        require(token.totalSupply() == 0 && !token.airdropClaimed(claim.account), "nothing created");
    }

    function testAClaimSucceedsAtTheEarliestStartBeforeAnyEpochHasStarted() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        require(miningVm.getBlockTimestamp() == T0, "the earliest start, to the second");
        require(mine.latestEpoch() == 0, "no epoch has started");
        require(token.minedCeiling() == 0, "nothing can be mined yet");

        _send(claim);
        require(token.balanceOf(claim.account) == 117_182_268648721039239267, "created at the earliest start");
    }

    /// With an era of two seeded epochs the third seeded epoch is the first of the second era.
    function testClaimsCloseWhenTheFirstSeedOfTheSecondEraIsFixed() public {
        Claim[] memory leaves = _sevenLeaves();
        token = _token(leaves[0].root);

        _fixSeed(_startNext());
        _send(leaves[0]);
        _fixSeed(_startNext());
        require(mine.seededCount() == 2 && mine.currentEra() == 1, "the first era is complete and still current");
        _send(leaves[1]);

        // The first epoch of the second era has started, with the halved budget, and has no seed:
        // the last moment of the first era.
        uint256 third = _startNext();
        require(mine.epoch(third).budget == 500 ether, "an epoch of the second era");
        miningVm.setBlockhash(miningVm.getBlockNumber(), keccak256("starting block of the third epoch"));
        vm.roll(miningVm.getBlockNumber() + 1);
        require(mine.currentEra() == 1, "the mine still reports the first era");
        _send(leaves[2]);
        uint256 created = leaves[0].amount + leaves[1].amount + leaves[2].amount;
        require(token.airdroppedTotal() == created, "three entitlements created in the first era");

        // The seed is fixed, and the next claim is in the same block.
        require(mine.advance() == CoreMine.Step.FixSeed, "advance fixes the waiting seed");
        require(mine.currentEra() == 2, "the second era has begun");
        vm.expectRevert(CoreToken.AirdropClosed.selector);
        _send(leaves[3]);

        // Nothing later creates the remainder: not the same claim again, not another leaf, not
        // after more epochs or a long time, not for an address that claimed in time.
        for (uint256 round = 0; round < 3; round++) {
            for (uint256 i = 0; i < leaves.length; i++) {
                vm.expectRevert(CoreToken.AirdropClosed.selector);
                _send(leaves[i]);
                vm.prank(leaves[i].account);
                vm.expectRevert(CoreToken.AirdropClosed.selector);
                token.claimAirdrop(leaves[i].account, leaves[i].amount, leaves[i].position, leaves[i].path);
            }
            _fixSeed(_startNext());
            vm.warp(miningVm.getBlockTimestamp() + 365 days);
        }
        require(mine.currentEra() == 3, "two eras on");
        require(token.airdroppedTotal() == created && token.totalSupply() == created, "the remainder was never created");
        require(token.balanceOf(leaves[3].account) == 0, "an address that did not claim in time has nothing");
    }

    /// An era is counted in seeded epochs, so void epochs keep claims open however long they last.
    function testVoidEpochsDoNotCloseClaims() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        for (uint256 number = 1; number <= 5; number++) {
            _startNext();
        }
        require(mine.latestEpoch() == 5 && mine.seededCount() == 0, "five epochs, none with a seed");
        _send(claim);
        require(token.balanceOf(claim.account) == 117_182_268648721039239267, "created after five void epochs");
    }

    // ------------------------------------------------------------------ the ceiling

    /// A list of ceiling - 3, 3 and 1 base units. The first two reach the ceiling exactly.
    function testTheCeilingIsReachedExactlyAndTheClaimThatWouldCrossItIsRefused() public {
        Claim[] memory leaves = _overList("one_unit_over");
        token = _token(leaves[0].root);
        _send(leaves[0]);
        _send(leaves[1]);
        require(token.airdroppedTotal() == CEILING, "the ceiling reached exactly");

        // One base unit asked for, none left.
        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAboveCeiling.selector, 1, 0));
        _send(leaves[2]);
        require(token.airdroppedTotal() == CEILING && token.totalSupply() == CEILING, "nothing above the ceiling");
        require(token.balanceOf(leaves[2].account) == 0, "the refused claim created nothing");
        require(!token.airdropClaimed(leaves[2].account), "and is not marked claimed");
    }

    function testTheClaimThatWouldCrossTheCeilingIsRefusedInAnotherOrder() public {
        Claim[] memory leaves = _overList("one_unit_over");
        token = _token(leaves[0].root);
        _send(leaves[2]);
        _send(leaves[1]);
        // Four base units created, so ceiling - 3 asked for with ceiling - 4 left.
        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAboveCeiling.selector, CEILING - 3, CEILING - 4));
        _send(leaves[0]);
        require(token.airdroppedTotal() == 4 && token.totalSupply() == 4, "four base units and no more");
    }

    function testDestroyingPrrpDoesNotMakeRoomUnderTheCeiling() public {
        Claim[] memory leaves = _overList("one_unit_over");
        token = _token(leaves[0].root);
        _send(leaves[0]);
        _send(leaves[1]);
        vm.prank(leaves[0].account);
        token.burn(CEILING - 3);
        require(token.totalSupply() == 3, "all but three base units destroyed");
        require(token.airdroppedTotal() == CEILING, "the counter is not lowered");

        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAboveCeiling.selector, 1, 0));
        _send(leaves[2]);
    }

    function testASingleEntitlementAboveTheCeilingIsRefused() public {
        Claim[] memory leaves = _overList("one_leaf_over");
        token = _token(leaves[0].root);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAboveCeiling.selector, CEILING + 1, CEILING));
        _send(leaves[0]);
        require(token.totalSupply() == 0, "nothing created");
    }

    /// An amount that does not fit beside the counter in 256 bits is refused in the same way.
    function testTheLargestAmountALeafCanStateIsRefused() public {
        Claim[] memory leaves = _overList("largest_amount");
        token = _token(leaves[0].root);
        _send(leaves[0]);
        vm.expectRevert(
            abi.encodeWithSelector(CoreToken.AirdropAboveCeiling.selector, type(uint256).max, CEILING - 1)
        );
        _send(leaves[1]);
        require(token.airdroppedTotal() == 1 && token.totalSupply() == 1, "one base unit and no more");
    }

    // ------------------------------------------------------------------ reads and the event

    function testReadsReturnTheRootTheCeilingTheCounterAndWhoHasClaimed() public {
        Claim[] memory leaves = _sevenLeaves();
        token = _token(leaves[0].root);
        require(
            token.airdropRoot() == 0xa747372f7cf0d21b092bb4c68b0deb962b916fbe051feaba51b17b4f48c9b6c1, "the root"
        );
        require(token.AIRDROP_CEILING() == 15_350_877_192982456140344000, "the ceiling");
        require(token.AIRDROP_LONGEST_PATH() == 32, "the longest path");
        require(token.airdroppedTotal() == 0, "nothing airdropped yet");
        require(!token.airdropClaimed(leaves[6].account), "not claimed");

        _send(leaves[6]);
        // The amount is the vector's, written out: 14,647,783.581090129904908397 PRRP.
        require(token.airdroppedTotal() == 14_647_783_581090129904908397, "the counter after one claim");
        require(token.airdropClaimed(leaves[6].account), "claimed");
        require(!token.airdropClaimed(leaves[5].account), "another address has not");
        require(
            token.airdropRoot() == 0xa747372f7cf0d21b092bb4c68b0deb962b916fbe051feaba51b17b4f48c9b6c1,
            "the root does not change"
        );
    }

    function testAClaimEmitsAirdropClaimedAndATransferFromNowhere() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        miningVm.recordLogs();
        vm.prank(STRANGER);
        token.claimAirdrop(claim.account, claim.amount, claim.position, claim.path);
        MiningVm.Log[] memory logs = miningVm.getRecordedLogs();

        require(logs.length == 2, "two events");
        require(logs[0].topics[0] == keccak256("Transfer(address,address,uint256)"), "a transfer");
        require(logs[0].topics[1] == bytes32(0), "from nowhere");
        require(logs[0].topics[2] == bytes32(uint256(uint160(claim.account))), "to the entitled address");
        require(logs[1].emitter == address(token), "the token's event");
        require(logs[1].topics[0] == keccak256("AirdropClaimed(address,uint256)"), "AirdropClaimed");
        require(logs[1].topics[1] == bytes32(uint256(uint160(claim.account))), "names the entitled address");
        require(abi.decode(logs[1].data, (uint256)) == 117_182_268648721039239267, "and the amount");
    }

    // ------------------------------------------------------------------ the order of the checks

    /// Each claim here fails two checks at once; the code returned shows which ran first.
    function testAfterTheSecondEraHasBegunAWrongPathIsRefusedAsClosed() public {
        Claim[] memory leaves = _sevenLeaves();
        token = _token(leaves[0].root);
        _send(leaves[0]);
        for (uint256 number = 1; number <= 3; number++) {
            _fixSeed(_startNext());
        }
        require(mine.currentEra() == 2, "the second era");

        Claim memory wrong = _refused("wrong-position");
        vm.expectRevert(CoreToken.AirdropClosed.selector);
        _send(wrong);
        // Closed comes before already claimed too.
        vm.expectRevert(CoreToken.AirdropClosed.selector);
        _send(leaves[0]);
    }

    function testInTheFirstEraAnAddressThatHasClaimedAndPresentsAWrongPathIsRefusedAsAlreadyClaimed() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        _send(claim);

        Claim memory wrong = _refused("wrong-position");
        require(wrong.account == claim.account, "the same address");
        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAlreadyClaimed.selector, claim.account));
        _send(wrong);
        wrong = _refused("wrong-amount");
        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAlreadyClaimed.selector, claim.account));
        _send(wrong);
    }

    function testBeforeTheEarliestStartAWrongPathIsRefusedAsClosed() public {
        Claim memory wrong = _refused("wrong-position");
        token = _token(wrong.root);
        vm.warp(T0 - 1);
        vm.expectRevert(CoreToken.AirdropClosed.selector);
        _send(wrong);
    }

    /// Both of the first two checks answer `airdrop_closed`, so the code cannot show their order.
    /// What shows it: before the earliest start the mine is not asked for its era at all, and from
    /// the earliest start it is asked once.
    function testTheTimeIsCheckedBeforeTheEra() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        vm.warp(T0 - 1);
        airdropVm.expectCall(address(mine), abi.encodeWithSignature("currentEra()"), 0);
        vm.expectRevert(CoreToken.AirdropClosed.selector);
        _send(claim);
    }

    function testFromTheEarliestStartTheMineIsAskedForItsEraOnce() public {
        Claim memory claim = _accepted("seven-leaves-first");
        token = _token(claim.root);
        airdropVm.expectCall(address(mine), abi.encodeWithSignature("currentEra()"), 1);
        _send(claim);
    }

    /// Claims are open only while the mine reports the first era. A creator that reports no era
    /// at all (here an address with no code, and a contract without the read) has not done so.
    function testACreatorThatReportsNoEraKeepsClaimsClosed() public {
        Claim memory claim = _accepted("seven-leaves-first");
        address[2] memory creators = [STRANGER, address(this)];
        for (uint256 i = 0; i < creators.length; i++) {
            token = new PrrpToken(creators[i], B, W, H, T0, claim.root);
            vm.expectRevert(CoreToken.AirdropClosed.selector);
            _send(claim);
            require(token.totalSupply() == 0, "nothing created");
        }
    }

    /// A leaf that is not under the root is refused as not entitled whatever its amount, so the
    /// tree is checked before the ceiling.
    function testAWrongPathAboveTheCeilingIsRefusedAsNotEntitled() public {
        Claim memory wrong = _refused("wrong-amount");
        wrong.amount = CEILING + 1;
        _requireNotEntitled(wrong);
    }

    // ------------------------------------------------------------------ size

    function testPrintsTheTokenCodeSizeWithTheClaim() public {
        token = _token(bytes32(0));
        uint256 deployed = address(token).code.length;
        uint256 creation = type(PrrpToken).creationCode.length;
        emit log_named_uint("PrrpToken with the airdrop claim, deployed code size (bytes; limit 24576)", deployed);
        emit log_named_uint(
            "PrrpToken with the airdrop claim, creation code size without constructor values (bytes; limit 49152)",
            creation
        );
        require(deployed > 0 && deployed <= 24_576, "deployed code within the HyperEVM limit");
        require(creation + 6 * 32 <= 49_152, "creation code within the HyperEVM limit");
    }

    // ------------------------------------------------------------------ helpers

    /// Move to the commitment deadline of the latest epoch and start the next one there, in a
    /// new block. An epoch left without a seed is void by then.
    function _startNext() internal returns (uint256 number) {
        uint256 latest = mine.latestEpoch();
        if (latest != 0) vm.warp(mine.epoch(latest).commitDeadline);
        vm.roll(miningVm.getBlockNumber() + 1);
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts the next epoch");
        return mine.latestEpoch();
    }

    /// Give the starting block of the latest epoch a hash, move one block on and fix the seed.
    function _fixSeed(uint256 number) internal {
        miningVm.setBlockhash(miningVm.getBlockNumber(), keccak256(abi.encode("starting block", number)));
        vm.roll(miningVm.getBlockNumber() + 1);
        require(number == mine.latestEpoch(), "only the latest epoch can receive a seed");
        require(mine.advance() == CoreMine.Step.FixSeed, "advance fixes the waiting seed");
    }

    /// A token built with the claim's root refuses the claim as `airdrop_not_entitled` and
    /// creates nothing.
    function _requireNotEntitled(Claim memory claim) internal {
        token = _token(claim.root);
        vm.expectRevert(CoreToken.AirdropNotEntitled.selector);
        _send(claim);
        require(token.totalSupply() == 0 && token.airdroppedTotal() == 0, "nothing created");
        require(!token.airdropClaimed(claim.account), "not marked claimed");
    }

    function _send(Claim memory claim) internal {
        token.claimAirdrop(claim.account, claim.amount, claim.position, claim.path);
    }

    function _token(bytes32 root) internal returns (PrrpToken) {
        return new PrrpToken(address(mine), B, W, H, T0, root);
    }
}
