"""The second part of the PRRP reference model: eras, stored budgets, the mined ceiling, rewards and the airdrop tree.

Expected values come by a second route and never from the model's own formula. Amounts are read from the tables
and sentences of the specification annex (`docs/specs/prrp/token-and-mining.md`); sums are made by a loop over
every slot, which the model is told never to use; hashes are rebuilt with web3's packed encoder from Solidity types,
which is how a contract would write the same inputs; trees are rebuilt by splitting at the largest power of two
below the number of leaves, which is not how the model builds them; and entitlements are recomputed with exact
fractions.

Every address and every holding here is artificial. Nothing in this file says anything about the real airdrop list.
"""
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import unittest
from decimal import Decimal
from fractions import Fraction

from web3 import Web3

from perp_reference import airdrop, schedule
from coremine.configurations import prrp as configured
from perp_reference.mining import Refused

ROOT = pathlib.Path(__file__).resolve().parent.parent
ANNEX = (ROOT / 'docs/specs/prrp/token-and-mining.md').read_text()
FIRST_VECTORS = ROOT / 'docs/specs/perp-mining-vectors/vectors.json'
VECTORS = ROOT / 'docs/specs/prrp-emission-vectors/vectors.json'

B = 41_666_666666666666666666          # floor(1,000,000 x 10^18 / 24), written out
W, H, T0 = 3600, 3500, 1_800_000_000


def prrp(text):
    """A PRRP amount as the specification prints it, in base units."""
    amount = Decimal(text.replace(',', '')) * 10 ** 18
    assert amount == amount.to_integral_value(), text
    return int(amount)


def stated(pattern):
    """The PRRP amount the annex states in the one place the pattern matches."""
    found = re.findall(pattern, ANNEX)
    assert len(set(found)) == 1, (pattern, found)
    return prrp(found[0])


def slot_by_slot(first_budget, era_length, slots):
    """The sum of the first `slots` slot budgets, one slot at a time."""
    total = 0
    for slot in range(1, slots + 1):
        era = (slot - 1) // era_length + 1
        if era <= 76:
            total += first_budget >> (era - 1)
    return total


class BudgetTests(unittest.TestCase):
    def test_first_budget_is_a_million_prrp_a_day_spread_over_24_epochs_rounded_down(self):
        self.assertEqual(configured.FIRST_BUDGET, B)
        self.assertEqual(configured.FIRST_BUDGET, stated(r'= ([\d,.]+) PRRP \|\n\| Work window'))
        self.assertEqual((B * 24, (B + 1) * 24 > 10 ** 24), (10 ** 24 - 16, True))

    def test_budgets_of_the_first_five_eras_equal_the_specifications_table(self):
        table = re.findall(r'^\| (\d) \| ([\d,.]+) \| [\d.]+% \|$', ANNEX, re.M)
        self.assertEqual([int(era) for era, _ in table], [1, 2, 3, 4, 5])
        for era, amount in table:
            first_place = (int(era) - 1) * H + 1
            self.assertEqual(schedule.budget(B, H, first_place), prrp(amount), era)
            self.assertEqual(schedule.budget(B, H, first_place + H - 1), prrp(amount), era)

    def test_budget_halves_between_the_last_epoch_of_one_era_and_the_first_of_the_next(self):
        self.assertEqual([schedule.budget(B, H, place) for place in (1, 3500, 3501, 7000, 7001)],
                         [B, B, 20_833_333333333333333333, 20_833_333333333333333333, 10_416_666666666666666666])

    def test_the_seventy_sixth_era_pays_one_base_unit_and_the_seventy_seventh_nothing(self):
        self.assertEqual([schedule.budget(B, H, place) for place in (262_500, 262_501, 266_000, 266_001, 10 ** 9)],
                         [2, 1, 1, 0, 0])

    def test_no_budget_from_the_seventy_seventh_era_even_when_halving_would_leave_something(self):
        large = 1 << 200
        self.assertEqual(schedule.budget(large, 72, 76 * 72), 1 << 125)
        self.assertEqual(schedule.budget(large, 72, 76 * 72 + 1), 0)

    def test_an_era_of_72_epochs_halves_after_72(self):
        self.assertEqual([schedule.budget(B, 72, place) for place in (72, 73, 144, 145, 5401, 5472, 5473)],
                         [B, B // 2, B // 2, B // 4, 1, 1, 0])

    def test_era_of_a_place_counts_from_one(self):
        self.assertEqual([schedule.era_of_place(H, place) for place in (1, 3500, 3501, 266_000, 266_001)],
                         [1, 1, 2, 76, 77])
        with self.assertRaises(ValueError):
            schedule.era_of_place(H, 0)

    def test_budget_stored_at_a_start_is_for_the_place_after_the_seeded_count(self):
        self.assertEqual([schedule.budget_at_start(B, H, seeded) for seeded in (0, 3499, 3500, 265_999, 266_000)],
                         [B, B, B // 2, 1, 0])

    def test_mine_reports_era_one_before_any_seed_and_then_the_era_of_the_last_seeded_epoch(self):
        self.assertEqual([schedule.reported_era(H, seeded) for seeded in (0, 1, 3500, 3501, 7000, 7001, 266_001)],
                         [1, 1, 1, 2, 2, 3, 77])
        self.assertEqual([schedule.reported_era(72, seeded) for seeded in (0, 72, 73)], [1, 1, 2])


class CeilingTests(unittest.TestCase):
    def ceiling(self, t, era_length=H, first_budget=B):
        return schedule.mined_ceiling(first_budget, W, era_length, T0, t)

    def test_nothing_before_the_start_and_nothing_until_one_whole_window_has_passed(self):
        self.assertEqual([self.ceiling(t) for t in (0, T0 - 1, T0, T0 + W - 1)], [0, 0, 0, 0])
        self.assertEqual([self.ceiling(t) for t in (T0 + W, T0 + 2 * W - 1, T0 + 2 * W)], [B, B, 2 * B])

    def test_it_grows_by_the_stated_amount_for_every_86_400_seconds_of_the_first_era(self):
        day = stated(r'which is ([\d,.]+) PRRP for every 86,400 seconds')
        self.assertEqual(day, 10 ** 24 - 16)
        self.assertEqual([self.ceiling(T0 + days * 86_400) for days in (1, 2, 145)], [day, 2 * day, 145 * day])

    def test_each_side_of_the_first_two_halvings(self):
        first_era = stated(r'The first era creates at most ([\d,.]+) PRRP')
        at = {k: self.ceiling(T0 + k * W) for k in (3499, 3500, 3501, 6999, 7000, 7001)}
        self.assertEqual(at[3500], first_era)
        self.assertEqual(at[3500] - at[3499], B)
        self.assertEqual(at[3501] - at[3500], 20_833_333333333333333333)
        self.assertEqual(at[7000] - at[6999], 20_833_333333333333333333)
        self.assertEqual(at[7001] - at[7000], 10_416_666666666666666666)
        self.assertEqual(self.ceiling(T0 + 3500 * W - 1), at[3499])

    def test_it_equals_a_sum_made_one_slot_at_a_time(self):
        for era_length, slots in ((3500, 1), (3500, 3499), (3500, 10_501), (3500, 265_999), (3500, 266_000),
                                  (3500, 270_000), (72, 71), (72, 73), (72, 1000), (72, 5472), (72, 6000),
                                  (1, 5), (1, 76), (1, 77)):
            self.assertEqual(self.ceiling(T0 + slots * W + 17, era_length), slot_by_slot(B, era_length, slots),
                             (era_length, slots))

    def test_slots_after_the_seventy_sixth_era_add_nothing(self):
        mined = stated(r'\| Largest mined supply \| ([\d,.]+) PRRP \|')
        self.assertEqual(mined, stated(r'\| `minedTotal` \| ([\d,.]+) PRRP \|'))
        self.assertEqual([self.ceiling(T0 + k * W) for k in (266_000, 266_001, 10 ** 12)], [mined] * 3)
        self.assertEqual(mined - self.ceiling(T0 + 265_999 * W), 1)
        large = 1 << 200
        self.assertEqual(self.ceiling(T0 + 5473 * W, 72, large), slot_by_slot(large, 72, 5472))

    def test_the_sum_over_all_eras_is_the_mined_ceiling_the_specification_states(self):
        mined = stated(r'\| Largest mined supply \| ([\d,.]+) PRRP \|')
        self.assertEqual(schedule.lifetime_mined(B, H), mined)
        self.assertEqual(configured.MINED_CEILING, mined)
        self.assertEqual(slot_by_slot(B, H, 300_000), mined)
        self.assertEqual(schedule.lifetime_mined(B, 72), slot_by_slot(B, 72, 6000))

    def test_the_airdrop_ceiling_is_a_nineteenth_of_the_mined_ceiling_and_five_percent_of_the_whole(self):
        airdrop = stated(r'\| Airdrop ceiling \| ([\d,.]+) PRRP \|')
        largest = stated(r'\| Largest possible supply \| ([\d,.]+) PRRP \|')
        self.assertEqual(configured.AIRDROP_CEILING, airdrop)
        self.assertEqual(configured.LARGEST_SUPPLY, largest)
        self.assertEqual((airdrop * 19, airdrop * 20, airdrop + configured.MINED_CEILING),
                         (configured.MINED_CEILING, largest, largest))

    def test_a_window_or_an_era_of_no_length_is_refused(self):
        for window, era_length in ((0, H), (W, 0)):
            with self.assertRaises(ValueError):
                schedule.mined_ceiling(B, window, era_length, T0, T0 + 1)


class RewardTests(unittest.TestCase):
    def test_worked_examples_of_the_first_era(self):
        thousand, ten, one = re.search(
            r'1,000 verified claims pay ([\d,.]+) PRRP each and leave 666 base units uncreated; ten verified claims '
            r'pay ([\d,.]+) PRRP each; one verified claim takes the whole ([\d,.]+) PRRP', ANNEX).groups()
        self.assertEqual([schedule.reward(B, count) for count in (1000, 10, 1)],
                         [prrp(thousand), prrp(ten), prrp(one)])
        self.assertEqual([schedule.uncreated(B, count) for count in (1000, 10, 1)], [666, 6, 0])

    def test_a_budget_smaller_than_its_count_pays_nothing(self):
        self.assertEqual((schedule.reward(1, 2), schedule.uncreated(1, 2)), (0, 1))
        self.assertEqual((schedule.reward(70, 1000), schedule.reward(0, 3)), (0, 0))

    def test_an_epoch_with_no_verified_claim_has_no_reward_to_ask_for(self):
        with self.assertRaises(ValueError):
            schedule.reward(B, 0)


def account(index):
    """An artificial address."""
    return bytes(Web3.keccak(text=f'test holder {index}'))[:20]


def packed(types, values):
    return bytes(Web3.solidity_keccak(types, values))


def leaf_hash(who, amount):
    return packed(['bytes1', 'string', 'address', 'uint256'],
                  [b'\x00', 'PRRP-airdrop', Web3.to_checksum_address(who), amount])


def node_hash(left, right):
    return packed(['bytes1', 'bytes32', 'bytes32'], [b'\x01', left, right])


def split_root(nodes):
    """The root over a row of leaf hashes, by splitting at the largest power of two below their number."""
    if len(nodes) == 1:
        return nodes[0]
    half = 1 << (len(nodes) - 1).bit_length() - 1
    return node_hash(split_root(nodes[:half]), split_root(nodes[half:]))


def refusal(case, call, *args):
    with case.assertRaises(Refused) as caught:
        call(*args)
    return caught.exception.reason


class AirdropLeafTests(unittest.TestCase):
    def test_leaf_is_prefix_label_account_and_amount_in_65_bytes(self):
        who, amount = account(1), 5 * 10 ** 18 + 7
        data = airdrop.leaf_input(who, amount)
        self.assertEqual((len(data), data[:1], data[1:13], data[13:33]), (65, b'\x00', b'PRRP-airdrop', who))
        self.assertEqual(int.from_bytes(data[33:], 'big'), amount)
        self.assertEqual(airdrop.leaf(who, amount), leaf_hash(who, amount))

    def test_account_is_20_bytes_and_amount_fits_32(self):
        self.assertEqual(refusal(self, airdrop.leaf, account(1) + b'\x00', 1), 'account_length')
        self.assertEqual(refusal(self, airdrop.leaf, account(1), 1 << 256), 'amount_out_of_range')
        self.assertEqual(refusal(self, airdrop.leaf, account(1), -1), 'amount_out_of_range')
        self.assertEqual(airdrop.leaf(account(1), (1 << 256) - 1), leaf_hash(account(1), (1 << 256) - 1))


class AirdropPathTests(unittest.TestCase):
    def test_a_root_that_is_one_leaf_has_an_empty_path_and_position_zero(self):
        self.assertEqual(airdrop.root_from_path(account(1), 9, 0, []), leaf_hash(account(1), 9))
        self.assertEqual(refusal(self, airdrop.root_from_path, account(1), 9, 1, []), 'position_out_of_range')

    def test_bit_k_of_the_position_says_whether_the_held_node_is_left_or_right(self):
        s0, s1, s2 = (bytes([n]) * 32 for n in (1, 2, 3))
        held = leaf_hash(account(1), 9)
        self.assertEqual(airdrop.root_from_path(account(1), 9, 0b000, [s0, s1, s2]),
                         node_hash(node_hash(node_hash(held, s0), s1), s2))
        self.assertEqual(airdrop.root_from_path(account(1), 9, 0b101, [s0, s1, s2]),
                         node_hash(s2, node_hash(node_hash(s0, held), s1)))

    def test_a_path_has_at_most_32_siblings_and_the_position_is_below_two_to_their_number(self):
        siblings = [bytes([n + 1]) * 32 for n in range(33)]
        expected = leaf_hash(account(1), 9)
        for level, sibling in enumerate(siblings[:32]):
            expected = node_hash(sibling, expected) if level in (0, 31) else node_hash(expected, sibling)
        self.assertEqual(airdrop.root_from_path(account(1), 9, (1 << 31) | 1, siblings[:32]), expected)
        self.assertEqual(refusal(self, airdrop.root_from_path, account(1), 9, 0, siblings), 'path_too_long')
        self.assertEqual(refusal(self, airdrop.root_from_path, account(1), 9, 1 << 32, siblings[:32]),
                         'position_out_of_range')
        self.assertEqual(refusal(self, airdrop.root_from_path, account(1), 9, 0, [bytes(31)]), 'sibling_length')

    def test_a_claim_is_accepted_only_when_the_path_reaches_the_root(self):
        sibling = leaf_hash(account(2), 4)
        root = node_hash(sibling, leaf_hash(account(1), 9))
        airdrop.check_claim(root, account(1), 9, 1, [sibling])
        for who, amount, position in ((account(1), 10, 1), (account(1), 9, 0), (account(3), 9, 1)):
            self.assertEqual(refusal(self, airdrop.check_claim, root, who, amount, position, [sibling]),
                             'path_does_not_reach_root')

    def test_an_account_and_amount_whose_bytes_are_the_two_children_of_an_inner_node_are_refused(self):
        # Label, account and amount fill 64 bytes, the size of two child hashes. With one prefix for leaves and
        # inner nodes, any pair of children that began with the label would be claimable as a leaf.
        who, amount = account(1), 10 ** 30
        left, right = b'PRRP-airdrop' + who, amount.to_bytes(32, 'big')
        self.assertEqual(airdrop.leaf_input(who, amount)[1:], left + right)
        root = node_hash(left, right)
        self.assertNotEqual(airdrop.leaf(who, amount), root)
        self.assertEqual(refusal(self, airdrop.check_claim, root, who, amount, 0, []), 'path_does_not_reach_root')


class AirdropTreeTests(unittest.TestCase):
    def entries(self, count):
        return [(account(index), 1000 + index) for index in range(count)]

    def test_leaves_stand_in_ascending_order_of_address_whatever_order_they_are_given_in(self):
        entries = self.entries(6)
        ordered = sorted(entries)
        self.assertNotEqual(entries, ordered)
        tree = airdrop.build_tree(entries)
        self.assertEqual(list(tree.entries), ordered)
        self.assertEqual(tree.root, airdrop.build_tree(entries[::-1]).root)
        self.assertEqual(list(tree.levels[0]), [leaf_hash(who, amount) for who, amount in ordered])

    def test_root_equals_a_tree_split_at_the_largest_power_of_two_for_every_size_up_to_33(self):
        for count in range(1, 34):
            ordered = sorted(self.entries(count))
            self.assertEqual(airdrop.build_tree(ordered).root,
                             split_root([leaf_hash(who, amount) for who, amount in ordered]), count)

    def test_every_leaf_of_an_odd_tree_has_a_path_that_reaches_the_root(self):
        for count in (1, 2, 3, 5, 7, 11):
            tree = airdrop.build_tree(self.entries(count))
            for index, (who, amount) in enumerate(tree.entries):
                position, path = tree.proof(index)
                self.assertEqual(airdrop.root_from_path(who, amount, position, path), tree.root, (count, index))

    def test_the_last_leaf_of_three_is_carried_up_and_has_a_one_sibling_path(self):
        tree = airdrop.build_tree(self.entries(3))
        a, b, c = (leaf_hash(who, amount) for who, amount in tree.entries)
        self.assertEqual(tree.root, node_hash(node_hash(a, b), c))
        self.assertEqual(tree.proof(2), (1, [node_hash(a, b)]))
        self.assertEqual(tree.proof(1), (1, [a, c]))

    def test_one_address_has_one_leaf_and_a_claim_of_nothing_has_none(self):
        with self.assertRaises(ValueError):
            airdrop.build_tree([(account(1), 5), (account(1), 6)])
        with self.assertRaises(ValueError):
            airdrop.build_tree([(account(1), 0)])
        with self.assertRaises(ValueError):
            airdrop.build_tree([])


class EntitlementTests(unittest.TestCase):
    def test_leftover_units_go_to_the_largest_remainders(self):
        # 100 units over holdings 5, 3, 3: exact shares 45.45, 27.27, 27.27. One unit is left over.
        low, mid, high = sorted(account(index) for index in range(3))
        self.assertEqual(airdrop.entitlements({high: 5, low: 3, mid: 3}, 100), [(low, 27), (mid, 27), (high, 46)])

    def test_ties_are_broken_by_ascending_address(self):
        # 10 units over holdings 5, 1, 1: exact shares 7 1/7, 1 3/7, 1 3/7. One unit is left over, and the two
        # small holders tie for the largest remainder.
        low, mid, high = sorted(account(index) for index in range(3))
        self.assertEqual(airdrop.entitlements({high: 1, mid: 1, low: 5}, 10), [(low, 7), (mid, 2), (high, 1)])
        self.assertEqual(airdrop.entitlements({high: 1, mid: 5, low: 1}, 10), [(low, 2), (mid, 7), (high, 1)])
        # 11 units over three equal holdings: 3 2/3 each, two units left over, a three-way tie.
        self.assertEqual(airdrop.entitlements({high: 9, mid: 9, low: 9}, 11), [(low, 4), (mid, 4), (high, 3)])

    def test_they_sum_to_the_ceiling_exactly_and_no_one_is_more_than_a_unit_from_the_exact_share(self):
        holdings = {account(index): 10 ** 18 * (index * index + 1) + index for index in range(40)}
        total = sum(holdings.values())
        result = airdrop.entitlements(holdings, configured.AIRDROP_CEILING)
        self.assertEqual([who for who, _ in result], sorted(holdings))
        self.assertEqual(sum(amount for _, amount in result), configured.AIRDROP_CEILING)
        exact = {who: Fraction(configured.AIRDROP_CEILING * held, total) for who, held in holdings.items()}
        extra = {who: amount - exact[who].__floor__() for who, amount in result}
        self.assertLessEqual(set(extra.values()), {0, 1})
        lucky = [who for who in holdings if extra[who]]
        by_remainder = sorted(holdings, key=lambda who: (-(exact[who] - exact[who].__floor__()), who))
        self.assertEqual(sorted(lucky), sorted(by_remainder[:len(lucky)]))
        self.assertGreater(len(lucky), 0)

    def test_a_single_holder_takes_the_whole_ceiling(self):
        self.assertEqual(airdrop.entitlements({account(1): 12345}, configured.AIRDROP_CEILING),
                         [(account(1), configured.AIRDROP_CEILING)])

    def test_a_holding_of_nothing_or_no_holder_at_all_is_refused(self):
        for holdings in ({}, {account(1): 0}, {account(1): 5, account(2) + b'\x00': 5}):
            with self.assertRaises(ValueError):
                airdrop.entitlements(holdings, 100)


def run_model(*args):
    return subprocess.run([sys.executable, '-B', '-m', 'coremine.configurations.prrp', *args], cwd=ROOT, capture_output=True,
                          text=True)


def raw(text):
    assert text.startswith('0x'), text
    return bytes.fromhex(text[2:])


def fold(node, position, path):
    """A path read the way the specification says, with the test's own hashes."""
    for level, sibling in enumerate(path):
        node = node_hash(sibling, node) if position >> level & 1 else node_hash(node, sibling)
    return node


class FirstPartTests(unittest.TestCase):
    """What ticket 02 published stays as it was: the literals are the ones its ticket file records."""

    def test_the_first_vector_file_still_regenerates_with_its_recorded_fingerprint(self):
        evidence = (ROOT / 'docs/tickets/perp/02-mining-reference-model-and-test-vectors.md').read_text()
        self.assertIn('207,089 bytes', evidence)
        self.assertIn('9400c4cb…891fdadc', evidence)
        with tempfile.TemporaryDirectory() as directory:
            out = pathlib.Path(directory) / 'vectors.json'
            written = run_model('write', '--out', str(out))
            self.assertEqual(written.returncode, 0, written.stderr)
            self.assertEqual(out.read_bytes(), FIRST_VECTORS.read_bytes())
        report = json.loads(written.stdout)
        self.assertEqual((report['format'], report['bytes']), ('perp-mining-vectors-v1', 207_089))
        self.assertEqual(report['sha256'], '9400c4cbd5c57c1fbac830c92fb625f25e17cf48b49b31b1a427da2f891fdadc')
        self.assertEqual(hashlib.sha256(FIRST_VECTORS.read_bytes()).hexdigest(), report['sha256'])

    def test_check_without_a_choice_still_checks_the_first_file(self):
        checked = run_model('check')
        report = json.loads(checked.stdout)
        self.assertEqual((checked.returncode, report['matches'], report['format'], report['bytes']),
                         (0, True, 'perp-mining-vectors-v1', 207_089), checked.stderr)
        self.assertEqual(pathlib.Path(report['file']).resolve(), FIRST_VECTORS)

    def test_the_first_description_is_the_one_ticket_182_committed(self):
        # Ticket 02 committed this description with sha256 f956ae11…8402931a, and this test pinned that value to
        # show that ticket 95 left it alone. Ticket 182 is the ticket that changes it (the work fingerprint, the
        # commitment with tip terms, the padded tree, the reward split), so the pin moved with that change.
        self.assertEqual(hashlib.sha256((FIRST_VECTORS.parent / 'README.md').read_bytes()).hexdigest(),
                         '1b9a3d7e15a9ade3ab31477cc44f5c19c9b87fc41ed554e9184145a8ea7b9298')


class PublishedEmissionVectorTests(unittest.TestCase):
    """Reads the committed second file as a second builder would: from its bytes alone."""

    @classmethod
    def setUpClass(cls):
        cls.file = json.loads(VECTORS.read_text())
        cls.drop = cls.file['airdrop']

    def named(self, rows, name):
        return next(row for row in rows if row['name'] == name)

    def test_running_the_model_regenerates_the_file_byte_for_byte(self):
        with tempfile.TemporaryDirectory() as directory:
            out = pathlib.Path(directory) / 'vectors.json'
            written = run_model('write', '--vectors', 'emission', '--out', str(out))
            self.assertEqual(written.returncode, 0, written.stderr)
            self.assertEqual(out.read_bytes(), VECTORS.read_bytes())
            report = json.loads(written.stdout)
            self.assertEqual((report['format'], report['bytes']), ('prrp-emission-vectors-v1', len(out.read_bytes())))
            self.assertEqual(report['sha256'], hashlib.sha256(VECTORS.read_bytes()).hexdigest())

    def test_check_command_passes_on_the_published_file_and_fails_on_a_changed_one(self):
        same = run_model('check', '--vectors', 'emission')
        self.assertEqual((same.returncode, json.loads(same.stdout)['matches']), (0, True), same.stderr)
        with tempfile.TemporaryDirectory() as directory:
            changed = pathlib.Path(directory) / 'vectors.json'
            changed.write_bytes(VECTORS.read_bytes().replace(b'"count": ', b'"count":  ', 1))
            differs = run_model('check', '--vectors', 'emission', '--file', str(changed))
            self.assertEqual((differs.returncode, json.loads(differs.stdout)['matches']), (1, False))

    def test_the_file_has_its_own_format_and_says_what_it_does_not_show(self):
        self.assertEqual(self.file['format'], 'prrp-emission-vectors-v1')
        self.assertIn('ARTIFICIAL', self.file['warning'])
        self.assertIn('nothing about the real airdrop list', self.file['warning'])
        self.assertIn('real modulus', self.file['warning'])

    def test_constants_are_the_specifications(self):
        constants = self.file['constants']
        self.assertEqual({key: constants[key] for key in ('B', 'W', 'H', 'H_rehearsal', 'last_era')},
                         {'B': str(B), 'W': 3600, 'H': 3500, 'H_rehearsal': 72, 'last_era': 76})
        self.assertEqual(int(constants['mined_ceiling']), stated(r'\| Largest mined supply \| ([\d,.]+) PRRP \|'))
        self.assertEqual(int(constants['airdrop_ceiling']), stated(r'\| Airdrop ceiling \| ([\d,.]+) PRRP \|'))
        self.assertEqual(int(constants['largest_supply']),
                         stated(r'\| Largest possible supply \| ([\d,.]+) PRRP \|'))

    def test_the_table_of_eras_halves_76_times_and_sums_to_the_mined_ceiling(self):
        eras = self.file['eras']
        self.assertEqual([row['era'] for row in eras], list(range(1, 77)))
        running, amount = 0, B
        for row in eras:
            running += 3500 * amount
            self.assertEqual((int(row['budget']), int(row['created_in_era_at_most']), int(row['created_by_its_end'])),
                             (amount, 3500 * amount, running), row['era'])
            amount //= 2
        self.assertEqual((amount, int(eras[-1]['budget'])), (0, 1))
        self.assertEqual(running, stated(r'\| Largest mined supply \| ([\d,.]+) PRRP \|'))
        table = re.findall(r'^\| (\d) \| ([\d,.]+) \| [\d.]+% \|$', ANNEX, re.M)
        self.assertEqual([int(row['budget']) for row in eras[:5]], [prrp(amount) for _, amount in table])

    def test_budget_vectors_cover_the_named_places_and_equal_a_second_calculation(self):
        rows = self.file['budgets']
        for row in rows:
            first, era_length, place = int(row['B']), row['H'], row['place']
            era = -(-place // era_length)
            expected = first // 2 ** (era - 1) if era <= 76 else 0
            self.assertEqual((row['era'], int(row['budget']), row['seeded_before']), (era, expected, place - 1),
                             row['name'])
        usual = {(row['place'], int(row['budget'])) for row in rows if row['H'] == 3500 and int(row['B']) == B}
        self.assertLessEqual({(3500, B), (3501, 20_833_333333333333333333), (14_001, 2_604_166666666666666666),
                              (262_501, 1), (266_000, 1), (266_001, 0)}, usual)
        rehearsal = {(row['place'], int(row['budget'])) for row in rows if row['H'] == 72 and int(row['B']) == B}
        self.assertLessEqual({(72, B), (73, 20_833_333333333333333333), (5472, 1), (5473, 0)}, rehearsal)
        self.assertTrue(any(int(row['B']) >> 76 and row['era'] == 77 and row['budget'] == '0' for row in rows))

    def test_reported_era_vectors_follow_the_seeded_count(self):
        rows = self.file['reported_era']
        for row in rows:
            seeded, era_length = row['seeded_count'], row['H']
            self.assertEqual(row['era_reported'], 1 if seeded == 0 else -(-seeded // era_length), row)
            self.assertEqual(row['next_epoch_era'], seeded // era_length + 1, row)
            self.assertEqual(int(row['next_epoch_budget']), B >> seeded // era_length if seeded < 76 * era_length
                             else 0, row)
        self.assertLessEqual({(3500, 0, 1), (3500, 3500, 1), (3500, 3501, 2), (3500, 266_000, 76),
                              (3500, 266_001, 77), (72, 72, 1), (72, 73, 2)},
                             {(row['H'], row['seeded_count'], row['era_reported']) for row in rows})
        # The era read lags the stored budget by one epoch at a halving.
        edge = next(row for row in rows if (row['H'], row['seeded_count']) == (3500, 3500))
        self.assertEqual((edge['era_reported'], edge['next_epoch_era']), (1, 2))

    def test_ceiling_vectors_cover_the_named_times_and_equal_a_sum_made_slot_by_slot(self):
        rows = self.file['ceilings']
        for row in rows:
            first, window, era_length, t0, t = int(row['B']), row['W'], row['H'], row['t0'], row['t']
            slots = (t - t0) // window if t >= t0 else 0
            self.assertEqual(row['whole_windows'], slots, row['name'])
            self.assertEqual(int(row['ceiling']), slot_by_slot(first, era_length, min(slots, 77 * era_length)),
                             row['name'])
        usual = {row['whole_windows']: int(row['ceiling']) for row in rows
                 if (row['H'], row['W'], int(row['B'])) == (3500, 3600, B) and row['t'] >= row['t0']}
        self.assertLessEqual({0, 1, 3499, 3500, 3501, 6999, 7000, 7001, 265_999, 266_000, 266_001}, set(usual))
        mined = stated(r'\| Largest mined supply \| ([\d,.]+) PRRP \|')
        self.assertEqual((usual[3500], usual[266_000], usual[266_001], max(usual.values())),
                         (stated(r'The first era creates at most ([\d,.]+) PRRP'), mined, mined, mined))
        self.assertGreater(max(usual), 266_001)
        before = [row for row in rows if row['t'] < row['t0']]
        self.assertTrue(before and all(row['ceiling'] == '0' for row in before))
        # One second short of a halving is still the window before it.
        self.assertTrue(any((row['t'] - row['t0']) % row['W'] == row['W'] - 1 for row in rows if row['t'] > row['t0']))
        self.assertTrue(any(row['H'] == 72 and row['whole_windows'] > 5472 for row in rows))

    def test_reward_vectors_are_the_worked_examples_and_a_budget_smaller_than_its_count(self):
        rows = self.file['rewards']
        for row in rows:
            budget, count, reward = int(row['budget']), row['count'], int(row['reward'])
            self.assertTrue(0 <= budget - count * reward < count, row['name'])
            self.assertEqual((int(row['uncreated']), row['token_called']), (budget - count * reward, reward > 0),
                             row['name'])
        first_era = {row['count']: (int(row['reward']), int(row['uncreated'])) for row in rows
                     if int(row['budget']) == B}
        self.assertEqual({count: first_era[count] for count in (1, 10, 1000)},
                         {1: (B, 0), 10: (4_166_666666666666666666, 6), 1000: (41_666666666666666666, 666)})
        self.assertTrue(any(int(row['budget']) < row['count'] and row['reward'] == '0' and not row['token_called']
                            and int(row['budget']) > 0 for row in rows))

    def test_entitlements_sum_to_the_airdrop_ceiling_with_leftovers_to_the_largest_remainders(self):
        listed = self.drop['entitlements']
        ceiling = stated(r'\| Airdrop ceiling \| ([\d,.]+) PRRP \|')
        holders = listed['holders']
        total = sum(int(holder['held']) for holder in holders)
        self.assertEqual((int(listed['ceiling']), int(listed['total_held'])), (ceiling, total))
        self.assertEqual(sum(int(holder['amount']) for holder in holders), ceiling)
        self.assertEqual(int(listed['sum']), ceiling)
        exact = {holder['account']: Fraction(ceiling * int(holder['held']), total) for holder in holders}
        fraction = {who: share - share.__floor__() for who, share in exact.items()}
        for holder in holders:
            who = holder['account']
            self.assertEqual(int(holder['rounded_down']), exact[who].__floor__(), who)
            self.assertEqual(Fraction(int(holder['remainder']), total), fraction[who], who)
            self.assertEqual(int(holder['amount']), int(holder['rounded_down']) + holder['left_over_unit'], who)
        left_over = ceiling - sum(share.__floor__() for share in exact.values())
        self.assertEqual(listed['left_over'], left_over)
        self.assertGreater(left_over, 0)
        ranked = sorted(exact, key=lambda who: (-fraction[who], raw(who)))
        favoured = {holder['account'] for holder in holders if holder['left_over_unit']}
        self.assertEqual(favoured, set(ranked[:left_over]))
        # The last unit is decided between equal remainders, and by address alone.
        self.assertEqual(fraction[ranked[left_over - 1]], fraction[ranked[left_over]])
        self.assertLess(raw(ranked[left_over - 1]), raw(ranked[left_over]))
        self.assertNotEqual([holder['account'] for holder in holders], sorted(exact, key=raw))

    def tree_checks(self, tree):
        leaves = tree['leaves']
        self.assertEqual([leaf['account'] for leaf in leaves], sorted((leaf['account'] for leaf in leaves), key=raw))
        hashes = [leaf_hash(raw(leaf['account']), int(leaf['amount'])) for leaf in leaves]
        self.assertEqual([raw(leaf['leaf']) for leaf in leaves], hashes)
        self.assertEqual([raw(node) for node in tree['levels'][0]], hashes)
        self.assertEqual(raw(tree['root']), split_root(hashes))
        self.assertEqual([raw(tree['levels'][-1][0])], [raw(tree['root'])])
        for leaf, held in zip(leaves, hashes):
            data = raw(leaf['hash_input'])
            self.assertEqual((len(data), data[:13], data[13:33], int.from_bytes(data[33:], 'big')),
                             (65, b'\x00PRRP-airdrop', raw(leaf['account']), int(leaf['amount'])))
            self.assertLess(leaf['position'], 1 << len(leaf['path']))
            self.assertEqual(fold(held, leaf['position'], [raw(s) for s in leaf['path']]), raw(tree['root']))

    def test_a_tree_of_one_leaf_has_an_empty_path_and_is_its_own_root(self):
        tree = self.drop['trees']['one_leaf']
        self.tree_checks(tree)
        (leaf,) = tree['leaves']
        self.assertEqual((leaf['position'], leaf['path'], leaf['leaf']), (0, [], tree['root']))

    def test_a_tree_of_an_odd_number_of_leaves_carries_its_last_node_up(self):
        tree = self.drop['trees']['seven_leaves']
        self.tree_checks(tree)
        self.assertEqual([len(level) for level in tree['levels']], [7, 4, 2, 1])
        self.assertEqual(tree['levels'][1][3], tree['levels'][0][6])
        self.assertEqual([len(leaf['path']) for leaf in tree['leaves']], [3, 3, 3, 3, 3, 3, 2])
        listed = {holder['account']: holder['amount'] for holder in self.drop['entitlements']['holders']}
        self.assertEqual({leaf['account']: leaf['amount'] for leaf in tree['leaves']}, listed)

    def test_every_accepted_claim_reaches_its_root(self):
        for claim in self.drop['accepted']:
            held = leaf_hash(raw(claim['account']), int(claim['amount']))
            path = [raw(sibling) for sibling in claim['path']]
            self.assertLessEqual(len(path), 32, claim['name'])
            self.assertLess(claim['position'], 1 << len(path), claim['name'])
            self.assertEqual(fold(held, claim['position'], path), raw(claim['root']), claim['name'])
        long = self.named(self.drop['accepted'], 'path-of-32-siblings')
        self.assertEqual(len(long['path']), 32)
        self.assertTrue(long['position'] >> 31 and long['position'] & 1)
        self.assertEqual(self.named(self.drop['accepted'], 'one-leaf')['path'], [])

    def test_the_model_refuses_every_listed_claim_and_the_tests_own_reading_agrees(self):
        expected = {'leaf-presented-as-inner-node': 'path_does_not_reach_root', 'wrong-amount':
                    'path_does_not_reach_root', 'wrong-position': 'path_does_not_reach_root',
                    'path-of-33-siblings': 'path_too_long', 'position-not-below-two-to-the-path-length':
                    'position_out_of_range'}
        self.assertEqual({claim['name']: claim['refused'] for claim in self.drop['refused']}, expected)
        for claim in self.drop['refused']:
            who, amount = raw(claim['account']), int(claim['amount'])
            path = [raw(sibling) for sibling in claim['path']]
            self.assertEqual(refusal(self, airdrop.check_claim, raw(claim['root']), who, amount, claim['position'],
                                     path), claim['refused'], claim['name'])
            if claim['refused'] == 'path_does_not_reach_root':
                self.assertNotEqual(fold(leaf_hash(who, amount), claim['position'], path), raw(claim['root']))
        self.assertEqual(len(self.named(self.drop['refused'], 'path-of-33-siblings')['path']), 33)
        out = self.named(self.drop['refused'], 'position-not-below-two-to-the-path-length')
        self.assertEqual(out['position'], 1 << len(out['path']))

    def test_the_refused_leaf_would_be_accepted_if_leaves_and_inner_nodes_shared_a_prefix(self):
        claim = self.named(self.drop['refused'], 'leaf-presented-as-inner-node')
        who, amount = raw(claim['account']), int(claim['amount'])
        left, right = (raw(child) for child in claim['inner_node_children'])
        self.assertEqual(left + right, b'PRRP-airdrop' + who + amount.to_bytes(32, 'big'))
        inner = node_hash(left, right)
        path = [raw(sibling) for sibling in claim['path']]
        self.assertEqual((raw(claim['inner_node']), fold(inner, claim['position'], path)),
                         (inner, raw(claim['root'])))
        self.assertEqual(packed(['bytes1', 'bytes32', 'bytes32'], [b'\x00', left, right]), leaf_hash(who, amount))


class EmissionDescriptionTests(unittest.TestCase):
    """The written description beside the second file: the statements a second builder relies on."""

    @classmethod
    def setUpClass(cls):
        cls.text = (VECTORS.parent / 'README.md').read_text()
        cls.flat = ' '.join(cls.text.split())
        cls.file = json.loads(VECTORS.read_text())

    def test_both_airdrop_hashes_are_written_out_with_their_input_lengths(self):
        self.assertIn('hash(0x00 ‖ "PRRP-airdrop" ‖ account ‖ amount)', self.text)
        self.assertIn('[1 + 12 + 20 + 32 = 65]', self.text)
        self.assertIn('hash(0x01 ‖ left ‖ right)', self.text)
        self.assertIn('[1 + 32 + 32 = 65]', self.text)
        self.assertIn('Keccak-256', self.text)
        # The stated lengths and label bytes are those of the published file.
        drop = self.file['airdrop']
        self.assertEqual({len(raw(leaf['hash_input'])) for leaf in drop['trees']['seven_leaves']['leaves']}, {65})
        self.assertEqual(raw(drop['label_bytes']), b'PRRP-airdrop')
        self.assertIn(f"`{drop['label_bytes']}`", self.text)

    def test_every_field_of_the_airdrop_hashes_has_a_width_and_a_byte_order(self):
        rows = [line for line in self.text.splitlines() if line.startswith('| ')]
        for field, width, order in (
                ('the prefix', '1 byte', None),
                ('the label', '12 bytes', 'ASCII, no terminator'),
                ('the account', '20 bytes', 'as the address is written'),
                ('the amount', '32 bytes', 'most significant byte first'),
                ('a child hash', '32 bytes', 'as the hash function returns them'),
                ('the position', None, 'bit `k`'),
                ('a sibling', '32 bytes', 'as the hash function returns them')):
            row = next(line for line in rows if line.startswith(f'| {field}'))
            for part in (width, order):
                if part:
                    self.assertIn(part, row, field)
        self.assertIn('at most 32 siblings', self.flat)
        self.assertIn('below two to the power of the number of siblings', self.flat)

    def test_it_says_the_six_mining_labels_that_begin_with_perp_keep_their_bytes(self):
        for label in ('PERP-seed', 'PERP-base', 'PERP-commit', 'PERP-digest', 'PERP-prime', 'PERP-mr'):
            self.assertIn(f'`{label}`', self.text)
        self.assertIn('The six mining labels that begin with the letters PERP keep their bytes', self.flat)
        self.assertIn('The airdrop label is the only one that begins with PRRP', self.flat)

    def test_it_says_what_is_the_models_own_choice_and_what_the_vectors_do_not_show(self):
        self.assertIn('The specification does not say how a tree is built', self.flat)
        self.assertIn('nothing about the real airdrop list', self.flat)
        self.assertIn('authorizes no deployment, signing or use of capital', self.flat)
        self.assertIn('Ticket 02', self.text)

    def test_what_it_says_about_the_vectors_is_true_of_the_file(self):
        drop = self.file['airdrop']
        for entry in drop['accepted'] + drop['refused'] + self.file['rewards']:
            self.assertIn(f"`{entry['name']}`", self.text)
        listed = drop['entitlements']
        self.assertIn(f"{listed['left_over']} base units are left over", self.flat)
        self.assertEqual(listed['left_over'], 4)
        self.assertIn(f"`{drop['trees']['seven_leaves']['root']}`", self.text)
        self.assertIn(f"`{drop['trees']['one_leaf']['root']}`", self.text)
        self.assertIn(f"format `{self.file['format']}`", self.text)
        for key in ('mined_ceiling', 'airdrop_ceiling', 'largest_supply', 'B'):
            self.assertIn(f"{int(self.file['constants'][key]):,}", self.text, key)


if __name__ == '__main__':
    unittest.main()
