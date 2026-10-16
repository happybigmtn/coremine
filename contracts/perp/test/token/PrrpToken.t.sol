// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreToken} from "../../src/core/CoreToken.sol";

import {PrrpToken} from "../../src/token/PrrpToken.sol";
import {PrrpChainRules} from "../../src/chains/common/PrrpChainRules.sol";
import {vm} from "../Vm.sol";
import {PUBLIC_CHAIN} from "prrp-chain-facts/ChainFacts.sol";

/// @notice The two key cheatcodes these tests need beyond the shared `Vm.sol`. The keys are
/// throwaway numbers written in this file; no real key is loaded.
interface SignerVm {
    function addr(uint256 privateKey) external pure returns (address);
    function sign(uint256 privateKey, bytes32 digest) external pure returns (uint8 v, bytes32 r, bytes32 s);
}

SignerVm constant signer = SignerVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice The PRRP token seen by a holder and by its creator (specification annex
/// `token-and-mining.md`, sections 1.1 to 1.3). The test contract itself stands for the mining
/// contract: it is the address named as creator. Values here are short test values on the local
/// chain: the budget halves every three work windows. The schedule with the specification's
/// constants is in `PrrpTokenSchedule.t.sol`.
contract PrrpTokenTest {
    uint256 constant B = 1000 ether; // epoch budget
    uint256 constant W = 100; // work-window length, seconds
    uint256 constant H = 3; // era length, work windows
    uint256 constant T0 = 1_000_000; // earliest time mining may start

    address constant ALICE = address(0xA11CE);
    address constant BOB = address(0xB0B);

    PrrpToken token;

    function setUp() public {
        vm.chainId(31337);
        vm.warp(T0);
        token = new PrrpToken(address(this), B, W, H, T0, bytes32(0));
    }

    function testTransferMovesExactlyTheStatedAmount() public {
        vm.warp(T0 + W);
        token.mint(ALICE, 700 ether);

        vm.prank(ALICE);
        require(token.transfer(BOB, 123 ether + 1), "transfer returns true");

        require(token.balanceOf(ALICE) == 577 ether - 1, "sender is debited the stated amount");
        require(token.balanceOf(BOB) == 123 ether + 1, "receiver is credited the stated amount");
        require(token.totalSupply() == 700 ether, "a transfer creates and destroys nothing");
        require(token.decimals() == 18, "18 decimals");
    }

    // ---- who can create ----

    function testReadsNameTheCreatorAndTheSchedule() public view {
        require(token.creator() == address(this), "creator");
        require(token.epochBudget() == B, "B");
        require(token.workWindow() == W, "W");
        require(token.eraLength() == H, "H");
        require(token.earliestStart() == T0, "t0");
        require(keccak256(bytes(token.name())) == keccak256("PRRP"), "name");
        require(keccak256(bytes(token.symbol())) == keccak256("PRRP"), "symbol");
    }

    function testCreationByAnyoneButTheCreatorIsRefused() public {
        vm.warp(T0 + 10 * W);
        vm.prank(ALICE);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.NotCreator.selector, ALICE));
        token.mint(ALICE, 1);

        // Holding PRRP gives no right to create it.
        token.mint(BOB, 5 ether);
        vm.prank(BOB);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.NotCreator.selector, BOB));
        token.mint(BOB, 1);
        require(token.minedTotal() == 5 ether, "only the creator's creation counted");
    }

    function testFuzzCreationByAnyOtherAddressIsRefused(address caller, address to, uint256 amount) public {
        if (caller == address(this)) return;
        vm.warp(T0 + 10 * W);
        vm.prank(caller);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.NotCreator.selector, caller));
        token.mint(to, amount);
    }

    // ---- the ceiling over time: one budget for each whole work window, halved every H windows ----

    function testNothingIsCreatedBeforeOneWholeWorkWindowHasPassed() public {
        uint256[4] memory times = [T0 - 1, T0, T0 + 1, T0 + W - 1];
        for (uint256 i = 0; i < times.length; i++) {
            vm.warp(times[i]);
            require(token.minedCeiling() == 0, "ceiling is zero");
            vm.expectRevert();
            token.mint(ALICE, 1);
        }
        require(token.minedTotal() == 0 && token.totalSupply() == 0, "nothing created");
    }

    function testEvenACreationOfZeroIsRefusedBeforeOneWholeWorkWindowHasPassed() public {
        vm.warp(T0 - 1);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.MintBeforeFirstWindowEnds.selector, T0 - 1));
        token.mint(ALICE, 0);
        vm.warp(T0 + W - 1);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.MintBeforeFirstWindowEnds.selector, T0 + W - 1));
        token.mint(ALICE, 0);
    }

    function testCeilingRisesByOneBudgetPerWholeWorkWindowAndTheBudgetHalvesEachEra() public {
        vm.warp(T0 + W);
        require(token.minedCeiling() == 1000 ether, "one window");
        token.mint(ALICE, 1000 ether);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.MintAboveCeiling.selector, 1000 ether + 1, 1000 ether));
        token.mint(ALICE, 1);

        vm.warp(T0 + 2 * W - 1);
        require(token.minedCeiling() == 1000 ether, "a part of a window adds nothing");
        vm.expectRevert(abi.encodeWithSelector(CoreToken.MintAboveCeiling.selector, 1000 ether + 1, 1000 ether));
        token.mint(ALICE, 1);

        vm.warp(T0 + 2 * W);
        require(token.minedCeiling() == 2000 ether, "two windows");
        token.mint(BOB, 1);

        // Three windows at 1,000 and two at 500.
        vm.warp(T0 + 5 * W + 37);
        require(token.minedCeiling() == 4000 ether, "five windows and a part");
        vm.expectRevert(abi.encodeWithSelector(CoreToken.MintAboveCeiling.selector, 4000 ether + 1, 4000 ether));
        token.mint(ALICE, 3000 ether);
        token.mint(ALICE, 3000 ether - 1);
        require(token.minedTotal() == 4000 ether, "exactly at the ceiling");
        vm.expectRevert(abi.encodeWithSelector(CoreToken.MintAboveCeiling.selector, 4000 ether + 1, 4000 ether));
        token.mint(ALICE, 1);

        // Three at 1,000, three at 500, one at 250.
        vm.warp(T0 + 7 * W);
        require(token.minedCeiling() == 4750 ether, "seven windows");
    }

    // ---- approval by signature (EIP-2612) ----

    uint256 constant HOLDER_KEY = 0xA11CE5EED; // a throwaway test key, never used anywhere else
    uint256 constant OTHER_KEY = 0xB0B5EED;
    address constant SPENDER = address(0x5BE4DE5);

    /// The digest a wallet signs, built here from the EIP-712 and EIP-2612 texts and not read
    /// from the token.
    function _permitDigest(
        uint256 chainNumber,
        address owner,
        address spender,
        uint256 value,
        uint256 nonce,
        uint256 deadline
    ) internal view returns (bytes32) {
        bytes32 domain = keccak256(
            abi.encode(
                keccak256("EIP712Domain(string name,string version,uint256 chainId,address verifyingContract)"),
                keccak256("PRRP"),
                keccak256("1"),
                chainNumber,
                address(token)
            )
        );
        bytes32 message = keccak256(
            abi.encode(
                keccak256("Permit(address owner,address spender,uint256 value,uint256 nonce,uint256 deadline)"),
                owner,
                spender,
                value,
                nonce,
                deadline
            )
        );
        return keccak256(abi.encodePacked(hex"1901", domain, message));
    }

    function _fundHolder() internal returns (address holder) {
        holder = signer.addr(HOLDER_KEY);
        vm.warp(T0 + W);
        token.mint(holder, 700 ether);
    }

    function testApprovalBySignatureNeedsNoTransactionFromTheHolder() public {
        address holder = _fundHolder();
        uint256 deadline = T0 + W + 600;
        (uint8 v, bytes32 r, bytes32 s) =
            signer.sign(HOLDER_KEY, _permitDigest(31337, holder, SPENDER, 250 ether, 0, deadline));

        // Anyone may deliver the signature; here a third party does.
        vm.prank(BOB);
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);

        require(token.allowance(holder, SPENDER) == 250 ether, "allowance is the signed value");
        require(token.nonces(holder) == 1, "the holder's nonce is used");
        require(token.balanceOf(holder) == 700 ether, "approving moves nothing");

        vm.prank(SPENDER);
        token.transferFrom(holder, BOB, 100 ether);
        require(token.balanceOf(holder) == 600 ether && token.balanceOf(BOB) == 100 ether, "spender moves PRRP");
        require(token.allowance(holder, SPENDER) == 150 ether, "allowance is spent");
    }

    function testASignedApprovalCannotBeUsedTwice() public {
        address holder = _fundHolder();
        uint256 deadline = T0 + W + 600;
        (uint8 v, bytes32 r, bytes32 s) =
            signer.sign(HOLDER_KEY, _permitDigest(31337, holder, SPENDER, 250 ether, 0, deadline));
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);
        vm.prank(SPENDER);
        token.transferFrom(holder, BOB, 250 ether);

        vm.expectRevert();
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);
        require(token.allowance(holder, SPENDER) == 0, "allowance is not restored");
    }

    function testASignedApprovalIsRefusedAfterItsDeadline() public {
        address holder = _fundHolder();
        uint256 deadline = T0 + W + 600;
        (uint8 v, bytes32 r, bytes32 s) =
            signer.sign(HOLDER_KEY, _permitDigest(31337, holder, SPENDER, 250 ether, 0, deadline));
        vm.warp(deadline + 1);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.PermitExpired.selector, deadline));
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);

        vm.warp(deadline); // the deadline itself is still in time
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);
        require(token.allowance(holder, SPENDER) == 250 ether, "accepted at the deadline");
    }

    function testASignedApprovalIsRefusedWhenAnythingDiffersFromWhatWasSigned() public {
        address holder = _fundHolder();
        uint256 deadline = T0 + W + 600;
        (uint8 v, bytes32 r, bytes32 s) =
            signer.sign(HOLDER_KEY, _permitDigest(31337, holder, SPENDER, 250 ether, 0, deadline));

        vm.expectRevert();
        token.permit(holder, SPENDER, 251 ether, deadline, v, r, s); // another value
        vm.expectRevert();
        token.permit(holder, BOB, 250 ether, deadline, v, r, s); // another spender
        vm.expectRevert();
        token.permit(holder, SPENDER, 250 ether, deadline + 1, v, r, s); // another deadline
        vm.expectRevert();
        token.permit(ALICE, SPENDER, 250 ether, deadline, v, r, s); // another holder

        // Signed by someone who is not the holder.
        (v, r, s) = signer.sign(OTHER_KEY, _permitDigest(31337, holder, SPENDER, 250 ether, 0, deadline));
        vm.expectRevert();
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);

        // Signed for the same token address on another chain.
        (v, r, s) = signer.sign(HOLDER_KEY, _permitDigest(998, holder, SPENDER, 250 ether, 0, deadline));
        vm.expectRevert();
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);

        // Signed with a nonce that is not the holder's next one.
        (v, r, s) = signer.sign(HOLDER_KEY, _permitDigest(31337, holder, SPENDER, 250 ether, 1, deadline));
        vm.expectRevert();
        token.permit(holder, SPENDER, 250 ether, deadline, v, r, s);

        require(token.allowance(holder, SPENDER) == 0 && token.allowance(holder, BOB) == 0, "no allowance given");
        require(token.nonces(holder) == 0, "no nonce used");
    }

    // ---- destroying ----

    function testHolderDestroysItsOwnPerp() public {
        vm.warp(T0 + W);
        token.mint(ALICE, 700 ether);
        token.mint(BOB, 300 ether);

        vm.prank(ALICE);
        token.burn(200 ether);

        require(token.balanceOf(ALICE) == 500 ether, "holder's balance falls by the amount");
        require(token.balanceOf(BOB) == 300 ether, "nobody else's balance moves");
        require(token.minedTotal() == 1000 ether, "the mined total is not lowered");
        require(token.totalSupply() == 800 ether, "supply is mined less destroyed");
    }

    function testHolderCannotDestroyMoreThanItHolds() public {
        vm.warp(T0 + W);
        token.mint(ALICE, 700 ether);
        token.mint(BOB, 300 ether);
        vm.prank(BOB);
        vm.expectRevert();
        token.burn(300 ether + 1);
        require(token.totalSupply() == 1000 ether, "nothing destroyed");
    }

    function testNobodyDestroysAnotherHoldersPerp() public {
        vm.warp(T0 + W);
        token.mint(ALICE, 700 ether);
        // Even with an unlimited allowance and even for the creator, there is no way to destroy
        // PRRP held by someone else: an allowance only lets the spender move it.
        vm.prank(ALICE);
        token.approve(BOB, type(uint256).max);
        vm.prank(ALICE);
        token.approve(address(this), type(uint256).max);

        address[2] memory callers = [BOB, address(this)];
        for (uint256 i = 0; i < callers.length; i++) {
            vm.prank(callers[i]);
            (bool ok,) = address(token).call(abi.encodeWithSignature("burnFrom(address,uint256)", ALICE, 1 ether));
            require(!ok, "no burnFrom");
            vm.prank(callers[i]);
            (ok,) = address(token).call(abi.encodeWithSignature("burn(address,uint256)", ALICE, 1 ether));
            require(!ok, "no burn of a named holder");
            vm.prank(callers[i]);
            vm.expectRevert();
            token.transferFrom(ALICE, address(0), 1 ether);
            vm.prank(callers[i]);
            vm.expectRevert();
            token.burn(1 ether); // the caller holds nothing
        }
        require(token.balanceOf(ALICE) == 700 ether, "holder keeps everything");
        require(token.totalSupply() == 700 ether, "nothing destroyed");
    }

    function testDestroyingDoesNotMakeRoomUnderTheCeiling() public {
        vm.warp(T0 + W);
        token.mint(ALICE, 1000 ether);
        vm.prank(ALICE);
        token.burn(1000 ether);
        vm.expectRevert(abi.encodeWithSelector(CoreToken.MintAboveCeiling.selector, 1000 ether + 1, 1000 ether));
        token.mint(ALICE, 1);
    }

    // ---- constructor ----

    function testConstructorRefusesAZeroWorkWindowEraLengthOrCreator() public {
        vm.expectRevert(CoreToken.ZeroWorkWindow.selector);
        new PrrpToken(address(this), B, 0, H, T0, bytes32(0));
        vm.expectRevert(CoreToken.ZeroEraLength.selector);
        new PrrpToken(address(this), B, W, 0, T0, bytes32(0));
        vm.expectRevert(CoreToken.ZeroCreator.selector);
        new PrrpToken(address(0), B, W, H, T0, bytes32(0));
    }

    /// A budget so large that the sum of the schedule would not fit in 256 bits.
    function testConstructorRefusesAScheduleWhoseSumWouldOverflow() public {
        vm.expectRevert(CoreToken.ScheduleTooLarge.selector);
        new PrrpToken(address(this), 1 << 254, W, 2, T0, bytes32(0));
        vm.expectRevert(CoreToken.ScheduleTooLarge.selector);
        new PrrpToken(address(this), type(uint256).max, W, 1, T0, bytes32(0));
        new PrrpToken(address(this), (1 << 254) - 1, W, 2, T0, bytes32(0));
    }

    function testNoConfigurationIsApprovedForAPublicChainYet() public {
        vm.chainId(PUBLIC_CHAIN);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpToken(address(this), B, W, H, T0, bytes32(0));
        vm.chainId(999);
        vm.expectRevert(abi.encodeWithSelector(PrrpChainRules.ChainNotListed.selector, 999));
        new PrrpToken(address(this), B, W, H, T0, bytes32(0));
    }
}
