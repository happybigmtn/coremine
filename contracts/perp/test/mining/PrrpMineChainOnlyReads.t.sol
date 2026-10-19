// SPDX-License-Identifier: MIT
pragma solidity ^0.8.30;
import {CoreMine} from "../../src/core/CoreMine.sol";

import {PrrpMine} from "../../configurations/prrp/PrrpMine.sol";
import {vm} from "../Vm.sol";
import {miningVm, MiningVm} from "./MiningVm.sol";
import {vectorsVm} from "./PrrpMineCommitments.t.sol";
import {proofVm} from "./ProofVectors.sol";
import {CollectionMine} from "./CollectionMine.sol";
import {shortProofsVm} from "./PrrpMineCollectionCounts.t.sol";
import {gasVm} from "./PrrpMineAdvanceGas.t.sol";

/// @notice Test only. A history of 106 epochs of the mine at the vectors' address, with verified
/// claims in the first 104, written by the reference model
/// (`scripts/perp_consent_test_proofs.py`, which says who claims in which epoch and with
/// what tip). A test replays it: every epoch is started in a block with the hash the file gives,
/// its commitments are recorded in the file's order, its claims are proved in its proof window
/// by `RELAYER`, and once it is final the rewards the file marks as collected are collected by
/// `COLLECTOR`.
///
/// Every seed, and every amount, tip and address a test expects, is read from the file, where
/// the reference model of the schedule worked it. None is computed here.
///
/// The proofs are of computations of 16 squarings on the test modulus, whose factors are
/// published. Nothing here says anything about the real modulus, the real workload or the setup
/// assumption.
abstract contract ClaimsHistory is CollectionMine {
    uint256 constant SHORT_SQUARINGS = 16;
    uint256 constant SHORT_ROUNDS = 8;
    address constant COLLECTOR = address(0xC0113C7);

    struct History {
        bytes32[] hashes;
        bytes32[] seeds;
        uint256[] firstClaim;
        address[] recipients;
        bytes[] results;
        uint256[] hints;
        uint256[] tips;
        address[] payees;
        bytes32[] commitments;
        uint256[] collected;
        address[] paidTo;
        bytes one;
    }

    string file;
    address watched;
    address steady;
    address payee;

    function _readHistory() internal returns (History memory h) {
        file = vm.readFile("test/fixtures/prrp_claims_history_test_proofs_consent_v2.json");
        _loadTestKeys(file);
        require(vm.parseJsonUint(file, ".mine.T") == SHORT_SQUARINGS, "the fixture's T");
        require(vm.parseJsonUint(file, ".mine.R") == SHORT_ROUNDS, "the fixture's R");
        require(vm.parseJsonUint(file, ".mine.B") == B && vm.parseJsonUint(file, ".mine.H") == H, "its B and H");
        require(vm.parseJsonUint(file, ".mine.chain_id") == 31337, "the fixture's chain");
        require(proofVm.parseJsonAddress(file, ".mine.contract") == VECTOR_MINE, "the fixture's mine");
        require(proofVm.parseJsonAddress(file, ".submitter") == RELAYER, "the fixture's submitter");
        watched = proofVm.parseJsonAddress(file, ".watched");
        steady = proofVm.parseJsonAddress(file, ".steady");
        payee = proofVm.parseJsonAddress(file, ".payee");
        h.hashes = vectorsVm.parseJsonBytes32Array(file, ".block_hashes");
        h.seeds = vectorsVm.parseJsonBytes32Array(file, ".seeds");
        h.firstClaim = shortProofsVm.parseJsonUintArray(file, ".first_claim");
        h.recipients = shortProofsVm.parseJsonAddressArray(file, ".claims.recipient");
        h.results = shortProofsVm.parseJsonBytesArray(file, ".claims.y");
        h.hints = shortProofsVm.parseJsonUintArray(file, ".claims.hint");
        h.tips = shortProofsVm.parseJsonUintArray(file, ".claims.tip");
        h.payees = shortProofsVm.parseJsonAddressArray(file, ".claims.payee");
        h.commitments = vectorsVm.parseJsonBytes32Array(file, ".claims.commitment");
        h.collected = shortProofsVm.parseJsonUintArray(file, ".claims.collected");
        h.paidTo = shortProofsVm.parseJsonAddressArray(file, ".claims.paid_to");
        h.one = vm.parseJsonBytes(file, ".pi");
        require(h.hashes.length == vm.parseJsonUint(file, ".epochs"), "a starting block for every epoch");
        require(h.firstClaim.length == h.hashes.length + 1, "and where each epoch's claims begin and end");
    }

    /// Start the epochs 1 to `last`, one every `W` seconds. In the block after an epoch's start:
    /// its commitments, the proofs of the epoch before it and the collections of the epoch before
    /// that, which is final from this second on.
    function _replay(History memory h, uint256 last) internal {
        for (uint256 number = 1; number <= last; number++) {
            vm.warp(T0 + (number - 1) * W);
            _startAndFixSeed(h.hashes[number - 1]);
            require(mine.epoch(number).seed == h.seeds[number - 1], "the seed the reference model gives");
            for (uint256 i = h.firstClaim[number - 1]; i < h.firstClaim[number]; i++) {
                mine.recordCommitment(number, h.commitments[i]);
            }
            if (number < 2) continue;
            for (uint256 i = h.firstClaim[number - 2]; i < h.firstClaim[number - 1]; i++) {
                CoreMine.Proof memory proof;
                proof.number = number - 1;
                proof.recipient = h.recipients[i];
                proof.result = h.results[i];
                proof.proofValue = h.one;
                proof.hint = uint16(h.hints[i]);
                proof.tip = h.tips[i];
                proof.payee = h.payees[i];
                _authorize(proof);
                vm.prank(RELAYER);
                mine.prove(proof);
            }
            if (number < 3) continue;
            for (uint256 i = h.firstClaim[number - 3]; i < h.firstClaim[number - 2]; i++) {
                if (h.collected[i] == 0) continue;
                vm.prank(COLLECTOR);
                mine.collect(number - 2, h.recipients[i]);
            }
        }
        require(mine.latestEpoch() == last, "the history ends at its last epoch");
    }

    // ------------------------------------------------------------------ an event query

    /// What a node returns for one log of a query: the log and its place in the chain's order.
    struct Found {
        uint256 place;
        MiningVm.Log log;
    }

    /// What `eth_getLogs` answers for one address and one filter over the first four topics, a
    /// zero word standing for "any": the logs of `emitter` whose topics match, in the chain's
    /// order. Nothing but the emitter and the topics is looked at.
    function _query(MiningVm.Log[] memory chain, address emitter, bytes32[4] memory filter)
        internal
        pure
        returns (Found[] memory found)
    {
        found = new Found[](chain.length);
        uint256 count;
        for (uint256 i = 0; i < chain.length; i++) {
            if (chain[i].emitter != emitter) continue;
            bool matches = true;
            for (uint256 t = 0; t < 4 && matches; t++) {
                if (filter[t] == bytes32(0)) continue;
                matches = chain[i].topics.length > t && chain[i].topics[t] == filter[t];
            }
            if (matches) found[count++] = Found(i, chain[i]);
        }
        assembly {
            mstore(found, count)
        }
    }

    function _topic(address account) internal pure returns (bytes32) {
        return bytes32(uint256(uint160(account)));
    }
}

/// @notice What a client with nothing but a chain endpoint reads from the mine
/// (`decentralized-operation.md`, section 6.2): its payments, from `Collected` filtered by an
/// indexed address, and the claims whose tip is owed to it, from `ClaimVerified` filtered the
/// same way.
contract PrrpMineChainOnlyReadsTest is ClaimsHistory {
    /// What the worst page of `claims` is held under, as a call of its own: a little above the
    /// measured figure, so that a change which makes a page dearer is noticed.
    uint256 constant PAGE_GAS_HELD_UNDER = 320_000;

    function setUp() public {
        _readVectors();
        _build(SHORT_SQUARINGS, SHORT_ROUNDS, B, H);
    }

    /// One payment as a client reconstructs it: the epoch, whose claim it was collected for, the
    /// amount, and whether it was the tip of that claim.
    struct Payment {
        uint256 epoch;
        address claimOf;
        uint256 amount;
        bool asPayee;
    }

    /// The payments to `account` that a list of `Collected` events holds. Reads nothing else.
    function _paymentsIn(Found[] memory events, address account)
        private
        pure
        returns (Payment[] memory payments, uint256 total)
    {
        payments = new Payment[](2 * events.length);
        uint256 count;
        for (uint256 i = 0; i < events.length; i++) {
            MiningVm.Log memory log = events[i].log;
            (uint256 toRecipient, uint256 tipPaid,) = abi.decode(log.data, (uint256, uint256, address));
            address claimOf = address(uint160(uint256(log.topics[2])));
            if (claimOf == account && toRecipient != 0) {
                payments[count++] = Payment(uint256(log.topics[1]), claimOf, toRecipient, false);
                total += toRecipient;
            }
            if (log.topics[3] == _topic(account) && tipPaid != 0) {
                payments[count++] = Payment(uint256(log.topics[1]), claimOf, tipPaid, true);
                total += tipPaid;
            }
        }
        assembly {
            mstore(payments, count)
        }
    }

    /// The two answers put in the chain's order, an event that both hold taken once.
    function _merged(Found[] memory one, Found[] memory other) private pure returns (Found[] memory merged) {
        merged = new Found[](one.length + other.length);
        uint256 count;
        uint256 i;
        uint256 j;
        while (i < one.length || j < other.length) {
            if (j == other.length || (i < one.length && one[i].place <= other[j].place)) {
                if (j < other.length && one[i].place == other[j].place) j++;
                merged[count++] = one[i++];
            } else {
                merged[count++] = other[j++];
            }
        }
        assembly {
            mstore(merged, count)
        }
    }

    /// Fifty final epochs. The watched address is paid as a recipient, as the payee another miner
    /// named, and as its own payee; other addresses are paid in the same epochs. A client asks
    /// its endpoint twice for `Collected`, once with the address as the recipient topic and once
    /// as the topic of the address paid, and from the answers alone lists every amount created
    /// for it: the file's list, to the base unit, summing to the address's balance.
    function testAClientReconstructsEveryPaymentToOneAddressAcrossFiftyEpochsFromFilteredQueriesAlone() public {
        History memory h = _readHistory();
        uint256 through = vm.parseJsonUint(file, ".payments_to_watched.through_epoch");
        require(through == 50, "fifty epochs");
        miningVm.recordLogs();
        // Two more epochs are started so that epoch 50 is final and collected.
        _replay(h, through + 2);
        MiningVm.Log[] memory chain = miningVm.getRecordedLogs();

        Found[] memory asRecipient = _query(chain, address(mine), [COLLECTED, bytes32(0), _topic(watched), bytes32(0)]);
        Found[] memory asPayee = _query(chain, address(mine), [COLLECTED, bytes32(0), bytes32(0), _topic(watched)]);
        require(asRecipient.length != 0 && asPayee.length != 0, "each query finds events");
        Found[] memory events = _merged(asRecipient, asPayee);
        require(
            events.length == vm.parseJsonUint(file, ".payments_to_watched.events_naming_watched"),
            "the events that name the address, each once"
        );
        require(events.length < asRecipient.length + asPayee.length, "one that names it twice is in both answers");
        (Payment[] memory payments, uint256 total) = _paymentsIn(events, watched);

        uint256[] memory epochs = shortProofsVm.parseJsonUintArray(file, ".payments_to_watched.epoch");
        address[] memory claimOf = shortProofsVm.parseJsonAddressArray(file, ".payments_to_watched.claim_of");
        uint256[] memory amounts = shortProofsVm.parseJsonUintArray(file, ".payments_to_watched.amount");
        uint256[] memory asTip = shortProofsVm.parseJsonUintArray(file, ".payments_to_watched.as_payee");
        require(payments.length == amounts.length && amounts.length == 76, "every payment and no other");
        for (uint256 i = 0; i < payments.length; i++) {
            require(payments[i].epoch == epochs[i], "the payment's epoch");
            require(payments[i].claimOf == claimOf[i], "whose claim it was collected for");
            require(payments[i].amount == amounts[i], "its amount");
            require(payments[i].asPayee == (asTip[i] == 1), "whether it was a tip");
        }
        require(payments[0].epoch == 1 && payments[payments.length - 1].epoch == through, "from epoch 1 to epoch 50");
        require(total == vm.parseJsonUint(file, ".payments_to_watched.total"), "the sum the file gives");
        require(total == 104336_996571858723958306, "which is 104,336.996571858723958306 PRRP");
        require(token.balanceOf(watched) == total, "and all the address holds");
    }

    /// A relayer finds the claims whose tip is owed to it without knowing the miners: it asks for
    /// `ClaimVerified` with its own address as the topic of the address to pay.
    function testTheClaimsWhoseTipIsOwedToOneAddressAreFoundByAFilteredQueryOfClaimVerified() public {
        History memory h = _readHistory();
        uint256 last = 52;
        miningVm.recordLogs();
        _replay(h, last);
        Found[] memory events =
            _query(miningVm.getRecordedLogs(), address(mine), [CLAIM_VERIFIED, bytes32(0), bytes32(0), _topic(watched)]);

        // The claims of the epochs proved so far, 1 to 51, that the file says are paid to it.
        uint256 next;
        for (uint256 i = 0; i < h.firstClaim[last - 1]; i++) {
            if (h.paidTo[i] != watched) continue;
            require(next < events.length, "every such claim is found");
            MiningVm.Log memory log = events[next++].log;
            require(h.firstClaim[uint256(log.topics[1]) - 1] <= i && i < h.firstClaim[uint256(log.topics[1])], "its epoch");
            require(log.topics[2] == _topic(h.recipients[i]), "its recipient");
            require(keccak256(log.data) == keccak256(abi.encode(h.tips[i], RELAYER)), "its tip and its submitter");
        }
        require(next == events.length && next == 45, "and no other: 45 claims");
    }

    // ------------------------------------------------------------------ the paged view of claims

    /// Every entry a client reads when it walks `recipient`'s claims from epoch 1 in pages of
    /// `size` entries, one after the other, until a page comes back shorter than it asked for.
    function _walk(address recipient, uint256 size) private view returns (CoreMine.Claim[] memory all) {
        all = new CoreMine.Claim[](mine.latestEpoch() + 1);
        uint256 count;
        while (true) {
            CoreMine.Claim[] memory page = mine.claims(recipient, 1 + count, size);
            require(page.length <= size, "a page is no longer than was asked for");
            for (uint256 i = 0; i < page.length; i++) {
                all[count++] = page[i];
            }
            if (page.length < size) break;
        }
        assembly {
            mstore(all, count)
        }
    }

    /// The whole history, 106 epochs. The watched address has no claim in some epochs, a claim
    /// left uncollected in others and a collected one in the rest, with four kinds of tip.
    /// Walked in pages of 1, of 7, of 53 and of 100 entries, the view returns one entry for each
    /// epoch, in the order of the epochs, each time the same: what the file says the claim of
    /// that epoch is.
    function testThePagedViewReturnsARecipientsClaimOfEveryEpochExactlyOnceInEpochOrderWhateverThePageSize() public {
        History memory h = _readHistory();
        _replay(h, h.hashes.length);
        uint256[] memory states = shortProofsVm.parseJsonUintArray(file, ".claims_of_watched.state");
        uint256[] memory tips_ = shortProofsVm.parseJsonUintArray(file, ".claims_of_watched.tip");
        address[] memory paidTo = shortProofsVm.parseJsonAddressArray(file, ".claims_of_watched.paid_to");
        require(states.length == 106, "the file says what each of the 106 epochs holds");

        uint256[4] memory sizes = [uint256(1), 7, 53, 100];
        for (uint256 s = 0; s < sizes.length; s++) {
            CoreMine.Claim[] memory all = _walk(watched, sizes[s]);
            require(all.length == 106, "one entry for each epoch, and no more");
            for (uint256 i = 0; i < all.length; i++) {
                require(uint256(all[i].state) == states[i], "the state of the claim of epoch i + 1");
                require(all[i].tip == tips_[i], "its tip");
                require(all[i].paidTo == paidTo[i], "the address its tip is paid to");
            }
        }
        // The file's entries by hand, one of each kind. Epoch 3: collected, an open tip, stored
        // for the sender of the proof. Epoch 4: the recipient is its own payee. Epoch 7: no
        // claim. Epoch 22: verified and never collected, a tip of one PRRP for the named payee.
        CoreMine.Claim[] memory few = mine.claims(watched, 3, 2);
        require(few.length == 2, "two entries were asked for");
        require(few[0].state == CoreMine.ClaimState.Collected && few[0].tip == 1e18 && few[0].paidTo == RELAYER, "3");
        require(few[1].state == CoreMine.ClaimState.Collected && few[1].tip == 1e18 && few[1].paidTo == watched, "4");
        few = mine.claims(watched, 7, 1);
        require(few[0].state == CoreMine.ClaimState.None && few[0].tip == 0 && few[0].paidTo == address(0), "7");
        few = mine.claims(watched, 22, 1);
        require(few[0].state == CoreMine.ClaimState.Verified && few[0].tip == 1e18 && few[0].paidTo == payee, "22");
    }

    event log_named_uint(string key, uint256 val);

    /// The gas of one page read as a call of its own, the 21,000 of a transaction included.
    function _pageGas(address recipient, uint256 firstEpoch, uint256 count) private view returns (uint256) {
        mine.claims(recipient, firstEpoch, count);
        return gasVm.lastFrameGas().gasTotalUsed;
    }

    /// A page holds at most the compiled number of entries, 100, however many are asked for, so
    /// the work of one call does not grow with the history. The worst page is measured: 100
    /// entries read from storage no call has touched, each a claim with a state, a tip and an
    /// address, which the address `steady` has in every epoch. Run with `-vv` to see the figure.
    function testAPageHoldsAtMostTheCompiledNumberOfEntriesAndTheGasOfTheWorstPageIsBounded() public {
        History memory h = _readHistory();
        _replay(h, h.hashes.length);
        require(mine.MAX_CLAIMS_PAGE() == 100, "the compiled number of entries");

        CoreMine.Claim[] memory page = mine.claims(steady, 1, 106);
        require(page.length == 100, "106 entries asked for, 100 returned");
        require(mine.claims(steady, 1, type(uint256).max).length == 100, "and 100 for any larger number");
        uint256 steadyTip = vm.parseJsonUint(file, ".steady_tip");
        require(steadyTip == 0.5e18, "the file's tip of half a PRRP");
        for (uint256 i = 0; i < page.length; i++) {
            require(page[i].state == CoreMine.ClaimState.Collected, "every entry is a collected claim");
            require(page[i].tip == steadyTip && page[i].paidTo == payee, "with its tip and its payee");
        }
        // The next page begins where this one ended: epochs 101 to 104 with claims, 105 and 106,
        // which hold none, and nothing after the latest epoch.
        page = mine.claims(steady, 101, 100);
        require(page.length == 6, "the rest of the history");
        require(page[3].state == CoreMine.ClaimState.Collected && page[3].tip == steadyTip, "epoch 104");
        require(page[4].state == CoreMine.ClaimState.None && page[5].state == CoreMine.ClaimState.None, "105, 106");
        require(mine.claims(steady, 107, 100).length == 0, "nothing after the latest epoch");
        require(mine.claims(steady, type(uint256).max, type(uint256).max).length == 0, "however far after");
        require(mine.claims(steady, 1, 0).length == 0, "and nothing when nothing is asked for");

        uint256 worst = _pageGas(steady, 1, 100);
        require(
            worst == _pageGas(steady, 1, 100) && worst > 21_000,
            "run with forge's isolate setting on: one transaction a call"
        );
        emit log_named_uint("claims, a page of 100 entries, every one a claim, as a call of its own", worst);
        emit log_named_uint("  for each entry", (worst - 21_000) / 100);
        require(worst <= PAGE_GAS_HELD_UNDER, "the worst page stays under the figure held");
        require(_pageGas(steady, 5, type(uint256).max) <= PAGE_GAS_HELD_UNDER, "whatever number is asked for");
        require(_pageGas(watched, 1, 100) <= worst, "and a page with entries that hold no claim costs no more");
    }
}
