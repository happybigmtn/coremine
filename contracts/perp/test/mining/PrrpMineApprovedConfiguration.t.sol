// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpChainRules} from "../../src/chains/common/PrrpChainRules.sol";
import {PrrpMine} from "../../src/mining/PrrpMine.sol";
import {PrrpToken} from "../../src/token/PrrpToken.sol";
import {vm} from "../Vm.sol";
import {miningVm} from "./MiningVm.sol";

/// @notice Cheatcodes these tests need beyond `test/Vm.sol` and `MiningVm.sol`: the name of the
/// build profile, and a hash and an address out of a fixture. Same cheatcode address.
interface ReleaseVm {
    function envOr(string calldata name, string calldata defaultValue) external view returns (string memory value);
    function parseJsonBytes32(string calldata json, string calldata key) external pure returns (bytes32);
    function parseJsonAddress(string calldata json, string calldata key) external pure returns (address);
}

ReleaseVm constant releaseVm = ReleaseVm(address(uint160(uint256(keccak256("hevm cheat code")))));

/// @notice Test only: the mine built over a chain layer that declares a largest number of leaves
/// in one `recordLeaves`. The layers leave that constant not set until it is measured on the
/// chain, and until then the mine as built refuses every public chain number for that reason
/// alone, whatever its configuration. Nothing else of the mine or of the layer is changed: the
/// approved configuration is the one the build carries.
contract ApprovedMineWithALeavesLimit is PrrpMine {
    constructor(bytes memory modulus_, uint256[7] memory values, bytes32 airdropRoot_)
        PrrpMine(modulus_, values[0], values[1], values[2], values[3], values[4], values[5], values[6], airdropRoot_)
    {}

    function _recordLeavesMaxLeaves() internal pure override returns (uint256) {
        return 4096;
    }
}

/// @notice Test only: a mine that hands its token another first-era budget, work window, era
/// length or earliest start than its own, to show that the token refuses it on a public chain
/// number. The mine the release ships cannot do this; its constructor passes its own values.
abstract contract MineThatHandsItsTokenOtherValues is ApprovedMineWithALeavesLimit {
    constructor(bytes memory modulus_, uint256[7] memory values, bytes32 airdropRoot_)
        ApprovedMineWithALeavesLimit(modulus_, values, airdropRoot_)
    {}

    /// What is added to `B`, `W`, `H` and `t0` on the way to the token.
    function _added() internal pure virtual returns (uint256[4] memory);

    function _createToken(
        uint256 epochBudget_,
        uint256 workWindow_,
        uint256 eraLength_,
        uint256 earliestStart_,
        bytes32 airdropRoot_
    ) internal override returns (PrrpToken) {
        uint256[4] memory added = _added();
        return new PrrpToken(
            address(this),
            epochBudget_ + added[0],
            workWindow_ + added[1],
            eraLength_ + added[2],
            earliestStart_ + added[3],
            airdropRoot_
        );
    }
}

contract MineWhoseTokenHasAnotherBudget is MineThatHandsItsTokenOtherValues {
    constructor(bytes memory n, uint256[7] memory v, bytes32 root) MineThatHandsItsTokenOtherValues(n, v, root) {}

    function _added() internal pure override returns (uint256[4] memory) {
        return [uint256(1), 0, 0, 0];
    }
}

contract MineWhoseTokenHasAnotherWindow is MineThatHandsItsTokenOtherValues {
    constructor(bytes memory n, uint256[7] memory v, bytes32 root) MineThatHandsItsTokenOtherValues(n, v, root) {}

    function _added() internal pure override returns (uint256[4] memory) {
        return [uint256(0), 1, 0, 0];
    }
}

contract MineWhoseTokenHasAnotherEraLength is MineThatHandsItsTokenOtherValues {
    constructor(bytes memory n, uint256[7] memory v, bytes32 root) MineThatHandsItsTokenOtherValues(n, v, root) {}

    function _added() internal pure override returns (uint256[4] memory) {
        return [uint256(0), 0, 1, 0];
    }
}

contract MineWhoseTokenHasAnotherStart is MineThatHandsItsTokenOtherValues {
    constructor(bytes memory n, uint256[7] memory v, bytes32 root) MineThatHandsItsTokenOtherValues(n, v, root) {}

    function _added() internal pure override returns (uint256[4] memory) {
        return [uint256(0), 0, 0, 1];
    }
}

/// @notice The approved mining configuration (specification annex `deployment-and-gates.md`,
/// sections 4.1 and 4.4; annex `token-and-mining.md`, sections 2 and 6; property 26): on a
/// public chain number the mine and its token deploy only with the one configuration whose
/// fingerprint the release's chain layer holds, and on a local chain number the same build takes
/// any values.
///
/// THE CONFIGURATIONS HERE ARE PLACEHOLDERS. The computation length is not calibrated, no
/// earliest start has been announced and no airdrop snapshot has been taken, so three of the
/// values stand in for ones that do not exist yet. Ticket 92 rebuilds the release with the real
/// ones, which changes the fingerprints and the code hashes. Setting the chain number to 998 or
/// 99801 in a test is a simulation; nothing is sent to either network.
///
/// The same tests run under each build profile, and the profile's name picks what is expected:
///
/// - `default` and `hyperevm`: the test-network release of the HyperEVM layer, public chain 998;
/// - `hyperevm-rehearsal`: the throwaway rehearsal's release of the same layer, which differs in
///   the era length alone, 72 for 3,500;
/// - `elysium-test-values`: the Elysium layer (`src/chains/elysium/`, ticket 193) with five of
///   the mine's gas constants set to test values, public chain 99801. Its release is a
///   placeholder with the values of the HyperEVM test-network release.
///
/// Where the expected values come from. `B`, `W`, `P`, `H`, `R`, the hint width and the longest
/// path are the constants of `token-and-mining.md`, section 6. The modulus is the RSA-2048
/// challenge number as the research archived it, read from
/// `test/fixtures/prrp_public_modulus_test_proof_consent_v2.json`, and its identifier is `cast keccak` of
/// its 256 bytes. Each fingerprint is `cast keccak` of `cast abi-encode` of the values in the
/// order the specification lists them. No fingerprint is computed here the way a contract
/// computes it. The proof on the real modulus is the reference model's
/// (`scripts/perp_consent_test_proofs.py`).
contract PrrpMineApprovedConfigurationTest {
    event log_named_uint(string key, uint256 val);
    event log_named_bytes32(string key, bytes32 val);
    event log_named_string(string key, string val);

    // token-and-mining.md, section 6.
    uint256 constant W = 3600;
    uint256 constant P = 3600;
    uint256 constant B = 41_666_666666666666666666;
    uint256 constant R = 64;
    uint256 constant HINT_BITS = 16;
    uint256 constant LONGEST_PATH = 24;
    uint256 constant ERA_FOR_USE = 3500;
    uint256 constant ERA_OF_THE_REHEARSAL = 72;

    // Placeholders, named as such in each release's `mining-configuration.json`.
    /// The low end of the planning range of section 6. Not a calibrated value.
    uint256 constant T_PLACEHOLDER = 1_840_000_000;
    /// 2100-01-01 00:00:00 UTC. No earliest start has been announced.
    uint256 constant T0_PLACEHOLDER = 4_102_444_800;
    /// `cast keccak "PRRP placeholder airdrop root: no snapshot has been taken"`. No list has
    /// this root, so no airdrop claim can pass against it.
    bytes32 constant ROOT_PLACEHOLDER = 0x604c123889468c9fffb6e9e66c0c4abc59cfcc784133716346d9e24e5b4413a3;

    /// `cast keccak` of the 256 bytes of the RSA-2048 challenge number.
    bytes32 constant RSA_2048_ID = 0xbe1d9f9820679db7822e3726e7781cb1ba292acdd86a4786cdd7009ed92a017b;

    // cast keccak $(cast abi-encode
    //   'f(bytes32,uint256,uint256,uint256,uint256,uint256,uint256,uint256,uint256,uint256,bytes32)'
    //   RSA_2048_ID 1840000000 3600 3600 41666666666666666666666 H 64 16 24 4102444800 ROOT_PLACEHOLDER)
    bytes32 constant MINE_WITH_ERA_3500 = 0x36f6b538a9d8f882b45a5f7ba20a5e81d427af60068d705d495cb3e395f721d4;
    bytes32 constant MINE_WITH_ERA_72 = 0xc750fc21ea6eb6f037027daaef6084bae14cecc5c21ddbacd8e9c908adc46456;
    // cast keccak $(cast abi-encode 'f(uint256,uint256,uint256,uint256,bytes32)'
    //   41666666666666666666666 3600 H 4102444800 ROOT_PLACEHOLDER)
    bytes32 constant TOKEN_WITH_ERA_3500 = 0x02a3ccbcb6c900a7e6493ae398ca3434f3f81bba20ce3cf922f2e6756ea61817;
    bytes32 constant TOKEN_WITH_ERA_72 = 0x22bcbe49ccb03d8cde6438027721a74751eadaed64271f32fcf454ca3046bc1a;

    address constant ANYONE = address(0xA11CE);

    // What the build profile leads the tests to expect.
    string profile;
    uint256 publicChain;
    /// The public chain number of the other chain's layer, which this build does not list.
    uint256 anotherLayersChain;
    uint256 era;
    /// The era length of the other release of the same layer.
    uint256 otherReleasesEra;
    bytes32 mineFingerprint;
    bytes32 tokenFingerprint;

    string fixture;
    bytes rsa2048;
    bytes testModulus;

    function setUp() public {
        fixture = vm.readFile("test/fixtures/prrp_public_modulus_test_proof_consent_v2.json");
        rsa2048 = vm.parseJsonBytes(fixture, ".n");
        testModulus = vm.parseJsonBytes(vm.readFile("test/fixtures/test_modulus.json"), ".n");

        profile = releaseVm.envOr("FOUNDRY_PROFILE", "default");
        (publicChain, anotherLayersChain) = (998, 99801);
        (era, otherReleasesEra) = (ERA_FOR_USE, ERA_OF_THE_REHEARSAL);
        (mineFingerprint, tokenFingerprint) = (MINE_WITH_ERA_3500, TOKEN_WITH_ERA_3500);
        if (_profileIs("hyperevm-rehearsal")) {
            (era, otherReleasesEra) = (ERA_OF_THE_REHEARSAL, ERA_FOR_USE);
            (mineFingerprint, tokenFingerprint) = (MINE_WITH_ERA_72, TOKEN_WITH_ERA_72);
        } else if (_profileIs("elysium-test-values")) {
            (publicChain, anotherLayersChain) = (99801, 998);
        } else {
            require(_profileIs("default") || _profileIs("hyperevm"), "a build profile these tests know");
        }
    }

    // ------------------------------------------------------------------ the approved configuration

    function testThePublicChainAcceptsTheApprovedConfiguration() public {
        vm.chainId(publicChain);
        PrrpMine mine = _deploy(rsa2048, _approved(), ROOT_PLACEHOLDER);

        require(mine.APPROVED_CONFIGURATION() == mineFingerprint, "the fingerprint the release carries");
        require(mine.modulusId() == RSA_2048_ID, "the modulus identifier");
        require(keccak256(mine.modulus()) == keccak256(rsa2048), "the modulus");
        require(mine.squarings() == T_PLACEHOLDER, "T");
        require(mine.workWindow() == 3600 && mine.proofWindow() == 3600, "W and P");
        require(mine.epochBudget() == 41_666_666666666666666666, "B");
        require(mine.eraLength() == era, "H");
        require(mine.primalityRounds() == 64, "R");
        require(mine.HINT_BITS() == 16, "the hint width");
        require(mine.MAX_PATH() == 24, "the longest path");
        require(mine.earliestStart() == T0_PLACEHOLDER, "t0");
        require(mine.token().airdropRoot() == ROOT_PLACEHOLDER, "the airdrop root");
    }

    function testThePublicChainRefusesEachOtherValue() public {
        vm.chainId(publicChain);
        uint256[7] memory values;

        values = _approved();
        values[0] = 1;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "T = 1");

        values = _approved();
        values[5] = 0;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "R = 0");

        values = _approved();
        values[3] = B - 1;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "another budget");

        values = _approved();
        values[4] = era + 1;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "another era length");

        values = _approved();
        values[6] = T0_PLACEHOLDER - 1;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "another t0");

        values = _approved();
        values[1] = W - 1;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "another work window");

        values = _approved();
        values[2] = P + 1;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "another proof window");

        _refused(rsa2048, _approved(), bytes32(0), "another airdrop root");
        _refused(rsa2048, _approved(), bytes32(uint256(ROOT_PLACEHOLDER) ^ 1), "an airdrop root one bit away");
        _refused(testModulus, _approved(), ROOT_PLACEHOLDER, "another modulus");
    }

    /// The same check on the mine exactly as built, with no test layer over it, for the values
    /// whose refusal does not depend on the leaves limit: the configuration is checked first.
    function testTheMineAsBuiltRefusesAnotherConfigurationWithTheFingerprintItOffered() public {
        vm.chainId(publicChain);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpMine(rsa2048, 1, W, P, B, era, R, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpMine(rsa2048, T_PLACEHOLDER, W, P, B, era, 0, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
    }

    /// What stood between this build and a public chain number once its configuration is
    /// right: the largest number of leaves in one `recordLeaves`. HyperEVM's layer has set it
    /// since ticket 67, at 2,500, and the mine as built now deploys on that chain's number.
    /// Another chain's layer has not, and its build still waits: a limit is measured on its own
    /// chain and never inherited.
    function testTheMineAsBuiltWaitsForTheLeavesLimitOfItsChainUntilThatChainHasSetIt() public {
        vm.chainId(publicChain);
        if (publicChain == 998) {
            PrrpMine built = new PrrpMine(rsa2048, T_PLACEHOLDER, W, P, B, era, R, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
            require(built.maxLeaves() == 2_500, "the HyperEVM build deploys, with its measured limit");
            return;
        }
        vm.expectRevert(
            abi.encodeWithSelector(
                PrrpChainRules.ChainConstantNotSet.selector, publicChain, bytes32("recordLeaves maximum leaves")
            )
        );
        new PrrpMine(rsa2048, T_PLACEHOLDER, W, P, B, era, R, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
    }

    // ------------------------------------------------------------------ the token's part of it

    function testTheTokenOfAPublicDeploymentCarriesTheMinesBudgetWindowEraAndStart() public {
        vm.chainId(publicChain);
        PrrpMine mine = _deploy(rsa2048, _approved(), ROOT_PLACEHOLDER);
        PrrpToken token = PrrpToken(address(mine.token()));

        require(token.creator() == address(mine), "the mine is the token's only mining creator");
        require(token.APPROVED_CONFIGURATION() == tokenFingerprint, "the token's fingerprint in the release");
        require(token.epochBudget() == 41_666_666666666666666666 && mine.epochBudget() == token.epochBudget(), "B");
        require(token.workWindow() == 3600 && mine.workWindow() == token.workWindow(), "W");
        require(token.eraLength() == era && mine.eraLength() == token.eraLength(), "H");
        require(token.earliestStart() == T0_PLACEHOLDER && mine.earliestStart() == token.earliestStart(), "t0");
    }

    function testAMineWhoseTokenWouldCarryAnotherValueFailsToDeployOnAPublicChain() public {
        vm.chainId(publicChain);
        uint256[7] memory values = _approved();

        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new MineWhoseTokenHasAnotherBudget(rsa2048, values, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new MineWhoseTokenHasAnotherWindow(rsa2048, values, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new MineWhoseTokenHasAnotherEraLength(rsa2048, values, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new MineWhoseTokenHasAnotherStart(rsa2048, values, ROOT_PLACEHOLDER);

        // The same stand-ins deploy where nothing is checked, so the refusals above are the
        // token's check and not a fault of the stand-ins.
        vm.chainId(31337);
        require(
            new MineWhoseTokenHasAnotherBudget(rsa2048, values, ROOT_PLACEHOLDER).token().epochBudget() == B + 1,
            "the stand-in deploys on a local chain"
        );
    }

    function testATokenDeployedAloneOnAPublicChainTakesOnlyTheApprovedSchedule() public {
        vm.chainId(publicChain);
        PrrpToken token = new PrrpToken(ANYONE, B, W, era, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
        require(token.eraLength() == era, "the approved schedule deploys");

        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpToken(ANYONE, B + 1, W, era, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpToken(ANYONE, B, W + 1, era, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpToken(ANYONE, B, W, otherReleasesEra, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpToken(ANYONE, B, W, era, T0_PLACEHOLDER + 1, ROOT_PLACEHOLDER);
        vm.expectPartialRevert(PrrpChainRules.ConfigurationNotApproved.selector);
        new PrrpToken(ANYONE, B, W, era, T0_PLACEHOLDER, bytes32(0));
    }

    // ------------------------------------------------------------------ two releases of one layer

    /// The test-network release and the rehearsal's differ in the era length alone, and each
    /// refuses the other's. Run under both profiles, this is each release refusing the other.
    function testThisReleaseRefusesTheEraLengthOfTheOtherRelease() public {
        require(MINE_WITH_ERA_3500 != MINE_WITH_ERA_72, "the two releases have different fingerprints");
        require(era != otherReleasesEra, "and different era lengths");

        vm.chainId(publicChain);
        uint256[7] memory values = _approved();
        values[4] = otherReleasesEra;
        _refused(rsa2048, values, ROOT_PLACEHOLDER, "the other release's era length");

        require(_deploy(rsa2048, _approved(), ROOT_PLACEHOLDER).eraLength() == era, "its own era length deploys");
        bytes32 otherReleases = era == ERA_FOR_USE ? MINE_WITH_ERA_72 : MINE_WITH_ERA_3500;
        require(
            _deploy(rsa2048, _approved(), ROOT_PLACEHOLDER).APPROVED_CONFIGURATION() != otherReleases,
            "this build does not carry the other release's fingerprint"
        );
    }

    // ------------------------------------------------------------------ one layer for each chain

    /// The fingerprint is held in the chain layer, so a build is for one chain: it lists that
    /// chain's public number and refuses the other chain's, even with its approved values.
    function testThisBuildRefusesThePublicChainNumberOfTheOtherChainsLayer() public {
        vm.chainId(anotherLayersChain);
        vm.expectRevert(abi.encodeWithSelector(PrrpChainRules.ChainNotListed.selector, anotherLayersChain));
        new ApprovedMineWithALeavesLimit(rsa2048, _approved(), ROOT_PLACEHOLDER);
        vm.expectRevert(abi.encodeWithSelector(PrrpChainRules.ChainNotListed.selector, anotherLayersChain));
        new PrrpMine(rsa2048, T_PLACEHOLDER, W, P, B, era, R, T0_PLACEHOLDER, ROOT_PLACEHOLDER);
        vm.expectRevert(abi.encodeWithSelector(PrrpChainRules.ChainNotListed.selector, anotherLayersChain));
        new PrrpToken(ANYONE, B, W, era, T0_PLACEHOLDER, ROOT_PLACEHOLDER);

        // HyperEVM mainnet is listed by neither.
        vm.chainId(999);
        vm.expectRevert(abi.encodeWithSelector(PrrpChainRules.ChainNotListed.selector, 999));
        new ApprovedMineWithALeavesLimit(rsa2048, _approved(), ROOT_PLACEHOLDER);
    }

    // ------------------------------------------------------------------ a local chain

    function testALocalChainAcceptsShortEpochsAndTheTestModulusInTheSameBuild() public {
        vm.chainId(31337);
        PrrpMine mine = new PrrpMine(testModulus, 1, 7, 9, 5, 2, 0, 0, bytes32(0));
        require(mine.APPROVED_CONFIGURATION() == mineFingerprint, "the same build, with its fingerprint");
        require(mine.squarings() == 1 && mine.primalityRounds() == 0, "T = 1 and R = 0");
        require(mine.workWindow() == 7 && mine.proofWindow() == 9, "epochs of seconds");
        require(mine.epochBudget() == 5 && mine.eraLength() == 2 && mine.earliestStart() == 0, "B, H and t0");
        require(keccak256(mine.modulus()) == keccak256(testModulus), "the test modulus");
        require(mine.token().eraLength() == 2, "and its token");
    }

    /// The real modulus, 64 primality rounds, the real budget, windows and era, and a computation
    /// of 1,000 squarings: seed, commitment with a relay tip, proof, collection. The seed, the
    /// commitment, the result, the proof value and the hint are the reference model's.
    function testTheRealModulusRunsAShortComputationEndToEndOnALocalChain() public {
        uint256 start = 1_000_000;
        address recipient = releaseVm.parseJsonAddress(fixture, ".recipient");
        address payee = releaseVm.parseJsonAddress(fixture, ".payee");
        uint256 tip = vm.parseJsonUint(fixture, ".tip");
        require(vm.parseJsonUint(fixture, ".mine.chain_id") == 31337 && block.chainid == 31337, "a local chain");
        require(keccak256(rsa2048) == RSA_2048_ID, "the fixture's modulus is the RSA-2048 challenge number");
        require(tip == 20 ether, "the fixture's tip");

        vm.warp(start);
        vm.roll(500);
        PrrpMine mine = _buildAt(
            releaseVm.parseJsonAddress(fixture, ".mine.contract"),
            abi.encode(rsa2048, vm.parseJsonUint(fixture, ".mine.T"), W, P, B, ERA_FOR_USE, R, start, bytes32(0))
        );
        require(mine.squarings() == 1000 && mine.primalityRounds() == 64, "1,000 squarings, 64 rounds");
        require(mine.modulusId() == RSA_2048_ID, "on the real modulus");

        require(mine.advance() == CoreMine.Step.StartEpoch, "epoch 1 starts");
        miningVm.setBlockhash(500, releaseVm.parseJsonBytes32(fixture, ".block_hash"));
        vm.roll(501);
        require(mine.advance() == CoreMine.Step.FixSeed, "its seed is fixed");
        require(mine.epoch(1).seed == releaseVm.parseJsonBytes32(fixture, ".seed"), "the reference model's seed");

        mine.recordCommitment(1, releaseVm.parseJsonBytes32(fixture, ".commitment"));

        CoreMine.Proof memory proof;
        proof.number = 1;
        proof.recipient = recipient;
        proof.result = vm.parseJsonBytes(fixture, ".y");
        proof.proofValue = vm.parseJsonBytes(fixture, ".pi");
        proof.hint = uint16(vm.parseJsonUint(fixture, ".hint"));
        proof.tip = tip;
        proof.payee = payee;
        proof.tipAuthorization = vm.parseJsonBytes(fixture, ".tip_authorization");
        vm.warp(start + W);
        vm.prank(ANYONE);
        mine.prove(proof);
        require(mine.epoch(1).count == 1, "one verified claim");

        // The same result offered for another recipient is refused.
        CoreMine.Proof memory wrong = proof;
        wrong.recipient = payee;
        vm.expectRevert();
        mine.prove(wrong);

        vm.warp(start + W + P);
        vm.prank(ANYONE);
        mine.collect(1, recipient);
        PrrpToken token = PrrpToken(address(mine.token()));
        require(token.balanceOf(recipient) == 41_646_666666666666666666, "the budget less the tip, to the recipient");
        require(token.balanceOf(payee) == 20 ether, "the tip, to the payee");
        require(token.minedTotal() == 41_666_666666666666666666, "one epoch budget created");
    }

    // ------------------------------------------------------------------ the record

    /// Printed with `-vv`: the fingerprint and each value behind it, read from the contracts
    /// deployed with them on the public chain number.
    function testPrintsTheFingerprintAndEachValueBehindIt() public {
        vm.chainId(publicChain);
        PrrpMine mine = _deploy(rsa2048, _approved(), ROOT_PLACEHOLDER);
        PrrpToken token = PrrpToken(address(mine.token()));
        emit log_named_string("build profile", profile);
        emit log_named_uint("public chain number", publicChain);
        emit log_named_bytes32("fingerprint of the mining configuration", mine.APPROVED_CONFIGURATION());
        emit log_named_bytes32("modulus identifier", mine.modulusId());
        emit log_named_uint("T, squarings (PLACEHOLDER, not calibrated)", mine.squarings());
        emit log_named_uint("W, work window, seconds", mine.workWindow());
        emit log_named_uint("P, proof window, seconds", mine.proofWindow());
        emit log_named_uint("B, first-era epoch budget, base units", mine.epochBudget());
        emit log_named_uint("H, era length, seeded epochs", mine.eraLength());
        emit log_named_uint("R, primality rounds", mine.primalityRounds());
        emit log_named_uint("hint width, bits", mine.HINT_BITS());
        emit log_named_uint("longest path, siblings", mine.MAX_PATH());
        emit log_named_uint("t0, earliest start (PLACEHOLDER, none announced)", mine.earliestStart());
        emit log_named_bytes32("airdrop root (PLACEHOLDER, no snapshot taken)", token.airdropRoot());
        emit log_named_bytes32("fingerprint of the token's schedule (B, W, H, t0, airdrop root)", token.APPROVED_CONFIGURATION());
        require(mine.APPROVED_CONFIGURATION() == mineFingerprint, "the fingerprint printed is the release's");
    }

    // ------------------------------------------------------------------ helpers

    function _profileIs(string memory name) private view returns (bool) {
        return keccak256(bytes(profile)) == keccak256(bytes(name));
    }

    /// `T`, `W`, `P`, `B`, `H`, `R` and `t0` of the configuration this build is expected to approve.
    function _approved() private view returns (uint256[7] memory) {
        return [T_PLACEHOLDER, W, P, B, era, R, T0_PLACEHOLDER];
    }

    function _deploy(bytes memory modulus_, uint256[7] memory values, bytes32 root) private returns (PrrpMine) {
        return new ApprovedMineWithALeavesLimit(modulus_, values, root);
    }

    function _refused(bytes memory modulus_, uint256[7] memory values, bytes32 root, string memory what) private {
        try new ApprovedMineWithALeavesLimit(modulus_, values, root) {
            revert(string.concat("deployed with ", what));
        } catch (bytes memory reason) {
            require(
                reason.length >= 4 && bytes4(reason) == PrrpChainRules.ConfigurationNotApproved.selector,
                string.concat("refused as a configuration that is not approved: ", what)
            );
        }
    }

    /// Run the mine's creation program at `place` and keep what it returns as the code, so that
    /// the mine and the token it creates are where the reference model computed for.
    function _buildAt(address place, bytes memory constructorValues) private returns (PrrpMine) {
        vm.etch(place, abi.encodePacked(type(PrrpMine).creationCode, constructorValues));
        (bool built, bytes memory code) = place.call("");
        require(built && code.length != 0, "the constructor ran at the fixture's address");
        vm.etch(place, code);
        return PrrpMine(place);
    }
}
