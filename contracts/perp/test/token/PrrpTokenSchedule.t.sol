// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;

import {PrrpToken} from "../../configurations/prrp/PrrpToken.sol";
import {vm} from "../Vm.sol";

/// @notice TEST ONLY. A creator that asks the token for exactly what the test tells it to.
contract AskingCreator {
    PrrpToken public token;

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
}

/// @notice The mined ceiling over time (specification annex `token-and-mining.md`, sections 1.3
/// and 6). Every expected figure is a literal, worked out slot by slot outside the token: slot `i`
/// (from 1) has budget `B` halved `floor((i - 1) / H)` times, and slots after the seventy-sixth
/// era add nothing.
contract PrrpTokenScheduleTest {
    event log_named_uint(string key, uint256 val);

    // The constants of section 6.
    uint256 constant B = 41_666_666666666666666666; // floor(1,000,000 x 10^18 / 24) base units
    uint256 constant W = 3600;
    uint256 constant H = 3500;
    uint256 constant T0 = 1_800_000_000;

    AskingCreator mine;
    PrrpToken token;

    function setUp() public {
        vm.chainId(31337);
        vm.warp(T0 - 1000);
        mine = new AskingCreator();
        token = new PrrpToken(address(mine), B, W, H, T0, bytes32(0));
        mine.aim(token);
    }

    function _afterWindows(uint256 windows) internal {
        vm.warp(T0 + windows * W);
    }

    function testReadsTheFourScheduleValues() public view {
        require(token.epochBudget() == 41_666_666666666666666666, "B");
        require(token.workWindow() == 3600, "W");
        require(token.eraLength() == 3500, "H");
        require(token.earliestStart() == 1_800_000_000, "t0");
    }

    function testCeilingIsZeroUntilOneWholeWindowHasPassed() public {
        uint256[4] memory times = [T0 - 1000, T0 - 1, T0, T0 + 3599];
        for (uint256 i = 0; i < times.length; i++) {
            vm.warp(times[i]);
            require(token.minedCeiling() == 0, "zero");
        }
        vm.warp(T0 + 3600);
        require(token.minedCeiling() == 41_666_666666666666666666, "one window: B");
    }

    function testCeilingAfterOneDayIsTwentyFourBudgets() public {
        vm.warp(T0 + 86_400);
        require(token.minedCeiling() == 999_999_999999999999999984, "24 x B");
        vm.warp(T0 + 86_400 + 3599);
        require(token.minedCeiling() == 999_999_999999999999999984, "a part of a window adds nothing");
    }

    function testCeilingAtTheFirstHalving() public {
        _afterWindows(3499);
        require(token.minedCeiling() == 145_791_666_666666666666664334, "3,499 x B");
        _afterWindows(3500);
        require(token.minedCeiling() == 145_833_333_333333333333331000, "3,500 x B = 145,833,333.333333333333331 PRRP");
        _afterWindows(3501);
        require(token.minedCeiling() == 145_854_166_666666666666664333, "the 3,501st slot adds floor(B / 2)");
    }

    function testCeilingAtTheSecondHalving() public {
        _afterWindows(6999);
        require(token.minedCeiling() == 218_729_166_666666666666663167, "6,999 windows");
        _afterWindows(7000);
        require(
            token.minedCeiling() == 218_749_999_999999999999996500,
            "3,500 x B + 3,500 x floor(B / 2) = 218,749,999.9999999999999965 PRRP"
        );
        _afterWindows(7001);
        require(token.minedCeiling() == 218_760_416_666666666666663166, "the 7,001st slot adds floor(B / 4)");
        _afterWindows(10_500);
        require(token.minedCeiling() == 255_208_333_333333333333327500, "three whole eras");
    }

    function testCeilingInTheFiftiethEra() public {
        _afterWindows(171_500);
        require(token.minedCeiling() == 291_666_666_666666148562495000, "49 whole eras");
        _afterWindows(171_501);
        require(token.minedCeiling() == 291_666_666_666666148636509868, "one slot into the fiftieth era");
        _afterWindows(175_000);
        require(token.minedCeiling() == 291_666_666_666666407614533000, "50 whole eras");
    }

    function testCeilingStopsForGoodAfterTheSeventySixthEra() public {
        _afterWindows(265_999);
        require(token.minedCeiling() == 291_666_666_666666666666535999, "one slot short of 76 eras");
        _afterWindows(266_000);
        require(token.minedCeiling() == 291_666_666_666666666666536000, "291,666,666.666666666666536 PRRP");
        _afterWindows(266_001);
        require(token.minedCeiling() == 291_666_666_666666666666536000, "the next slot adds nothing");
        _afterWindows(1_000_000);
        require(token.minedCeiling() == 291_666_666_666666666666536000, "nor any later one");
        vm.warp(type(uint64).max);
        require(token.minedCeiling() == 291_666_666_666666666666536000, "for good");
    }

    function testFuzzCeilingNeverExceedsTheLargestMinedSupply(uint64 time) public {
        vm.warp(time);
        require(token.minedCeiling() <= 291_666_666_666666666666536000, "never above the largest mined supply");
    }

    function testFuzzCeilingNeverFallsAsTimePasses(uint64 earlier, uint64 later) public {
        if (later < earlier) (earlier, later) = (later, earlier);
        vm.warp(earlier);
        uint256 before = token.minedCeiling();
        vm.warp(later);
        require(token.minedCeiling() >= before, "the ceiling never falls");
    }

    /// Slots after the seventy-sixth era add nothing even when the budget halved 76 times is not
    /// yet zero. B = 2^90 + 0x123456789abcdef, H = 2: B halved 76 times is 16,384.
    function testSlotsAfterTheSeventySixthEraAddNothingEvenForALargeBudget() public {
        PrrpToken large = new PrrpToken(address(mine), 1237940039367365804115611119, 10, 2, T0, bytes32(0));
        vm.warp(T0 + 10);
        require(large.minedCeiling() == 1237940039367365804115611119, "1 slot");
        vm.warp(T0 + 30);
        require(large.minedCeiling() == 3094850098418414510289027797, "3 slots: the odd budget drops its remainder");
        vm.warp(T0 + 50);
        require(large.minedCeiling() == 4023305127943938863375736135, "5 slots");
        vm.warp(T0 + 1510);
        require(large.minedCeiling() == 4951760157469463216462346108, "151 slots");
        vm.warp(T0 + 1520);
        require(large.minedCeiling() == 4951760157469463216462378876, "152 slots: 76 eras");
        vm.warp(T0 + 1530);
        require(large.minedCeiling() == 4951760157469463216462378876, "153 slots");
        vm.warp(T0 + 10_000);
        require(large.minedCeiling() == 4951760157469463216462378876, "1,000 slots");
    }

    /// The ceiling against the definition, one slot at a time, for arbitrary budgets and era
    /// lengths. The loop below is the specification's sentence, not the token's formula.
    function testFuzzCeilingEqualsTheSlotBySlotSum(uint256 budget, uint8 era, uint16 windows, uint8 part) public {
        uint256 eraLength = uint256(era) % 7 + 1;
        budget = budget >> 16; // room for the sum of all slots
        uint256 slots = uint256(windows) % 700;
        PrrpToken any = new PrrpToken(address(mine), budget, 250, eraLength, T0, bytes32(0));
        vm.warp(T0 + slots * 250 + uint256(part) % 250);

        uint256 expected;
        for (uint256 i = 1; i <= slots; i++) {
            uint256 halvings = (i - 1) / eraLength;
            if (halvings >= 76) break;
            expected += budget >> halvings;
        }
        require(any.minedCeiling() == expected, "ceiling equals the sum of the elapsed slots' budgets");
    }

    // ---- a creator that asks for too much ----

    function _requireCeilingHoldsAt(uint256 windows, uint256 ceiling) internal {
        _afterWindows(windows);
        uint256 room = ceiling - token.minedTotal();
        require(!mine.ask(room + 1), "one base unit above the ceiling is refused");
        require(!mine.ask(type(uint256).max), "the largest number is refused");
        require(mine.ask(room), "exactly up to the ceiling is accepted");
        require(token.minedTotal() == ceiling, "mined total is at the ceiling");
        require(!mine.ask(1), "one more base unit is refused");
    }

    function testCreationOneBaseUnitAboveTheCeilingIsRefusedAcrossTheSchedule() public {
        _requireCeilingHoldsAt(24, 999_999_999999999999999984); // first era
        _requireCeilingHoldsAt(3499, 145_791_666_666666666666664334); // before the first halving
        _requireCeilingHoldsAt(3500, 145_833_333_333333333333331000); // the last full-budget slot
        _requireCeilingHoldsAt(3501, 145_854_166_666666666666664333); // after the first halving
        _requireCeilingHoldsAt(6999, 218_729_166_666666666666663167); // before the second halving
        _requireCeilingHoldsAt(7000, 218_749_999_999999999999996500);
        _requireCeilingHoldsAt(7001, 218_760_416_666666666666663166); // after the second halving
        _requireCeilingHoldsAt(265_999, 291_666_666_666666666666535999);
        _requireCeilingHoldsAt(266_000, 291_666_666_666666666666536000); // end of the seventy-sixth era
        _afterWindows(266_001);
        require(!mine.ask(1), "nothing after the seventy-sixth era");
        _afterWindows(5_000_000);
        require(!mine.ask(1), "nor ever after");
        require(token.minedTotal() == 291_666_666_666666666666536000, "the largest mined supply");
        require(token.totalSupply() == 291_666_666_666666666666536000, "all of it in existence");
    }

    function testCreationBeforeOneWholeWindowIsRefusedWhateverIsAsked() public {
        uint256[5] memory times = [T0 - 1000, T0 - 1, T0, T0 + 1, T0 + 3599];
        uint256[6] memory asks = [uint256(0), 1, B, B + 1, 1 << 255, type(uint256).max];
        for (uint256 i = 0; i < times.length; i++) {
            vm.warp(times[i]);
            for (uint256 j = 0; j < asks.length; j++) {
                require(!mine.ask(asks[j]), "refused whatever is asked");
            }
        }
        require(token.minedTotal() == 0 && token.totalSupply() == 0, "nothing created");
        vm.warp(T0 + 3600);
        require(mine.ask(1), "accepted once a whole window has passed");
    }

    // ---- reading the ceiling costs the same in every era ----

    function _gasOfReadingTheCeiling() internal view returns (uint256 used) {
        uint256 before = gasleft();
        token.minedCeiling();
        used = before - gasleft();
    }

    /// Stated tolerance: 200 gas. A loop over windows would cost over a hundred thousand times
    /// more in the fiftieth era than in the first.
    function testReadingTheCeilingCostsTheSameInTheFirstEraAndTheFiftieth() public {
        _afterWindows(24);
        token.minedCeiling(); // the first call to an address costs more; measure the later ones
        uint256 first = _gasOfReadingTheCeiling();
        _afterWindows(171_501);
        uint256 fiftieth = _gasOfReadingTheCeiling();
        _afterWindows(300_000);
        uint256 afterTheLast = _gasOfReadingTheCeiling();
        emit log_named_uint("gas of reading the ceiling, first era", first);
        emit log_named_uint("gas of reading the ceiling, fiftieth era", fiftieth);
        emit log_named_uint("gas of reading the ceiling, after the seventy-sixth era", afterTheLast);
        uint256 spread = first > fiftieth ? first - fiftieth : fiftieth - first;
        require(spread <= 200, "same gas within 200 in the first and the fiftieth era");
        require(afterTheLast <= first + 200, "and no more after the last era");
    }
}
