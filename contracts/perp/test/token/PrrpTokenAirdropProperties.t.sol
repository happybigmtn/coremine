// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreToken} from "../../src/core/CoreToken.sol";

import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {vm} from "../Vm.sol";
import {AirdropLists, Claim} from "./AirdropLists.sol";

/// @notice TEST ONLY. Stands where the mining contract stands: it is the address the token names
/// as its creator, it reports an era that a test sets, and it asks the token for PRRP in every
/// way it has, including through the airdrop claim.
contract StandInMine {
    PrrpToken public token;
    uint256 public currentEra = 1;

    /// The token must name this contract in its constructor, so it is told the token afterwards.
    function aim(PrrpToken token_) external {
        token = token_;
    }

    function setEra(uint256 era) external {
        currentEra = era;
    }

    function ask(address to, uint256 amount) external returns (bool created) {
        try token.mint(to, amount) {
            return true;
        } catch {
            return false;
        }
    }

    /// Ask for 2^255, then 2^254, and so on down to 1, keeping whatever is granted. If any room is
    /// left under the mined ceiling this takes all of it, to the last base unit.
    function takeEverything() external {
        for (uint256 bit = 256; bit > 0; bit--) {
            try token.mint(address(this), 1 << (bit - 1)) {} catch {}
        }
    }

    function claim(address account, uint256 amount, uint256 position, bytes32[] calldata path)
        external
        returns (bool created)
    {
        try token.claimAirdrop(account, amount, position, path) {
            return true;
        } catch {
            return false;
        }
    }
}

/// @notice Properties of the PRRP token's two creation paths (specification, Testing Decisions,
/// "Properties that must hold", 1 and 7): supply equals mined plus airdropped less destroyed,
/// neither counter falls, neither path can use the other's allowance, and an entitlement is
/// created at most once, only for its own address and only while claims are open.
///
/// Short test values for mining: the budget is 1,000 PRRP and halves every three work windows of
/// 100 seconds. The airdrop list is the published artificial list of seven, whose entitlements
/// sum to the ceiling exactly; its claims are read from the file the reference model wrote.
contract PrrpTokenAirdropPropertiesTest is AirdropLists {
    uint256 constant B = 1000 ether;
    uint256 constant W = 100;
    uint256 constant H = 3;
    uint256 constant T0 = 1_000_000;

    // Specification, sections 1.2 and 6: 15,350,877.192982456140344 PRRP, in base units.
    uint256 constant CEILING = 15_350_877_192982456140344000;
    // Everything this short schedule can ever create: 6,000 PRRP less the 87 base units the
    // halvings drop, the figure ticket 14's tests use.
    uint256 constant LIFETIME_MINED = 5999_999999999999999913;

    StandInMine mine;
    PrrpToken token;
    Claim[] leaves;

    function setUp() public {
        vm.chainId(31337);
        _readLists();
        vm.warp(T0 - 200);
        Claim[] memory seven = _sevenLeaves();
        for (uint256 i = 0; i < seven.length; i++) {
            leaves.push(seven[i]);
        }
        mine = new StandInMine();
        token = new PrrpToken(address(mine), B, W, H, T0, seven[0].root);
        mine.aim(token);
    }

    // ------------------------------------------------------------------ the two allowances

    function testTheMineCannotUseTheAirdropAllowance() public {
        vm.warp(T0 + 250); // two whole windows: 2,000 PRRP may have been mined
        require(!mine.ask(address(mine), 2000 ether + 1), "one base unit above the mined ceiling is refused");
        require(!mine.ask(address(mine), CEILING), "the airdrop ceiling is not the mine's to ask for");
        mine.takeEverything();
        require(token.minedTotal() == 2000 ether, "the mined ceiling and no more");
        require(token.airdroppedTotal() == 0, "the airdrop counter did not move");
        require(token.totalSupply() == 2000 ether, "supply is what was mined");
        require(!mine.ask(address(mine), 1), "nothing more while the whole airdrop is unclaimed");
    }

    function testTheMineSendingAClaimCreatesNothingForItself() public {
        vm.warp(T0);
        require(mine.claim(leaves[0].account, leaves[0].amount, leaves[0].position, leaves[0].path), "accepted");
        require(token.balanceOf(leaves[0].account) == leaves[0].amount, "created for the entitled address");
        require(token.balanceOf(address(mine)) == 0, "nothing for the mine");
        require(token.minedTotal() == 0, "and nothing counted as mined");

        // Another leaf's amount, position and path, in the mine's own name.
        require(!mine.claim(address(mine), leaves[1].amount, leaves[1].position, leaves[1].path), "refused");
        require(token.balanceOf(address(mine)) == 0 && token.airdroppedTotal() == leaves[0].amount, "nothing created");
    }

    function testAClaimNeverUsesTheMinedAllowance() public {
        vm.warp(T0 + 250);
        for (uint256 i = 0; i < leaves.length; i++) {
            token.claimAirdrop(leaves[i].account, leaves[i].amount, leaves[i].position, leaves[i].path);
            require(token.minedTotal() == 0, "a claim does not move the mined counter");
        }
        require(token.airdroppedTotal() == CEILING, "the whole airdrop");
        // The mine still has exactly the two windows it had.
        mine.takeEverything();
        require(token.minedTotal() == 2000 ether, "the mined ceiling is what it was");
        require(token.totalSupply() == CEILING + 2000 ether, "supply is the two counters");
    }

    /// Both lifetime ceilings reached exactly, and destroying PRRP restores neither.
    function testBothLifetimeCeilingsAreReachedExactlyAndDestroyingRestoresNeither() public {
        vm.warp(T0);
        for (uint256 i = 0; i < leaves.length; i++) {
            token.claimAirdrop(leaves[i].account, leaves[i].amount, leaves[i].position, leaves[i].path);
        }
        vm.warp(T0 + 1_000_000); // long past the seventy-sixth era of this short schedule
        mine.takeEverything();
        require(token.airdroppedTotal() == CEILING, "the airdrop ceiling, exactly");
        require(token.minedTotal() == LIFETIME_MINED, "the lifetime mined ceiling, exactly");
        require(token.totalSupply() == CEILING + LIFETIME_MINED, "the largest supply of this schedule");

        vm.prank(address(mine));
        token.burn(LIFETIME_MINED);
        vm.prank(leaves[6].account);
        token.burn(leaves[6].amount);
        require(token.totalSupply() == CEILING - leaves[6].amount, "supply fell by what was destroyed");
        require(token.airdroppedTotal() == CEILING && token.minedTotal() == LIFETIME_MINED, "neither counter fell");
        require(!mine.ask(address(mine), 1), "no room to mine again");
        vm.expectRevert(abi.encodeWithSelector(CoreToken.AirdropAlreadyClaimed.selector, leaves[6].account));
        token.claimAirdrop(leaves[6].account, leaves[6].amount, leaves[6].position, leaves[6].path);
    }

    // ------------------------------------------------------------------ arbitrary sequences

    // The test's own books: what the mine was granted, the listed amounts of the claims the test
    // predicted would succeed, what holders destroyed, and which leaves have been claimed.
    uint256 mined;
    uint256 airdropped;
    uint256 destroyed;
    bool[7] claimed;

    function _holder(uint256 index) internal view returns (address) {
        index %= leaves.length + 3;
        return index < leaves.length ? leaves[index].account : address(uint160(0xAC7000 + index));
    }

    /// A claim for a listed address, sent by anyone. One in four states a wrong amount. The test
    /// predicts the outcome from its own books, the time and the era.
    function _claimStep(uint256 a, uint256 b) internal {
        Claim memory claim = leaves[a % 7];
        bool wrong = b % 4 == 0;
        bool expected = block.timestamp >= T0 && mine.currentEra() == 1 && !claimed[a % 7] && !wrong;
        address sender = _holder(b >> 2);
        uint256 senderBefore = token.balanceOf(sender);
        uint256 accountBefore = token.balanceOf(claim.account);
        vm.prank(sender);
        try token.claimAirdrop(claim.account, claim.amount + (wrong ? 1 : 0), claim.position, claim.path) {
            require(expected, "a claim succeeded that should have been refused");
            claimed[a % 7] = true;
            airdropped += claim.amount;
            require(token.balanceOf(claim.account) == accountBefore + claim.amount, "created for its address");
            require(sender == claim.account || token.balanceOf(sender) == senderBefore, "nothing for the sender");
        } catch {
            require(!expected, "a claim was refused that should have succeeded");
            require(token.balanceOf(claim.account) == accountBefore, "a refused claim creates nothing");
        }
    }

    function _otherStep(uint256 kind, uint256 a, uint256 b) internal {
        if (kind == 3) {
            // The mine asks for something between nothing and two budgets.
            uint256 amount = (2 * B * a) / 1023;
            if (mine.ask(_holder(b), amount)) mined += amount;
        } else if (kind == 4) {
            address from = _holder(a);
            uint256 amount = (token.balanceOf(from) * (b % 5)) / 4;
            vm.prank(from);
            token.transfer(_holder(b >> 3), amount);
        } else if (kind == 5) {
            address from = _holder(a);
            uint256 amount = (token.balanceOf(from) * (b % 5)) / 4;
            vm.prank(from);
            token.burn(amount);
            destroyed += amount;
        } else if (kind == 6) {
            vm.warp(block.timestamp + a);
        } else if (a % 8 == 0) {
            // Seldom, so that most sequences keep claims open for a while. An era never falls.
            mine.setEra(mine.currentEra() + 1);
        }
    }

    /// Each step is one claim, creation by the mine, transfer, destruction, passage of time or
    /// advance of the era, chosen by the fuzzer. The test compares its own books with the token
    /// after every step.
    function testFuzzSupplyEqualsMinedPlusAirdroppedLessDestroyed(uint256[] memory steps) public {
        uint256 count = steps.length < 48 ? steps.length : 48;
        for (uint256 i = 0; i < count; i++) {
            uint256 kind = steps[i] % 8;
            uint256 minedBefore = token.minedTotal();
            uint256 airdroppedBefore = token.airdroppedTotal();

            if (kind <= 2) {
                _claimStep((steps[i] >> 8) % 1024, (steps[i] >> 24) % 1024);
                require(token.minedTotal() == minedBefore, "a claim never changes the mined counter");
            } else {
                _otherStep(kind, (steps[i] >> 8) % 1024, (steps[i] >> 24) % 1024);
                require(token.airdroppedTotal() == airdroppedBefore, "only a claim changes the airdrop counter");
            }

            require(token.minedTotal() == mined, "the mined counter is what the mine was granted");
            require(token.airdroppedTotal() == airdropped, "the airdrop counter is the listed amounts claimed");
            require(token.minedTotal() >= minedBefore, "the mined counter never falls");
            require(token.airdroppedTotal() >= airdroppedBefore, "the airdrop counter never falls");
            require(
                token.totalSupply() == mined + airdropped - destroyed, "supply is mined plus airdropped less destroyed"
            );
            require(token.airdroppedTotal() <= CEILING, "airdropped PRRP within its ceiling");
            require(token.minedTotal() <= LIFETIME_MINED, "mined PRRP within its lifetime ceiling");
        }

        uint256 held = token.balanceOf(address(mine));
        for (uint256 index = 0; index < leaves.length + 3; index++) {
            held += token.balanceOf(_holder(index));
        }
        require(held == token.totalSupply(), "the holders hold the whole supply");
    }

    /// The same books over a sequence written out, so that every kind of step is certain to run:
    /// claims before the start, in the first era and after it; mining, a transfer, a destruction.
    function testAWrittenSequenceKeepsTheBooks() public {
        _claimStep(0, 1); // before the earliest start: refused
        vm.warp(T0 + 100);
        _claimStep(0, 1); // leaf 0, sent by a stranger
        _claimStep(0, 1); // again: refused
        _claimStep(1, 0); // leaf 1 with a wrong amount: refused
        _claimStep(6, 6); // leaf 6
        _otherStep(3, 511, 8); // the mine asks for about one budget
        _otherStep(4, 6, 2 + 8); // leaf 6's holder sends half of what it has
        _otherStep(5, 0, 4); // leaf 0's holder destroys everything it has
        mine.setEra(2);
        _claimStep(2, 1); // after the first era: refused

        // The two listed amounts, written out, and nothing else.
        require(airdropped == 117_182_268648721039239267 + 14_647_783_581090129904908397, "two claims");
        require(token.airdroppedTotal() == airdropped, "the airdrop counter");
        require(mined > 0 && token.minedTotal() == mined, "the mined counter");
        require(destroyed == 117_182_268648721039239267, "leaf 0's entitlement was destroyed");
        require(token.totalSupply() == mined + 14_647_783_581090129904908397, "supply");
    }
}
