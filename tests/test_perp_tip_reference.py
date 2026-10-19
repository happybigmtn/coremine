"""The commitment that carries a relay tip and a payee, the padded tree of `recordLeaves`, the split of a reward at
collection and the two figures a client shows with a tip: the reference model and its published vectors.

Expected hashes are rebuilt here with web3's packed encoder from Solidity types, and trees by a recursion written
for this file; neither is how the model builds them. Expected amounts are the figures of the specification
(`docs/specs/prrp/token-and-mining.md`, sections 3.5 to 3.7; `docs/specs/prrp/decentralized-operation.md`, sections
3.1 and 6.4) or are worked out here with exact fractions.

The modulus is the research prototype's throwaway test modulus, whose factors are published. Nothing here says
anything about the real modulus or the setup assumption.
"""
import hashlib
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
from fractions import Fraction

from web3 import Web3

ROOT = pathlib.Path(__file__).resolve().parent.parent
DIRECTORY = ROOT / 'docs/specs/perp-mining-vectors'
FIRST_VECTORS = DIRECTORY / 'vectors.json'
TIP_VECTORS = DIRECTORY / 'tip-vectors.json'

from perp_reference import mining, schedule  # noqa: E402
from perp_reference.mining import Mine, Refused  # noqa: E402
from coremine.configurations import prrp as configured  # noqa: E402

N = int(json.loads((DIRECTORY / 'test_modulus.json').read_text())['n'], 16)
HALF = (N - 1) // 2
ADDRESS = bytes(range(0xa1, 0xb5))
RECIPIENT = bytes(range(0x11, 0x25))
PAYEE = bytes(range(0x51, 0x65))
SENDER = bytes(range(0x71, 0x85))
NOBODY = bytes(20)
B = 41_666_666666666666666666           # the first era's budget: 41,666.666666666666666666 PRRP in base units
PRRP = 10 ** 18
MINE = Mine(chain_id=31337, address=ADDRESS, modulus=N, squarings=1000, rounds=64,
            first_budget=configured.FIRST_BUDGET)
EPOCH = 2
SEED = bytes(range(0x60, 0x80))


def packed(types, values):
    return bytes(Web3.solidity_keccak(types, values))


def addr(raw_address):
    return Web3.to_checksum_address(raw_address)


def big(number):
    return number.to_bytes(256, 'big')


def refusal(case, call, *args, **kwargs):
    with case.assertRaises(Refused) as caught:
        call(*args, **kwargs)
    return caught.exception.reason


def fingerprint(mine, epoch, recipient, y):
    return packed(['string', 'uint256', 'address', 'uint256', 'address', 'bytes'],
                  ['PERP-commit', mine.chain_id, addr(mine.address), epoch, addr(recipient), big(y)])


def with_terms(w, tip, payee):
    return packed(['string', 'bytes32', 'uint256', 'address'], ['PRRP-tip', w, tip, addr(payee)])


class CommitmentTests(unittest.TestCase):
    W = bytes(range(0x20, 0x40))

    def test_work_fingerprint_keeps_the_bytes_of_the_earlier_commitment(self):
        y = mining.evaluate(MINE, mining.base(MINE, 7, SEED, RECIPIENT))
        self.assertEqual(mining.work_fingerprint(MINE, 7, RECIPIENT, y), fingerprint(MINE, 7, RECIPIENT, y))
        self.assertEqual(len(mining.work_fingerprint_input(MINE, 7, RECIPIENT, y)), 371)
        self.assertEqual(refusal(self, mining.work_fingerprint, MINE, 7, RECIPIENT, N - 5), 'result_out_of_range')

    def test_commitment_hashes_the_label_the_fingerprint_the_tip_and_the_payee_as_92_bytes(self):
        tip = 20 * PRRP
        data = mining.commitment_input(self.W, tip, PAYEE)
        self.assertEqual(data, b'PRRP-tip' + self.W + tip.to_bytes(32, 'big') + PAYEE)
        self.assertEqual(len(data), 92)
        self.assertEqual(mining.commitment(self.W, tip, PAYEE), with_terms(self.W, tip, PAYEE))

    def test_a_miner_that_offers_nothing_commits_to_a_tip_of_zero_and_the_zero_address(self):
        self.assertEqual(mining.commitment(self.W, 0, NOBODY), with_terms(self.W, 0, NOBODY))
        self.assertNotEqual(mining.commitment(self.W, 0, NOBODY), self.W)

    def test_commitment_differs_with_the_fingerprint_the_tip_and_the_payee(self):
        other = bytes(range(0x21, 0x41))
        self.assertEqual(len({mining.commitment(self.W, 5, PAYEE), mining.commitment(other, 5, PAYEE),
                              mining.commitment(self.W, 6, PAYEE), mining.commitment(self.W, 5, NOBODY),
                              mining.commitment(self.W, 5, SENDER)}), 5)

    def test_commitment_takes_a_32_byte_fingerprint_a_tip_that_fits_32_bytes_and_a_20_byte_payee(self):
        mining.commitment(self.W, (1 << 256) - 1, PAYEE)
        for arguments in ((self.W[1:], 5, PAYEE), (self.W, 5, PAYEE + b'\x00'), (self.W, -1, PAYEE),
                          (self.W, 1 << 256, PAYEE)):
            with self.assertRaises(ValueError):
                mining.commitment(*arguments)


def submit(mine, proof, records, tip, payee, recipient=RECIPIENT, y=None, pi=None, **membership):
    return mining.check_proof(mine, EPOCH, SEED, records, recipient, big(proof.result) if y is None else y,
                              big(proof.proof) if pi is None else pi, proof.hint, tip, payee,
                              submitter=recipient, **membership)


def recorded(*commitments, roots=()):
    records = mining.Records(MINE, EPOCH)
    for c in commitments:
        records.record_direct(c)
    for root in roots:
        records.record_root(root)
    return records


class ProofWithTipTermsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.proof = mining.prove(MINE, EPOCH, SEED, RECIPIENT)
        cls.w = fingerprint(MINE, EPOCH, RECIPIENT, cls.proof.result)

    def test_checker_accepts_an_honest_proof_with_the_terms_its_commitment_was_made_with(self):
        for tip, payee in ((0, NOBODY), (20 * PRRP, PAYEE), (20 * PRRP, NOBODY), (B, PAYEE)):
            with self.subTest(tip=tip, payee=payee.hex()):
                c = with_terms(self.w, tip, payee)
                checked = submit(MINE, self.proof, recorded(c), tip, payee)
                self.assertEqual((checked.fingerprint, checked.commitment), (self.w, c))
                self.assertEqual(checked.prime, self.proof.prime)
                self.assertIn(checked.z, (self.proof.result, N - self.proof.result))

    def test_checker_refuses_a_tip_above_the_first_era_budget_whatever_was_recorded(self):
        c = with_terms(self.w, B + 1, PAYEE)
        self.assertEqual(refusal(self, submit, MINE, self.proof, recorded(c), B + 1, PAYEE), 'tip_above_maximum')
        small = Mine(31337, ADDRESS, N, 1000, 64, first_budget=1000)
        proof = mining.prove(small, EPOCH, SEED, RECIPIENT)
        self.assertEqual(proof, self.proof)             # B enters no hash
        submit(small, proof, recorded(with_terms(self.w, 1000, PAYEE)), 1000, PAYEE)
        self.assertEqual(refusal(self, submit, small, proof, recorded(with_terms(self.w, 1001, PAYEE)), 1001, PAYEE),
                         'tip_above_maximum')

    def test_the_tip_is_tested_before_the_lengths_of_the_result_and_the_proof_value(self):
        self.assertEqual(refusal(self, submit, MINE, self.proof, recorded(), B + 1, PAYEE,
                                 y=big(self.proof.result)[1:]), 'tip_above_maximum')
        self.assertEqual(refusal(self, submit, MINE, self.proof, recorded(), B, PAYEE,
                                 y=big(self.proof.result)[1:]), 'result_length')

    def test_the_prrp_configuration_first_era_budget_is_one_million_prrp_a_day(self):
        self.assertEqual(configured.FIRST_BUDGET, B)
        self.assertEqual(B, 1_000_000 * PRRP // 24)
        for budget in (0, 1 << 88):
            with self.assertRaises(ValueError):
                Mine(31337, ADDRESS, N, 1000, 64, first_budget=budget)

    def test_a_model_given_no_first_budget_checks_an_untipped_proof_and_cannot_check_a_tip(self):
        unconfigured = Mine(31337, ADDRESS, N, 1000, 64)
        proof = mining.prove(unconfigured, EPOCH, SEED, RECIPIENT)
        submit(unconfigured, proof, recorded(with_terms(self.w, 0, NOBODY)), 0, NOBODY)
        with self.assertRaises(ValueError):
            submit(unconfigured, proof, recorded(with_terms(self.w, 1, PAYEE)), 1, PAYEE)

    def test_a_proof_resubmitted_with_other_terms_finds_no_recorded_commitment(self):
        records = recorded(with_terms(self.w, 20 * PRRP, PAYEE))
        for tip, payee in ((20 * PRRP, SENDER), (20 * PRRP, NOBODY), (20 * PRRP + 1, PAYEE), (0, NOBODY), (B, SENDER)):
            self.assertEqual(refusal(self, submit, MINE, self.proof, records, tip, payee),
                             'commitment_not_recorded', (tip, payee.hex()))

    def test_a_recorded_work_fingerprint_is_not_a_commitment(self):
        # A miner built before the tip terms records w itself; a mine that expects c never finds it.
        self.assertEqual(refusal(self, submit, MINE, self.proof, recorded(self.w), 0, NOBODY),
                         'commitment_not_recorded')

    def test_checker_accepts_a_commitment_with_terms_under_a_root(self):
        c = with_terms(self.w, 20 * PRRP, PAYEE)
        other = bytes([9]) * 32
        root = packed(['uint8', 'bytes32', 'bytes32'],
                      [1, packed(['uint8', 'bytes32'], [0, other]), packed(['uint8', 'bytes32'], [0, c])])
        path = [packed(['uint8', 'bytes32'], [0, other])]
        records = recorded(roots=[root])
        checked = submit(MINE, self.proof, records, 20 * PRRP, PAYEE, root=root, position=1, path=path)
        self.assertEqual(checked.commitment, c)
        self.assertEqual(refusal(self, submit, MINE, self.proof, records, 20 * PRRP, SENDER, root=root, position=1,
                                 path=path), 'path_does_not_reach_root')
        self.assertEqual(refusal(self, submit, MINE, self.proof, recorded(c), 20 * PRRP, PAYEE, root=root,
                                 position=1, path=path), 'root_not_recorded')


def leaf(c):
    return packed(['uint8', 'bytes32'], [0, c])


def inner(left, right):
    return packed(['uint8', 'bytes32', 'bytes32'], [1, left, right])


def top(nodes):
    """The top of a full tree over a power-of-two row of nodes, by halving."""
    if len(nodes) == 1:
        return nodes[0]
    half = len(nodes) // 2
    return inner(top(nodes[:half]), top(nodes[half:]))


def padded_root(commitments):
    width = 1
    while width < len(commitments):
        width *= 2
    return top([leaf(c) for c in commitments] + [bytes(32)] * (width - len(commitments)))


def fold(node, position, path):
    for level, sibling in enumerate(path):
        node = inner(sibling, node) if position >> level & 1 else inner(node, sibling)
    return node


class PaddedTreeTests(unittest.TestCase):
    C = [bytes([i]) * 32 for i in range(1, 9)]

    def test_three_commitments_are_padded_with_one_zero_node_on_the_right(self):
        l0, l1, l2 = map(leaf, self.C[:3])
        tree = mining.leaves_tree(self.C[:3])
        self.assertEqual(tree.root, inner(inner(l0, l1), inner(l2, bytes(32))))
        self.assertEqual(tree.proof(2), (2, [bytes(32), inner(l0, l1)]))
        self.assertEqual(mining.leaves_root(self.C[:3]), tree.root)

    def test_one_commitment_is_its_own_leaf_with_an_empty_path(self):
        tree = mining.leaves_tree(self.C[:1])
        self.assertEqual((tree.root, tree.proof(0)), (leaf(self.C[0]), (0, [])))

    def test_the_position_of_commitment_i_is_i_and_its_path_reaches_the_root(self):
        for count, depth in ((1, 0), (2, 1), (3, 2), (4, 2), (5, 3), (7, 3), (8, 3), (9, 4)):
            commitments = (self.C + [bytes([0x99]) * 32])[:count]
            tree = mining.leaves_tree(commitments)
            self.assertEqual(tree.root, padded_root(commitments), count)
            for index, c in enumerate(commitments):
                position, path = tree.proof(index)
                self.assertEqual((position, len(path)), (index, depth))
                self.assertEqual(fold(leaf(c), position, path), tree.root)
                self.assertEqual(mining.root_from_path(c, position, path), tree.root)

    def test_a_full_list_gives_the_tree_an_aggregator_builds_by_position(self):
        self.assertEqual(mining.leaves_tree(self.C).root, mining.build_tree(self.C, order='position').root)

    def test_the_zero_padding_node_cannot_be_presented_as_a_leaf(self):
        # The padding is 32 zero bytes used as a node. A leaf is always a hash with the 0x00 prefix, so a
        # commitment of 32 zero bytes at a padded position is a different node and reaches another root.
        for count in (3, 5):
            commitments = self.C[:count]
            tree = mining.leaves_tree(commitments)
            width = len(tree.levels[0])
            for position in range(count, width):
                self.assertEqual(tree.levels[0][position], bytes(32))
                _, path = tree.proof(position)
                self.assertEqual(fold(bytes(32), position, path), tree.root)      # the node itself is in the tree
                self.assertNotEqual(mining.root_from_path(bytes(32), position, path), tree.root)
        # and through the whole check: a root over three leaves, a proof presented at the padded position
        proof = mining.prove(MINE, EPOCH, SEED, RECIPIENT)
        c = with_terms(fingerprint(MINE, EPOCH, RECIPIENT, proof.result), 0, NOBODY)
        tree = mining.leaves_tree([self.C[0], self.C[1], c])
        records = recorded(roots=[tree.root])
        submit(MINE, proof, records, 0, NOBODY, root=tree.root, position=2, path=tree.proof(2)[1])
        self.assertEqual(refusal(self, submit, MINE, proof, records, 0, NOBODY, root=tree.root, position=3,
                                 path=tree.proof(3)[1]), 'path_does_not_reach_root')

    def test_a_list_holds_from_1_to_2_to_the_24_commitments_of_32_bytes_each(self):
        class Many(list):
            def __len__(self):
                return (1 << 24) + 1

        for commitments in ([], [self.C[0][1:]], [self.C[0], self.C[1] + b'\x00'], Many()):
            with self.assertRaises(ValueError):
                mining.leaves_tree(commitments)


class RewardSplitTests(unittest.TestCase):
    def test_the_annexs_worked_examples(self):
        # 20 PRRP at 1,000 claims pays 21.666666666666666666 to the recipient and 20 to the payee; at 2,500 claims
        # the reward is 16.666666666666666666, all of which goes to the payee.
        self.assertEqual(schedule.split(B, 1000, 20 * PRRP), (21_666666666666666666, 20 * PRRP))
        self.assertEqual(schedule.split(B, 2500, 20 * PRRP), (0, 16_666666666666666666))

    def test_a_tip_equal_to_the_reward_leaves_the_recipient_nothing_and_no_tip_leaves_it_everything(self):
        self.assertEqual(schedule.split(B, 1000, 41_666666666666666666), (0, 41_666666666666666666))
        self.assertEqual(schedule.split(B, 1000, 41_666666666666666665), (1, 41_666666666666666665))
        self.assertEqual(schedule.split(B, 1000, 0), (41_666666666666666666, 0))

    def test_a_reward_of_zero_pays_nobody(self):
        self.assertEqual(schedule.split(1, 3, 5), (0, 0))
        self.assertEqual(schedule.split(0, 1, 5), (0, 0))

    def test_the_two_amounts_sum_to_the_reward_exactly(self):
        for count in (1, 3, 7, 1000):
            reward = Fraction(B, count).__floor__()
            for tip in (0, 1, reward - 1, reward, reward + 1, B):
                to_recipient, to_payee = schedule.split(B, count, tip)
                self.assertEqual(to_recipient + to_payee, reward, (count, tip))
                self.assertEqual(to_payee, min(tip, reward), (count, tip))
                self.assertGreaterEqual(to_recipient, 0)

    def test_it_needs_a_verified_claim_and_a_tip_that_is_not_negative(self):
        for arguments in ((B, 0, 5), (B, 3, -1)):
            with self.assertRaises(ValueError):
                schedule.split(*arguments)


class ClientFigureTests(unittest.TestCase):
    def test_default_tip_with_no_history_in_the_first_era_is_20_833_prrp(self):
        self.assertEqual(schedule.default_tip(B, 0), 20_833333333333333333)

    def test_history_counts_only_above_one_thousand_claims(self):
        self.assertEqual(schedule.default_tip(B, 999), 20_833333333333333333)
        self.assertEqual(schedule.default_tip(B, 1000), 20_833333333333333333)
        self.assertEqual(schedule.default_tip(B, 1001), 20_812520812520812520)
        self.assertEqual(schedule.default_tip(B, 1001), Fraction(B, 2002).__floor__())
        self.assertEqual(schedule.default_tip(B, 5000), 4_166666666666666666)

    def test_default_tip_follows_the_epochs_budget_down_to_nothing(self):
        self.assertEqual(schedule.default_tip(schedule.budget(B, 3500, 3501), 0), 10_416666666666666666)
        last = schedule.budget(B, 3500, 75 * 3500 + 1)
        self.assertEqual(last, 1)
        self.assertEqual(schedule.default_tip(last, 0), 0)

    def test_break_even_count_at_the_default_with_no_history_is_two_thousand(self):
        self.assertEqual(schedule.break_even_count(B, 20_833333333333333333), 2000)

    def test_break_even_counts_of_the_smallest_tip_the_whole_reward_and_the_largest_tip(self):
        self.assertEqual(schedule.break_even_count(B, 1), 20_833_333333333333333334)
        self.assertEqual(schedule.break_even_count(B, 41_666666666666666666), 1000)
        self.assertEqual(schedule.break_even_count(B, B), 1)

    def test_a_tip_of_zero_has_no_break_even_count(self):
        self.assertIsNone(schedule.break_even_count(B, 0))

    def test_the_recipient_gets_nothing_at_the_break_even_count_and_something_one_claim_below(self):
        for budget in (B, B >> 1, B >> 40, 1000, 7):
            for tip in (1, 2, 3, budget // 2000, budget // 1000, budget // 7, budget - 1, budget, budget + 1):
                if tip < 1:
                    continue
                count = schedule.break_even_count(budget, tip)
                self.assertEqual(schedule.split(budget, count, tip)[0], 0, (budget, tip))
                if count > 1:
                    self.assertGreater(schedule.split(budget, count - 1, tip)[0], 0, (budget, tip))
                else:
                    self.assertGreaterEqual(tip, budget)        # nothing at one claim: nothing at any count

    def test_the_figures_refuse_a_negative_input(self):
        for call, arguments in ((schedule.default_tip, (B, -1)), (schedule.default_tip, (-1, 0)),
                                (schedule.break_even_count, (B, -1)), (schedule.break_even_count, (-1, 5))):
            with self.assertRaises(ValueError):
                call(*arguments)


def raw(text):
    assert text.startswith('0x'), text
    return bytes.fromhex(text[2:])


def run_model(*args):
    return subprocess.run([sys.executable, '-B', '-m', 'coremine.configurations.prrp', *args], cwd=ROOT, capture_output=True,
                          text=True)


FIRST_SHA256 = '9400c4cbd5c57c1fbac830c92fb625f25e17cf48b49b31b1a427da2f891fdadc'      # as ticket 02 recorded it


class FirstFileTests(unittest.TestCase):
    """The vectors published for `PERP-commit` before the tip terms existed."""

    @classmethod
    def setUpClass(cls):
        cls.first = json.loads(FIRST_VECTORS.read_text())
        cls.tip = json.loads(TIP_VECTORS.read_text())

    def test_the_first_file_has_the_bytes_ticket_02_recorded(self):
        self.assertEqual(len(FIRST_VECTORS.read_bytes()), 207_089)
        self.assertEqual(hashlib.sha256(FIRST_VECTORS.read_bytes()).hexdigest(), FIRST_SHA256)
        self.assertEqual(self.tip['first_file']['sha256'], FIRST_SHA256)

    def test_what_the_first_file_calls_a_commitment_is_the_work_fingerprint(self):
        for case in self.first['accepted']:
            mine = Mine(case['mine']['chain_id'], raw(case['mine']['contract']), N, int(case['mine']['T']), 64)
            y = int(case['result']['y'][2:], 16)
            w = fingerprint(mine, case['epoch'], raw(case['recipient']), y)
            self.assertEqual(raw(case['commitment']['c']), w, case['name'])
            self.assertEqual(mining.work_fingerprint(mine, case['epoch'], raw(case['recipient']), y), w)
            self.assertEqual(mining.work_fingerprint_input(mine, case['epoch'], raw(case['recipient']), y),
                             raw(case['commitment']['hash_input']))

    def test_the_second_file_wraps_a_fingerprint_the_first_file_publishes(self):
        old = next(case for case in self.first['accepted'] if case['name'] == 'sequential-direct')
        new = next(entry for entry in self.tip['proofs'] if entry['name'] == 'no-tip')
        self.assertEqual(new['fingerprint'], {'hash_input': old['commitment']['hash_input'],
                                              'w': old['commitment']['c']})
        self.assertEqual((new['recipient'], new['y'], new['pi'], new['hint']),
                         (old['recipient'], old['result']['y'], old['proof']['pi'], old['prime']['hint']))
        self.assertNotEqual(new['commitment']['c'], old['commitment']['c'])

    def test_the_description_says_so(self):
        flat = ' '.join((DIRECTORY / 'README.md').read_text().split())
        self.assertIn('w = hash("PERP-commit" ‖ chain ‖ mine ‖ n ‖ r ‖ y)', flat)
        self.assertIn('c = hash("PRRP-tip" ‖ w ‖ tip ‖ payee)', flat)
        self.assertIn('[8 + 32 + 32 + 20 = 92]', flat)
        self.assertIn('What `vectors.json` calls a commitment is the work fingerprint', flat)
        self.assertIn('`tip-vectors.json`', flat)


class PublishedTipVectorTests(unittest.TestCase):
    """Reads the committed second file as a second builder would: from its bytes alone."""

    @classmethod
    def setUpClass(cls):
        cls.file = json.loads(TIP_VECTORS.read_text())
        mine = cls.file['mine']
        cls.mine = Mine(mine['chain_id'], raw(mine['contract']), N, int(mine['T']), mine['R'], int(mine['B']))
        cls.proofs = {entry['name']: entry for entry in cls.file['proofs']}

    def replay(self, entry):
        records = mining.Records(self.mine, self.file['epoch'])
        for c in entry['recorded']['direct']:
            records.record_direct(raw(c))
        for root in entry['recorded']['roots']:
            records.record_root(raw(root))
        membership = {}
        if entry['membership']['kind'] == 'root':
            membership = {'root': raw(entry['membership']['root']), 'position': entry['membership']['position'],
                          'path': [raw(node) for node in entry['membership']['path']]}
        return mining.check_proof(self.mine, self.file['epoch'], raw(self.file['seed']), records,
                                  raw(entry['recipient']), raw(entry['y']), raw(entry['pi']), entry['hint'],
                                  int(entry['tip']), raw(entry['payee']), submitter=raw(entry['recipient']),
                                  **membership)

    def test_the_file_states_the_chain_number_and_the_mining_contract_it_was_made_for(self):
        self.assertEqual(self.file['format'], 'prrp-tip-vectors-v1')
        self.assertEqual((self.file['chain_id'], self.file['contract']),
                         (31337, '0xa1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4'))
        self.assertEqual(self.file['mine'], {'chain_id': 31337, 'contract': self.file['contract'], 'T': '1000',
                                             'R': 64, 'B': str(B)})
        self.assertIn('TEST MODULUS', self.file['warning'])
        first = json.loads(FIRST_VECTORS.read_text())
        self.assertEqual({(case['mine']['chain_id'], case['mine']['contract'])
                          for case in first['accepted'] + first['refused']},
                         {(self.file['chain_id'], self.file['contract'])})

    def test_every_commitment_is_the_hash_of_92_bytes_label_fingerprint_tip_and_payee(self):
        for entry in self.file['proofs']:
            with self.subTest(entry['name']):
                w, tip, payee = raw(entry['fingerprint']['w']), int(entry['tip']), raw(entry['payee'])
                self.assertEqual(w, fingerprint(self.mine, self.file['epoch'], raw(entry['recipient']),
                                                int(entry['y'][2:], 16)))
                self.assertEqual(w, bytes(Web3.keccak(raw(entry['fingerprint']['hash_input']))))
                data = raw(entry['commitment']['hash_input'])
                self.assertEqual(len(data), 92)
                self.assertEqual((data[:8], data[8:40], int.from_bytes(data[40:72], 'big'), data[72:]),
                                 (b'PRRP-tip', w, tip, payee))
                self.assertEqual(raw(entry['commitment']['c']), with_terms(w, tip, payee))

    def test_the_five_named_terms_are_published(self):
        terms = {name: (int(self.proofs[name]['tip']), self.proofs[name]['payee'], self.proofs[name]['accepted'])
                 for name in ('no-tip', 'tip-with-payee', 'tip-for-whoever-submits', 'tip-of-B', 'tip-of-B-plus-1')}
        nobody = '0x' + '00' * 20
        payee = terms['tip-with-payee'][1]
        self.assertNotEqual(payee, nobody)
        self.assertEqual(terms, {'no-tip': (0, nobody, True),
                                 'tip-with-payee': (20 * PRRP, payee, True),
                                 'tip-for-whoever-submits': (20 * PRRP, nobody, True),
                                 'tip-of-B': (B, payee, True),
                                 'tip-of-B-plus-1': (B + 1, payee, False)})
        self.assertEqual(len({self.proofs[name]['commitment']['c'] for name in terms}), 5)
        self.assertEqual(len({self.proofs[name]['fingerprint']['w'] for name in terms}), 1)
        self.assertIn('whoever submits the proof', self.proofs['tip-for-whoever-submits']['note'])

    def test_a_tip_of_B_plus_1_is_refused_although_its_commitment_is_recorded(self):
        entry = self.proofs['tip-of-B-plus-1']
        self.assertEqual(entry['recorded']['direct'], [entry['commitment']['c']])
        self.assertEqual(entry['refused'], 'tip_above_maximum')
        self.assertEqual(refusal(self, self.replay, entry), 'tip_above_maximum')

    def test_the_model_accepts_and_refuses_every_listed_proof_as_listed(self):
        reasons = {}
        for entry in self.file['proofs']:
            with self.subTest(entry['name']):
                if entry['accepted']:
                    checked = self.replay(entry)
                    self.assertEqual(checked.commitment, raw(entry['commitment']['c']))
                    self.assertNotIn('refused', entry)
                else:
                    reasons[entry['name']] = entry['refused']
                    self.assertEqual(refusal(self, self.replay, entry), entry['refused'])
        self.assertEqual(reasons, {'tip-of-B-plus-1': 'tip_above_maximum',
                                   'another-payee': 'commitment_not_recorded',
                                   'another-tip': 'commitment_not_recorded',
                                   'fingerprint-recorded-without-terms': 'commitment_not_recorded',
                                   'at-the-padded-position': 'path_does_not_reach_root'})
        under_root = [e for e in self.file['proofs'] if e['accepted'] and e['membership']['kind'] == 'root']
        self.assertGreaterEqual(len(under_root), 2)
        for entry in under_root:
            tree = next(t for t in self.file['leaves'] if t['root'] == entry['membership']['root'])
            listed = tree['proofs'][entry['membership']['position']]
            self.assertEqual((listed['commitment'], listed['path']),
                             (entry['commitment']['c'], entry['membership']['path']))

    def test_leaves_trees_of_1_2_3_5_and_8_commitments_give_root_positions_and_paths(self):
        self.assertEqual([tree['count'] for tree in self.file['leaves']], [1, 2, 3, 5, 8])
        self.assertEqual([tree['width'] for tree in self.file['leaves']], [1, 2, 4, 8, 8])
        for tree in self.file['leaves']:
            with self.subTest(tree['count']):
                commitments = [raw(c) for c in tree['commitments']]
                self.assertEqual(len(commitments), tree['count'])
                self.assertEqual(len(set(commitments)), tree['count'])
                self.assertEqual(raw(tree['root']), padded_root(commitments))
                self.assertEqual(raw(tree['root']), mining.leaves_root(commitments))
                row = [raw(node) for node in tree['levels'][0]]
                self.assertEqual(row, [leaf(c) for c in commitments] + [bytes(32)] * (tree['width'] - tree['count']))
                self.assertEqual(tree['levels'][-1], [tree['root']])
                self.assertEqual(len(tree['proofs']), tree['count'])
                for index, proof in enumerate(tree['proofs']):
                    self.assertEqual((proof['index'], proof['position'], proof['commitment']),
                                     (index, index, tree['commitments'][index]))
                    path = [raw(node) for node in proof['path']]
                    self.assertEqual(len(path), len(tree['levels']) - 1)
                    self.assertEqual(fold(leaf(commitments[index]), index, path), raw(tree['root']))
                    self.assertEqual(mining.root_from_path(commitments[index], index, path), raw(tree['root']))

    def test_the_zero_padding_node_of_a_published_tree_cannot_be_presented_as_a_leaf(self):
        padded = {tree['count']: tree['padding'] for tree in self.file['leaves']}
        self.assertEqual({count: [entry['position'] for entry in entries] for count, entries in padded.items()},
                         {1: [], 2: [], 3: [3], 5: [5, 6, 7], 8: []})
        for tree in self.file['leaves']:
            for entry in tree['padding']:
                path = [raw(node) for node in entry['path']]
                self.assertEqual(entry['node'], '0x' + '00' * 32)
                self.assertEqual(fold(bytes(32), entry['position'], path), raw(tree['root']))
                presented = fold(leaf(bytes(32)), entry['position'], path)
                self.assertEqual(raw(entry['root_reached_by_a_commitment_of_32_zero_bytes']), presented)
                self.assertNotEqual(presented, raw(tree['root']))
                self.assertEqual(mining.root_from_path(bytes(32), entry['position'], path), presented)
        self.assertEqual(self.proofs['at-the-padded-position']['membership']['position'], 3)

    def test_reward_vectors_cover_the_named_cases_and_always_sum_to_the_reward(self):
        rows = self.file['rewards']
        kinds = set()
        for row in rows:
            budget, count, tip = int(row['budget']), row['count'], int(row['tip'])
            reward = Fraction(budget, count).__floor__()
            to_recipient, to_payee = int(row['to_recipient']), int(row['to_payee'])
            self.assertEqual(int(row['reward']), reward, row['name'])
            self.assertEqual(to_recipient + to_payee, reward, row['name'])
            self.assertEqual(to_payee, min(tip, reward), row['name'])
            self.assertEqual(schedule.split(budget, count, tip), (to_recipient, to_payee), row['name'])
            kinds.add('zero' if reward == 0 else 'below' if tip < reward else 'equal' if tip == reward else 'above')
        self.assertEqual(kinds, {'zero', 'below', 'equal', 'above'})
        self.assertLessEqual({1, 3, 7, 1000}, {row['count'] for row in rows})
        named = {row['name']: row for row in rows}
        self.assertEqual((named['tip-below-reward']['to_recipient'], named['tip-below-reward']['to_payee']),
                         ('21666666666666666666', '20000000000000000000'))
        self.assertEqual((named['tip-above-reward']['count'], named['tip-above-reward']['to_recipient'],
                          named['tip-above-reward']['to_payee']), (2500, '0', '16666666666666666666'))

    def test_default_tip_vectors_give_the_figures_of_the_ticket(self):
        rows = {row['name']: row for row in self.file['default_tips']}
        self.assertEqual({name: (row['era'], row['largest_count'], row['tip']) for name, row in rows.items()}, {
            'first-era-no-history': (1, 0, '20833333333333333333'),
            'first-era-largest-count-999': (1, 999, '20833333333333333333'),
            'first-era-largest-count-1000': (1, 1000, '20833333333333333333'),
            'first-era-largest-count-1001': (1, 1001, '20812520812520812520'),
            'first-era-largest-count-5000': (1, 5000, '4166666666666666666'),
            'second-era-no-history': (2, 0, '10416666666666666666'),
            'seventy-sixth-era-no-history': (76, 0, '0')})
        for row in rows.values():
            budget = B >> (row['era'] - 1)
            self.assertEqual(int(row['budget']), budget)
            self.assertEqual(int(row['tip']), Fraction(budget, 2 * max(1000, row['largest_count'])).__floor__())
        self.assertEqual(rows['seventy-sixth-era-no-history']['budget'], '1')

    def test_break_even_vectors_cover_every_default_tip_and_the_three_named_tips(self):
        rows = {row['name']: row for row in self.file['break_even']}
        self.assertEqual({name: (row['tip'], row['count']) for name, row in rows.items()}, {
            'first-era-no-history': ('20833333333333333333', '2000'),
            'first-era-largest-count-999': ('20833333333333333333', '2000'),
            'first-era-largest-count-1000': ('20833333333333333333', '2000'),
            'first-era-largest-count-1001': ('20812520812520812520', '2002'),
            'first-era-largest-count-5000': ('4166666666666666666', '10000'),
            'second-era-no-history': ('10416666666666666666', '2000'),
            'seventy-sixth-era-no-history': ('0', None),
            'tip-of-one-base-unit': ('1', '20833333333333333333334'),
            'tip-of-the-whole-reward-at-1000-claims': ('41666666666666666666', '1000'),
            'tip-of-B': (str(B), '1'),
            'tip-of-zero': ('0', None)})
        for name in ('seventy-sixth-era-no-history', 'tip-of-zero'):
            self.assertIn('has no break-even count', rows[name]['note'])
        defaults = {row['name']: row for row in self.file['default_tips']}
        for name, row in defaults.items():
            self.assertEqual((rows[name]['budget'], rows[name]['tip']), (row['budget'], row['tip']))

    def test_the_recipient_share_is_zero_at_each_break_even_count_and_above_zero_one_claim_below(self):
        def share(budget, count, tip):
            reward = Fraction(budget, count).__floor__()
            return reward - min(tip, reward)

        seen = 0
        for row in self.file['break_even']:
            if row['count'] is None:
                self.assertEqual(row['tip'], '0')
                continue
            budget, tip, count = int(row['budget']), int(row['tip']), int(row['count'])
            self.assertEqual(count, budget // (tip + 1) + 1, row['name'])
            self.assertEqual(share(budget, count, tip), 0, row['name'])
            self.assertEqual(row['recipient_at_count'], '0')
            if count == 1:
                # No smaller count of verified claims exists: the tip is the whole budget, and the recipient
                # receives nothing however few claims there are. The vector says so in place of a figure.
                self.assertEqual(row['name'], 'tip-of-B')
                self.assertIsNone(row['recipient_at_one_claim_fewer'])
                self.assertIn('no smaller count', row['note'])
            else:
                self.assertGreater(share(budget, count - 1, tip), 0, row['name'])
                self.assertEqual(int(row['recipient_at_one_claim_fewer']), share(budget, count - 1, tip))
            seen += 1
        self.assertEqual(seen, 9)


class CommandLineTests(unittest.TestCase):
    PUBLISHED = ('docs/specs/perp-mining-vectors/vectors.json', 'docs/specs/perp-mining-vectors/tip-vectors.json',
                 'docs/specs/prrp-emission-vectors/vectors.json',
                 # The first two again for chain number 99801 (ticket 193).
                 'docs/specs/perp-mining-vectors/chain-99801/vectors.json',
                 'docs/specs/perp-mining-vectors/chain-99801/tip-vectors.json')

    def test_one_command_regenerates_every_vector_file_and_a_second_run_gives_the_same_bytes(self):
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as two:
            runs = [run_model('write', '--vectors', 'all', '--out', directory) for directory in (one, two)]
            for run in runs:
                self.assertEqual(run.returncode, 0, run.stderr)
            report = json.loads(runs[0].stdout)
            self.assertEqual(sorted(pathlib.Path(entry['file']).relative_to(one).as_posix()
                                    for entry in report['files']), sorted(self.PUBLISHED))
            for path in self.PUBLISHED:
                first, second = (pathlib.Path(directory) / path for directory in (one, two))
                self.assertEqual(first.read_bytes(), second.read_bytes(), path)
                self.assertEqual(first.read_bytes(), (ROOT / path).read_bytes(), path)
            self.assertEqual(sorted(p.relative_to(one).as_posix() for p in pathlib.Path(one).rglob('*.json')),
                             sorted(self.PUBLISHED))

    def test_check_of_every_file_passes_and_names_each_one(self):
        checked = run_model('check', '--vectors', 'all')
        report = json.loads(checked.stdout)
        self.assertEqual((checked.returncode, report['matches']), (0, True), checked.stderr)
        self.assertEqual({entry['format']: entry['matches'] for entry in report['files']},
                         {'perp-mining-vectors-v1': True, 'prrp-tip-vectors-v1': True,
                          'prrp-emission-vectors-v1': True})

    def test_the_tip_file_alone_is_checked_written_and_seen_to_differ_when_changed(self):
        same = run_model('check', '--vectors', 'tip')
        self.assertEqual((same.returncode, json.loads(same.stdout)['matches']), (0, True), same.stderr)
        with tempfile.TemporaryDirectory() as directory:
            out = pathlib.Path(directory) / 'tip-vectors.json'
            written = run_model('write', '--vectors', 'tip', '--out', str(out))
            self.assertEqual(written.returncode, 0, written.stderr)
            self.assertEqual(out.read_bytes(), TIP_VECTORS.read_bytes())
            out.write_bytes(out.read_bytes().replace(b'"tip": "0"', b'"tip": "1"', 1))
            changed = run_model('check', '--vectors', 'tip', '--file', str(out))
            self.assertEqual((changed.returncode, json.loads(changed.stdout)['matches']), (1, False))

    def test_with_no_choice_the_command_still_acts_on_the_first_file(self):
        checked = run_model('check')
        report = json.loads(checked.stdout)
        self.assertEqual((checked.returncode, report['format'], report['sha256']),
                         (0, 'perp-mining-vectors-v1', FIRST_SHA256), checked.stderr)


if __name__ == '__main__':
    unittest.main()
