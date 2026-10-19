// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";
import {CoreToken} from "../../src/core/CoreToken.sol";
import {CoreConfiguration} from "../../src/core/CoreConfiguration.sol";
import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";

contract CoreConfigurationTest {
    uint256 constant MAX = (1 << 63) - 1;
    struct Parameters { uint256 budget; uint256 work; uint256 proof; uint256 steps; uint256 era; uint256 rounds; uint256 start; uint256 cap; }
    bytes modulus;
    function setUp() public {
        vm.chainId(31337); vm.warp(100);
        modulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");
    }
    function defaults() private pure returns (Parameters memory) { return Parameters(1000, 10, 14, 1000, 17, 64, 100, 2000); }
    function build(Parameters memory p) external returns (CoreMine) {
        return new CoreMine(modulus, p.steps, p.work, p.proof, p.budget, p.era, p.rounds, p.start, bytes32(0),
            CoreToken.Metadata("Copper Mining", "COPR", p.cap));
    }
    function refused(Parameters memory p, bytes32 field) private {
        vm.expectRevert(abi.encodeWithSelector(CoreConfiguration.UnsupportedConfiguration.selector, field));
        this.build(p);
    }
    function testGenericNativeIntegerBounds() public {
        Parameters memory p=defaults(); p.steps=MAX+1; refused(p,"squarings");
        p=defaults(); p.steps=0; refused(p,"squarings");
        p=defaults(); p.work=MAX+1; refused(p,"work_window");
        p=defaults(); p.proof=MAX+1; refused(p,"proof_window");
        p=defaults(); p.start=MAX+1; refused(p,"earliest_start");
        p=defaults(); p.rounds=0; refused(p,"primality_rounds");
    }
    function testReferenceBudgetBoundsCannotBeEnabledByPrpMetadata() public {
        Parameters memory p=defaults(); p.budget=0; refused(p,"epoch_budget");
        p=defaults(); p.budget=1<<88; refused(p,"epoch_budget");
        vm.expectRevert(abi.encodeWithSelector(CoreConfiguration.UnsupportedConfiguration.selector, bytes32("primality_rounds")));
        new CoreMine(modulus,1000,10,14,1000,17,0,100,bytes32(0),CoreToken.Metadata("PRRP","PRRP",0));
    }
    function testFutureAndActualDeploymentStartAreBothBounded() public {
        Parameters memory p=defaults(); p.start=MAX-23; refused(p,"deadline");
        p=defaults(); vm.warp(MAX-23); refused(p,"deadline");
    }
    function testExactLifetimeAndAirdropConservation() public {
        Parameters memory p=defaults(); p.cap=type(uint256).max; refused(p,"airdrop_ceiling");
        p=defaults();p.era=type(uint256).max/2/p.budget+1;refused(p,"schedule");
    }
    function testValidBoundaryDeploymentAndLateEpochGuard() public {
        Parameters memory p=defaults();p.start=MAX-24;p.steps=MAX;
        CoreMine mine=this.build(p);
        require(mine.earliestStart()==MAX-24 && mine.squarings()==MAX,"exact constructor values");
        vm.warp(MAX-24);mine.advance();require(mine.latestEpoch()==1,"boundary epoch starts");
        vm.warp(MAX-23);
        // No second start is due yet. After the current work window a new epoch
        // would exceed the supported native deadline and must refuse atomically.
        vm.warp(MAX-14);
        vm.expectRevert(abi.encodeWithSelector(CoreConfiguration.UnsupportedConfiguration.selector,bytes32("deadline")));
        mine.advance();require(mine.latestEpoch()==1,"failed start changes nothing");
    }
    function testLegacyLocalToyRoundsPreservedButMineTipDomainIsNotLoosened() public {
        PrrpMine toy=new PrrpMine(modulus,1,7,9,5,2,0,0,bytes32(0));
        require(toy.primalityRounds()==0,"existing local fixture");
        PrrpMine large=new PrrpMine(modulus,1,7,9,1<<200,2,0,0,bytes32(0));
        require(large.maxTip()==(1<<88)-1,"legacy fixture never loosens actual tip domain");
    }
}
