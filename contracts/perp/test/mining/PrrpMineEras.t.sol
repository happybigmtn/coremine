// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {MineThatCreatesNoToken} from "./TokenlessMine.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";

/// @notice Cheatcodes these tests need beyond `test/Vm.sol` and `MiningVm.sol`: finding the rows
/// of a section of the vector file, and writing a storage slot of the mine. Same cheatcode
/// address.
interface EraVm {
    function keyExistsJson(string calldata json, string calldata key) external view returns (bool);
    function toString(uint256 value) external pure returns (string memory);
    function store(address target, bytes32 slot, bytes32 value) external;
}

EraVm constant eraVm = EraVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Eras and stored budgets of the mining contract (specification annex
/// `token-and-mining.md`, sections 3.1, 3.2, 3.3 and 6).
///
/// Short test values: a work window of 1,000 seconds and short eras. The modulus is the test
/// modulus, whose factors are published; a test on it never validates the setup assumption.
///
/// Expected budgets are the amounts written in the specification's table of eras, as literals,
/// or the rows of the published vectors `docs/specs/prrp-emission-vectors/vectors.json`, which
/// the Python reference model writes and which share no code with the contract. No expected
/// value is computed here the way the contract computes it. Every input in that file is
/// artificial; reproducing it shows that two implementations agree, nothing about a deployment.
contract PrrpMineErasTest {
    uint256 constant T = 1000;
    uint256 constant W = 1000;
    uint256 constant P = 1000;
    uint256 constant R = 8;
    uint256 constant T0 = 1_000_000;
    uint256 constant FIRST_BLOCK = 500;

    // Specification, section 3.3, the table of eras: 41,666.666666666666666666 PRRP and its
    // first two halvings, in base units.
    uint256 constant B = 41_666_666666666666666666;
    uint256 constant HALF_B = 20_833_333333333333333333;
    uint256 constant QUARTER_B = 10_416_666666666666666666;

    PrrpMine mine;
    bytes modulus;
    string vectors;

    function setUp() public {
        vm.chainId(31337);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
        vectors = vm.readFile("../../docs/specs/prrp-emission-vectors/vectors.json");
        vm.roll(FIRST_BLOCK);
        vm.warp(T0);
    }

    // ------------------------------------------------------------------ halving

    function testWithAnEraOfFourTwelveSeededEpochsStoreFourBudgetsOfEachOfThreeEras() public {
        mine = _mine(B, 4);
        require(mine.currentEra() == 1, "the era is 1 before any seed has been fixed");

        uint256[3] memory budgets = [B, HALF_B, QUARTER_B];
        for (uint256 era = 1; era <= 3; era++) {
            for (uint256 inEra = 1; inEra <= 4; inEra++) {
                uint256 number = _startNext();
                require(mine.epoch(number).budget == budgets[era - 1], "the budget stored at the start");
                _fixSeed(number);
                require(mine.currentEra() == era, "the era of the most recently seeded epoch");
            }
        }
        require(mine.latestEpoch() == 12 && mine.seededCount() == 12, "twelve seeded epochs");
    }

    function testAtAHalvingTheEraReadFollowsTheSeedNotTheStart() public {
        mine = _mine(B, 4);
        for (uint256 number = 1; number <= 4; number++) {
            _fixSeed(_startNext());
        }
        uint256 fifth = _startNext();
        require(mine.epoch(fifth).budget == HALF_B, "the fifth epoch stores the second era's budget");
        require(mine.currentEra() == 1, "the era is still 1 while the fifth epoch has no seed");
        _fixSeed(fifth);
        require(mine.currentEra() == 2, "and 2 once it has");
    }

    // ------------------------------------------------------------------ void epochs

    function testAVoidEpochStoresABudgetAndTheNextEpochGetsTheBudgetItWouldHaveHad() public {
        mine = _mine(B, 2);
        _fixSeed(_startNext());

        // Epoch 2 would take the second place, the last of the first era. Nobody fixes its seed.
        uint256 void_ = _startNext();
        require(mine.epoch(void_).budget == B, "an epoch that will be void stores a budget at its start");
        vm.warp(mine.epoch(void_).commitDeadline);
        require(mine.stateOf(void_) == CoreMine.State.Void, "void at the commitment deadline");
        require(mine.seededCount() == 1 && mine.currentEra() == 1, "a void epoch is not counted");

        // Epoch 3 takes the second place instead. Had the void epoch counted, it would be the
        // first of the second era, at half the budget.
        uint256 after_ = _startNext();
        require(after_ == 3, "epoch 3");
        require(mine.epoch(after_).budget == B, "the budget the void epoch would have had");
        _fixSeed(after_);
        require(mine.seededCount() == 2 && mine.currentEra() == 1, "two seeded epochs, still the first era");

        uint256 next = _startNext();
        require(mine.epoch(next).budget == HALF_B, "the halving comes after two seeded epochs, not two epochs");
        _fixSeed(next);
        require(mine.currentEra() == 2, "the second era begins with the third seeded epoch");

        // The void epoch accepts nothing afterwards, so nothing can ever be verified for it.
        CoreMine.Epoch memory stored = mine.epoch(void_);
        require(stored.seed == bytes32(0) && stored.budget == B, "the void epoch keeps its budget and has no seed");
        vm.expectRevert(abi.encodeWithSelector(CoreMine.EpochVoid.selector, void_));
        mine.recordCommitment(void_, bytes32(uint256(1)));
        vm.expectRevert(abi.encodeWithSelector(CoreMine.EpochVoid.selector, void_));
        mine.recordRoot(void_, bytes32(uint256(1)));
    }

    function testAnEpochLeftVoidBecauseItsStartingBlockHashIsGoneDoesNotAdvanceTheEraEither() public {
        mine = _mine(B, 1);
        _fixSeed(_startNext());

        // Epoch 2 would be the second era. 257 blocks pass inside its work window.
        uint256 void_ = _startNext();
        require(mine.epoch(void_).budget == HALF_B, "the budget of the second place");
        vm.roll(miningVm.getBlockNumber() + 257);
        require(mine.stateOf(void_) == CoreMine.State.Void, "void once the hash can no longer be read");

        // The next epoch starts at once, inside the void epoch's work window.
        require(mine.advance() == CoreMine.Step.StartEpoch, "advance starts the next epoch");
        uint256 after_ = mine.latestEpoch();
        require(mine.epoch(after_).budget == HALF_B, "the budget the void epoch would have had");
        require(mine.currentEra() == 1, "still the first era");
        _fixSeed(after_);
        require(mine.currentEra() == 2, "the second era once the second seed is fixed");
    }

    function testManyVoidEpochsInARowLeaveTheEraAndTheNextBudgetWhereTheyWere() public {
        mine = _mine(B, 1);
        _fixSeed(_startNext());
        for (uint256 i = 0; i < 20; i++) {
            require(mine.epoch(_startNext()).budget == HALF_B, "each stores the budget of the second place");
            require(mine.currentEra() == 1 && mine.seededCount() == 1, "none is counted");
        }
        uint256 seeded = _startNext();
        _fixSeed(seeded);
        require(mine.epoch(seeded).budget == HALF_B && mine.currentEra() == 2, "the second seeded epoch");
        require(mine.epoch(_startNext()).budget == QUARTER_B, "then the third place");
    }

    // ------------------------------------------------------------------ repeated calls

    function testAHundredAdvancesForOneSeededEpochCountItOnceAndLeaveTheEraWhereItWas() public {
        // An era of one seeded epoch: a call that counted again would move the era at once.
        mine = _mine(B, 1);
        uint256 number = _startNext();
        _fixSeed(number);
        require(mine.seededCount() == 1 && mine.currentEra() == 1, "one seeded epoch, the first era");

        // The calls run through the work window, each from another address in another block.
        // From the commitment deadline on advance starts the next epoch, as below.
        for (uint256 call = 2; call <= 100; call++) {
            vm.roll(miningVm.getBlockNumber() + 1);
            vm.warp(T0 + call * 9);
            vm.prank(address(uint160(0xC000 + call)));
            require(mine.advance() == CoreMine.Step.Nothing, "nothing to do for a seeded epoch");
            require(mine.seededCount() == 1, "the count stays at one");
            require(mine.currentEra() == 1, "the era read is unchanged by a repeat");
            require(!mine.emissionEnded(), "and so is the report that emission has ended");
        }

        uint256 next = _startNext();
        require(mine.epoch(next).budget == HALF_B, "the next epoch takes the second place, not the hundredth");
        _fixSeed(next);
        require(mine.seededCount() == 2 && mine.currentEra() == 2, "and is the second seeded epoch");
    }

    function testCommitmentsAndRootsForASeededEpochDoNotCountItsSeedAgain() public {
        mine = _mine(B, 1);
        uint256 number = _startNext();
        _fixSeed(number);
        for (uint256 call = 1; call <= 100; call++) {
            mine.recordCommitment(number, bytes32(call));
            mine.recordRoot(number, bytes32(call));
        }
        require(mine.seededCount() == 1 && mine.currentEra() == 1, "one seeded epoch, the first era");
        require(mine.epoch(_startNext()).budget == HALF_B, "the next epoch takes the second place");
    }

    // ------------------------------------------------------------------ a stored budget is final

    function testAStoredBudgetNeverChangesAfterTheStart() public {
        mine = _mine(B, 2);
        // Seven epochs; the third is void. Places 1 and 2, the void epoch at place 3, then 3 to 6.
        uint256[7] memory expected = [B, B, HALF_B, HALF_B, HALF_B, QUARTER_B, QUARTER_B];
        for (uint256 number = 1; number <= 7; number++) {
            require(_startNext() == number, "epochs in order");
            require(mine.epoch(number).budget == expected[number - 1], "at the start");
            if (number != 3) {
                _fixSeed(number);
                mine.recordCommitment(number, bytes32(number));
                mine.recordRoot(number, bytes32(number));
            }
            // Every earlier epoch, after this start, this seed and these records.
            for (uint256 earlier = 1; earlier <= number; earlier++) {
                require(mine.epoch(earlier).budget == expected[earlier - 1], "unchanged by a later epoch");
            }
        }
        require(mine.currentEra() == 3, "two halvings have happened");

        // Long after every window has closed, and after further calls.
        vm.warp(T0 + 1_000_000);
        vm.roll(miningVm.getBlockNumber() + 10_000);
        for (uint256 number = 1; number <= 7; number++) {
            mine.advance();
            require(mine.stateOf(number) == (number == 3 ? CoreMine.State.Void : CoreMine.State.Final), "final or void");
            require(mine.epoch(number).budget == expected[number - 1], "unchanged once final");
        }
    }

    function testAnEpochNotYetStartedHasNoBudget() public {
        mine = _mine(B, 2);
        require(mine.epoch(1).budget == 0, "before epoch 1 starts");
        _startNext();
        require(mine.epoch(1).budget == B && mine.epoch(2).budget == 0, "only the started epoch has one");
    }

    // ------------------------------------------------------------------ the end of emission

    function testWithAnEraOfOneTheBudgetIsOneBaseUnitInEra76AndZeroInEra77AndTheMineKeepsRunning() public {
        mine = _mine(B, 1);
        uint256[] memory table = _column("eras", "budget");
        require(table.length == 76, "the published table has seventy-six eras");
        require(table[0] == B && table[1] == HALF_B && table[2] == QUARTER_B, "and begins as the specification's");
        require(table[74] == 2 && table[75] == 1, "and ends at two base units, then one");

        for (uint256 era = 1; era <= 76; era++) {
            require(!mine.emissionEnded(), "emission has not ended while an era with a budget is open");
            uint256 number = _startNext();
            require(mine.epoch(number).budget == table[era - 1], "the published budget of the era");
            require(!mine.emissionEnded(), "an epoch without its seed ends nothing");
            _fixSeed(number);
            require(mine.currentEra() == era, "the era read");
        }
        require(mine.epoch(76).budget == 1, "one base unit in the seventy-sixth era");
        require(mine.emissionEnded(), "after the seventy-sixth era the mine reports that emission has ended");
        require(mine.currentEra() == 76, "the most recently seeded epoch is of the seventy-sixth era");

        // The mine keeps running: epochs start, seeds are fixed, commitments are recorded, the
        // era read goes on counting, and no budget is stored. Past era 257 a shift by the era
        // number would no longer fit a word; the budget is zero by rule long before.
        for (uint256 era = 77; era <= 300; era++) {
            uint256 number = _startNext();
            require(number == era, "epochs still start");
            require(mine.epoch(number).budget == 0, "zero from the seventy-seventh era on");
            _fixSeed(number);
            mine.recordCommitment(number, bytes32(era));
            require(mine.stateOf(number) == CoreMine.State.WorkWindow, "an ordinary work window");
            require(mine.currentEra() == era, "the era read goes on");
            require(mine.emissionEnded(), "and the report stays");
        }
        require(mine.epoch(75).budget == 2 && mine.epoch(76).budget == 1, "earlier budgets stay as stored");
    }

    function testAVoidEpochInTheLastEraDoesNotEndEmission() public {
        mine = _mine(B, 1);
        _setSeededCount(75);
        require(mine.currentEra() == 75 && !mine.emissionEnded(), "seventy-five seeded epochs");

        uint256 void_ = _startNext();
        require(mine.epoch(void_).budget == 1, "the one epoch of the seventy-sixth era");
        vm.warp(mine.epoch(void_).commitDeadline);
        require(!mine.emissionEnded(), "a void epoch does not use up the era");

        uint256 next = _startNext();
        require(mine.epoch(next).budget == 1, "the next epoch has the base unit instead");
        _fixSeed(next);
        require(mine.emissionEnded() && mine.currentEra() == 76, "ended once that epoch has its seed");
        require(mine.epoch(_startNext()).budget == 0, "nothing afterwards");
    }

    function testABudgetLargeEnoughToSurviveSeventySixHalvingsIsStillZeroInEra77() public {
        // 2^200, a value for local tests only: halved 76 times it would leave 2^124.
        mine = _mine(1 << 200, 1);
        _setSeededCount(75);
        uint256 last = _startNext();
        require(mine.epoch(last).budget == 1 << 125, "era 76: halved seventy-five times");
        _fixSeed(last);
        require(mine.epoch(_startNext()).budget == 0, "era 77: zero by rule, whatever halving would leave");
    }

    function testTheBudgetAndTheEraAreDefinedForEveryCountOfSeededEpochs() public {
        mine = _mineWithoutAToken(type(uint256).max, 1);
        uint256[5] memory counts = [uint256(255), 256, 257, 1 << 128, type(uint256).max - 1];
        for (uint256 i = 0; i < counts.length; i++) {
            _setSeededCount(counts[i]);
            require(mine.currentEra() == counts[i], "with an era of one the era is the count");
            require(mine.emissionEnded(), "long after the last era");
            require(mine.epoch(_startNext()).budget == 0, "an epoch starts and stores zero");
        }
        // An era longer than any count: everything is the first era.
        mine = _mineWithoutAToken(B, type(uint256).max);
        _setSeededCount(type(uint256).max - 1);
        require(mine.currentEra() == 1 && !mine.emissionEnded(), "the first era");
        require(mine.epoch(_startNext()).budget == B, "at the first budget");
    }

    function testAnEraLengthOfZeroIsRefused() public {
        vm.expectRevert(CoreMine.ZeroEraLength.selector);
        new PrrpMine(modulus, T, W, P, B, 0, R, T0, bytes32(0));
    }

    // ------------------------------------------------------------------ the published vectors

    /// Every row of `budgets`: a mine built with the row's `B` and `H`, at the row's count of
    /// seeded epochs, stores the row's budget in the epoch it starts, and reports the row's era
    /// once that epoch has its seed.
    function testEveryPublishedBudgetIsStoredAtItsPlace() public {
        uint256[] memory firstBudget = _column("budgets", "B");
        uint256[] memory eraLength = _column("budgets", "H");
        uint256[] memory seededBefore = _column("budgets", "seeded_before");
        uint256[] memory place = _column("budgets", "place");
        uint256[] memory era = _column("budgets", "era");
        uint256[] memory budget = _column("budgets", "budget");
        require(budget.length == 20, "twenty published budgets");
        require(firstBudget.length == 20 && eraLength.length == 20 && seededBefore.length == 20, "every field");
        require(place.length == 20 && era.length == 20, "every field");

        for (uint256 i = 0; i < budget.length; i++) {
            mine = _mine(firstBudget[i], eraLength[i]);
            _setSeededCount(seededBefore[i]);
            uint256 number = _startNext();
            require(mine.epoch(number).budget == budget[i], "the published budget");
            _fixSeed(number);
            require(mine.seededCount() == place[i], "the epoch took the published place");
            require(mine.currentEra() == era[i], "the published era");
            // The rows whose epoch completes the seventy-sixth era or comes after it: era-76-last,
            // era-77-first, era-200, and the last four (era 76's last and era 77's first, twice).
            require(mine.emissionEnded() == (i == 10 || i == 11 || i == 12 || i >= 16), "emission ended");
        }
    }

    /// Every row of `reported_era`: at the row's count the mine reports the row's era, and the
    /// epoch it then starts stores the row's budget and, once seeded, is of the row's next era.
    function testEveryPublishedReportedEraIsReadAtItsCount() public {
        uint256 firstBudget = vm.parseJsonUint(vectors, ".constants.B");
        require(firstBudget == B, "the published first budget is the specification's");
        uint256[] memory eraLength = _column("reported_era", "H");
        uint256[] memory count = _column("reported_era", "seeded_count");
        uint256[] memory reported = _column("reported_era", "era_reported");
        uint256[] memory nextEra = _column("reported_era", "next_epoch_era");
        uint256[] memory nextBudget = _column("reported_era", "next_epoch_budget");
        require(reported.length == 15, "fifteen published rows");
        require(eraLength.length == 15 && count.length == 15 && nextEra.length == 15, "every field");
        require(nextBudget.length == 15, "every field");

        for (uint256 i = 0; i < reported.length; i++) {
            mine = _mine(firstBudget, eraLength[i]);
            _setSeededCount(count[i]);
            require(mine.currentEra() == reported[i], "the published era at this count");
            uint256 number = _startNext();
            require(mine.epoch(number).budget == nextBudget[i], "the published budget of the next epoch");
            require(mine.currentEra() == reported[i], "starting an epoch does not move the era");
            _fixSeed(number);
            require(mine.currentEra() == nextEra[i], "the published era of the next epoch, once it has its seed");
        }
    }

    /// The two tests above place the mine at a count of seeded epochs by writing the count. This
    /// one reaches every count from 0 to 289 with real epochs, each started and seeded in turn,
    /// in a mine with the rehearsal's era of 72, and checks every published row it passes.
    function testThePublishedRowsOfTheRehearsalEraAreReproducedByRealEpochs() public {
        uint256[] memory firstBudget = _column("budgets", "B");
        uint256[] memory eraLength = _column("budgets", "H");
        uint256[] memory seededBefore = _column("budgets", "seeded_before");
        uint256[] memory budget = _column("budgets", "budget");
        uint256[] memory reportedLength = _column("reported_era", "H");
        uint256[] memory count = _column("reported_era", "seeded_count");
        uint256[] memory reported = _column("reported_era", "era_reported");
        uint256[] memory nextBudget = _column("reported_era", "next_epoch_budget");

        mine = _mine(B, 72);
        uint256 budgetRows;
        uint256 eraRows;
        for (uint256 seeded = 0; seeded <= 289; seeded++) {
            require(mine.seededCount() == seeded, "every epoch so far has its seed");
            uint256 number = _startNext();
            uint256 stored = mine.epoch(number).budget;
            for (uint256 i = 0; i < budget.length; i++) {
                if (firstBudget[i] != B || eraLength[i] != 72 || seededBefore[i] != seeded) continue;
                require(stored == budget[i], "a published budget, by real epochs");
                budgetRows++;
            }
            for (uint256 i = 0; i < reported.length; i++) {
                if (reportedLength[i] != 72 || count[i] != seeded) continue;
                require(mine.currentEra() == reported[i], "a published era, by real epochs");
                require(stored == nextBudget[i], "and the budget of the epoch then started");
                eraRows++;
            }
            _fixSeed(number);
        }
        // Counts 71, 72 and 288 among the budgets; counts 0, 72 and 73 among the reported eras.
        require(budgetRows == 3 && eraRows == 3, "the rows this run passes were all checked");
    }

    // ------------------------------------------------------------------ helpers

    function _mine(uint256 firstBudget, uint256 eraLength) internal returns (PrrpMine) {
        return new PrrpMine(modulus, T, W, P, firstBudget, eraLength, R, T0, bytes32(0));
    }

    /// A mine with a first budget or an era length beyond what the token's schedule can sum. The
    /// token refuses such a schedule, and the mine's constructor creates the token, so these two
    /// values are reached only on a mine built without it (`MineThatCreatesNoToken`).
    function _mineWithoutAToken(uint256 firstBudget, uint256 eraLength) internal returns (PrrpMine) {
        return new MineThatCreatesNoToken(modulus, [T, W, P, firstBudget, eraLength, R, T0]);
    }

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
        require(number == mine.latestEpoch(), "only the latest epoch can receive a seed");
        miningVm.setBlockhash(miningVm.getBlockNumber(), keccak256(abi.encode("starting block", number)));
        vm.roll(miningVm.getBlockNumber() + 1);
        require(mine.advance() == CoreMine.Step.FixSeed, "advance fixes the waiting seed");
    }

    /// One field of every row of a section of the vector file, in the file's order. The section's
    /// length is read as its last row: the row after it must be absent.
    function _column(string memory section, string memory field) internal view returns (uint256[] memory column) {
        uint256 rows;
        while (eraVm.keyExistsJson(vectors, _key(section, rows, field))) rows++;
        column = new uint256[](rows);
        for (uint256 row = 0; row < rows; row++) {
            column[row] = vm.parseJsonUint(vectors, _key(section, row, field));
        }
    }

    function _key(string memory section, uint256 row, string memory field) internal pure returns (string memory) {
        return string.concat(".", section, "[", eraVm.toString(row), "].", field);
    }

    /// Put the mine at `count` seeded epochs without starting them: the published vectors go up
    /// to place 696,507, more epochs than a test can start. The slot is the one the mine reads
    /// for `seededCount()`, found by watching that read, so nothing here depends on the layout.
    /// Every expectation is still read through the mine's own functions.
    function _setSeededCount(uint256 count) internal {
        miningVm.record();
        mine.seededCount();
        (bytes32[] memory read,) = miningVm.accesses(address(mine));
        require(read.length == 1, "the count is one storage slot");
        eraVm.store(address(mine), read[0], bytes32(count));
        require(mine.seededCount() == count, "the mine reads the count written");
    }
}
