// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreToken} from "../../src/core/CoreToken.sol";

import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {vm} from "../Vm.sol";

interface TokenFuzzAssumptions {
    function assume(bool condition) external;
}

/// @notice TEST ONLY. A creator written to misbehave: it is the address the token names as its
/// creator and it asks for as much PRRP as it can get, in every way it has.
contract GreedyCreator {
    PrrpToken public token;

    /// The token must name this contract in its constructor, so it is told the token afterwards.
    function aim(PrrpToken token_) external {
        token = token_;
    }

    function ask(uint256 amount) external returns (bool created) {
        try token.mint(address(this), amount) {
            return true;
        } catch {
            return false;
        }
    }

    /// Ask for 2^255, then 2^254, and so on down to 1, keeping whatever is granted. If any room is
    /// left under the ceiling this takes all of it, to the last base unit.
    function takeEverything() external {
        for (uint256 bit = 256; bit > 0; bit--) {
            try token.mint(address(this), 1 << (bit - 1)) {} catch {}
        }
    }

    /// Ask many times for the same amount within one transaction.
    function askRepeatedly(uint256 amount, uint256 times) external returns (uint256 granted) {
        for (uint256 i = 0; i < times; i++) {
            try token.mint(address(uint160(0x1000 + i)), amount) {
                granted++;
            } catch {}
        }
    }
}

/// @notice Properties of the PRRP token (specification, Testing Decisions, "Properties that must
/// hold", 1 and 3): supply equals mined less destroyed, the mined total never passes the ceiling
/// for the current time and is never lowered, and nothing changes the creator or the schedule.
/// Short test values: the budget is 1,000 PRRP and halves every three work windows of 100 seconds.
contract PrrpTokenPropertiesTest {
    event log_named_uint(string key, uint256 val);

    uint256 constant B = 1000 ether;
    uint256 constant W = 100;
    uint256 constant H = 3;
    uint256 constant T0 = 1_000_000;

    PrrpToken token;
    GreedyCreator greedy;
    PrrpToken greedyToken;

    function setUp() public {
        vm.chainId(31337);
        vm.warp(T0 - 500);
        token = new PrrpToken(address(this), B, W, H, T0, bytes32(0));
        greedy = new GreedyCreator();
        greedyToken = new PrrpToken(address(greedy), B, W, H, T0, bytes32(0));
        greedy.aim(greedyToken);
    }

    // ---- a creator written to misbehave ----

    function testMisbehavingCreatorGetsNothingBeforeOneWorkWindowHasPassed() public {
        uint256[5] memory times = [T0 - 500, T0 - 1, T0, T0 + 50, T0 + 99];
        uint256[6] memory asks = [uint256(1), 1 ether, B, B + 1, 1 << 255, type(uint256).max];
        for (uint256 i = 0; i < times.length; i++) {
            vm.warp(times[i]);
            for (uint256 j = 0; j < asks.length; j++) {
                require(!greedy.ask(asks[j]), "refused whatever is asked");
            }
            greedy.takeEverything();
            require(greedy.askRepeatedly(1, 20) == 0, "refused however often it is asked");
            require(greedyToken.minedTotal() == 0, "nothing created");
            require(greedyToken.totalSupply() == 0, "no supply");
        }
    }

    function testMisbehavingCreatorNeverPassesTheCeilingAtSeveralTimes() public {
        // After 1 whole window: 1,000. After 3 and a half: 3,000. After 4: 3,500. After 10:
        // 3 x 1,000 + 3 x 500 + 3 x 250 + 125 = 5,375. After 10,000, long past the seventy-sixth
        // era: 6,000 less the 87 base units dropped by the halvings.
        uint256[5] memory times = [T0 + 100, T0 + 350, T0 + 400, T0 + 1000, T0 + 1_000_000];
        uint256[5] memory ceilings =
            [uint256(1000 ether), 3000 ether, 3500 ether, 5375 ether, 5999_999999999999999913];
        for (uint256 i = 0; i < times.length; i++) {
            vm.warp(times[i]);
            require(!greedy.ask(type(uint256).max), "the largest number is refused");
            require(!greedy.ask(ceilings[i] + 1), "one base unit above the ceiling is refused");
            greedy.takeEverything();
            require(greedyToken.minedTotal() == ceilings[i], "it reaches the ceiling and no more");
            require(greedyToken.totalSupply() == ceilings[i], "supply is what was created");
            require(!greedy.ask(1), "one more base unit is refused");
            require(greedy.askRepeatedly(1, 20) == 0, "and refused however often it is asked");
            require(greedyToken.minedTotal() == ceilings[i], "still at the ceiling");
        }
    }

    function testMisbehavingCreatorAskingInPiecesStopsAtTheCeiling() public {
        vm.warp(T0 + 250); // two whole windows: 2,000
        require(greedy.askRepeatedly(300 ether, 50) == 6, "six pieces of 300 fit under 2,000");
        require(greedyToken.minedTotal() == 1800 ether, "1,800 created");
        require(!greedy.ask(200 ether + 1), "one base unit too many");
        require(greedy.ask(200 ether), "exactly the room left");
        require(greedyToken.minedTotal() == 2000 ether, "2,000 created");
    }

    function testFuzzMisbehavingCreatorStaysUnderTheCeiling(uint32 elapsed, uint256 firstAsk) public {
        vm.warp(T0 + elapsed);
        greedy.ask(firstAsk);
        greedy.takeEverything();
        // The ceiling counted one window at a time; windows after the seventy-sixth era add nothing.
        uint256 ceiling = 0;
        uint256 window = 1;
        for (uint256 end = T0 + W; end <= T0 + uint256(elapsed) && window <= 76 * H; end += W) {
            ceiling += B >> ((window - 1) / H);
            window++;
        }
        require(greedyToken.minedTotal() == ceiling, "all of the ceiling and no more");
        require(greedyToken.totalSupply() == ceiling, "supply is what was created");
        require(!greedy.ask(1), "nothing more");
    }

    // ---- supply equals created less destroyed, over arbitrary sequences ----

    function _actor(uint256 index) internal pure returns (address) {
        return address(uint160(0xAC7000 + index));
    }

    /// Each step is one creation, transfer, spend of an allowance, destruction or passage of time,
    /// chosen by the fuzzer. The test keeps its own books and compares them with the token after
    /// every step. It also predicts whether each call succeeds.
    function testFuzzSupplyEqualsCreatedLessDestroyed(uint256[] memory steps) public {
        uint256 count = steps.length < 40 ? steps.length : 40;
        uint256[4] memory held;
        uint256 created;
        uint256 destroyed;
        uint256 time = T0 - 500;
        uint256 windows; // whole work windows since T0, counted as time passes
        uint256 ceiling; // the budgets of those windows, added one at a time
        uint256 nextWindowEnd = T0 + W;

        for (uint256 i = 0; i < count; i++) {
            uint256 step = steps[i];
            uint256 kind = step % 5;
            uint256 who = (step >> 8) % 4;
            uint256 other = (step >> 16) % 4;
            uint256 raw = step >> 24;

            if (kind == 0) {
                time += raw % (3 * W);
                vm.warp(time);
                while (nextWindowEnd <= time) {
                    ceiling += B >> (windows / H); // 40 steps reach at most the fortieth era
                    windows++;
                    nextWindowEnd += W;
                }
            } else if (kind == 1) {
                uint256 amount = raw % (2 * B);
                bool expected = windows > 0 && created + amount <= ceiling;
                try token.mint(_actor(who), amount) {
                    require(expected, "a creation succeeded that the ceiling forbids");
                    held[who] += amount;
                    created += amount;
                } catch {
                    require(!expected, "a creation under the ceiling was refused");
                }
            } else if (kind == 2) {
                uint256 amount = raw % (held[who] + held[who] / 4 + 2);
                vm.prank(_actor(who));
                try token.transfer(_actor(other), amount) {
                    require(amount <= held[who], "a transfer moved more than was held");
                    held[who] -= amount;
                    held[other] += amount;
                } catch {
                    require(amount > held[who], "a covered transfer was refused");
                }
            } else if (kind == 3) {
                uint256 amount = raw % (held[who] + held[who] / 4 + 2);
                vm.prank(_actor(who));
                token.approve(_actor(other), amount);
                vm.prank(_actor(other));
                try token.transferFrom(_actor(who), _actor(other), amount) {
                    require(amount <= held[who], "a spend moved more than was held");
                    held[who] -= amount;
                    held[other] += amount;
                } catch {
                    require(amount > held[who], "a covered spend was refused");
                }
            } else {
                uint256 amount = raw % (held[who] + held[who] / 4 + 2);
                vm.prank(_actor(who));
                try token.burn(amount) {
                    require(amount <= held[who], "more was destroyed than was held");
                    held[who] -= amount;
                    destroyed += amount;
                } catch {
                    require(amount > held[who], "a covered destruction was refused");
                }
            }

            require(token.minedTotal() == created, "mined total counts every creation and no destruction");
            require(token.totalSupply() == created - destroyed, "supply is mined less destroyed");
            require(token.minedCeiling() == ceiling, "ceiling");
            require(created <= ceiling, "mined total is within the ceiling");
            uint256 sum;
            for (uint256 a = 0; a < 4; a++) {
                require(token.balanceOf(_actor(a)) == held[a], "balance");
                sum += held[a];
            }
            require(sum == created - destroyed, "balances add up to the supply");
        }

        _requireCreatorAndScheduleUnchanged();
    }

    // ---- nothing changes the creator or the schedule ----

    function _requireCreatorAndScheduleUnchanged() internal view {
        require(token.creator() == address(this), "creator unchanged");
        require(token.epochBudget() == 1000 ether, "B unchanged");
        require(token.workWindow() == 100, "W unchanged");
        require(token.eraLength() == 3, "H unchanged");
        require(token.earliestStart() == 1_000_000, "t0 unchanged");
    }

    /// Every function the token has that is not a read. The whole list of functions, from the
    /// compiled interface, is recorded in the ticket; the others are views.
    function _writeSelectors() internal pure returns (bytes4[6] memory) {
        return [
            CoreToken.mint.selector,
            CoreToken.burn.selector,
            CoreToken.permit.selector,
            bytes4(keccak256("transfer(address,uint256)")),
            bytes4(keccak256("transferFrom(address,address,uint256)")),
            bytes4(keccak256("approve(address,uint256)"))
        ];
    }

    function testFuzzNoCallToAnyFunctionChangesTheCreatorOrTheSchedule(
        address caller,
        uint8 pick,
        bytes memory arguments,
        uint32 elapsed
    ) public {
        vm.warp(T0 + elapsed);
        // So that the caller has PRRP to act with.
        if (caller != address(0) && elapsed >= W) token.mint(caller, token.minedCeiling() / 2);
        bytes4[6] memory selectors = _writeSelectors();
        vm.prank(caller);
        (bool ok,) = address(token).call(abi.encodePacked(selectors[pick % 6], arguments));
        ok;
        _requireCreatorAndScheduleUnchanged();
    }

    function testFuzzNoArbitraryCallChangesTheCreatorOrTheSchedule(address caller, bytes memory data, uint256 value)
        public
    {
        vm.warp(T0 + 5 * W);
        // Funding the token itself with the test cheat would force native coin
        // into it before the call; that does not test whether it accepts payment.
        TokenFuzzAssumptions(address(vm)).assume(caller != address(token));
        vm.deal(caller, value);
        vm.prank(caller);
        (bool ok,) = address(token).call{value: value}(data);
        ok;
        _requireCreatorAndScheduleUnchanged();
        require(address(token).balance == 0, "the token accepts no native coin");
    }

    function testCreatorItselfCannotChangeTheCreatorOrTheSchedule() public {
        vm.warp(T0 + 5 * W);
        string[9] memory setters = [
            "setCreator(address)",
            "setMinter(address)",
            "transferOwnership(address)",
            "setEpochBudget(uint256)",
            "setWorkWindow(uint256)",
            "setEraLength(uint256)",
            "setEarliestStart(uint256)",
            "initialize(address,uint256,uint256,uint256,uint256)",
            "pause()"
        ];
        for (uint256 i = 0; i < setters.length; i++) {
            (bool ok,) = address(token).call(
                abi.encodePacked(bytes4(keccak256(bytes(setters[i]))), abi.encode(address(0xBAD), 1, 1, 1, 1))
            );
            require(!ok, "no such function");
        }
        _requireCreatorAndScheduleUnchanged();
    }

    // ---- size ----

    function testPrintsTheTokenCodeSize() public {
        uint256 deployed = address(token).code.length;
        uint256 creation = type(PrrpToken).creationCode.length;
        emit log_named_uint("PrrpToken deployed code size (bytes; limit 24576)", deployed);
        emit log_named_uint("PrrpToken creation code size without constructor values (bytes; limit 49152)", creation);
        require(deployed > 0 && deployed <= 24_576, "deployed code within the HyperEVM limit");
        require(creation + 5 * 32 <= 49_152, "creation code within the HyperEVM limit");
    }
}
